// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Local [`ae_plugin_api::ReflectionProbe`] cubemap capture, convolution cache, and `@group(1)`
//! bind group management.
//!
//! Captures 6-face HDR views (sky + opaque primitives/models) strictly on creation or dirty/move
//! invalidation so steady-state frames incur `0.0 ms` probe baking cost.

use crate::asset::AssetManager;
use crate::render::engine::frame::forward::PreparedModelBatch;
use crate::render::engine::frame::forward_types::{PrimitiveBatchSpec, resolve_material_override};
use crate::render::engine::state::RenderState;
use crate::render::resources::resolve_surface_material_spec;
use crate::render::types::ExtractedReflectionProbe;
use ae_mesh::SubmeshAlphaMode;
use ae_pbr::ibl::{CubemapTarget, EnvironmentSignature};
use ae_pbr::{
    ProbeCapturePipelines, ReflectionProbeUniform, RenderInstanceItem, cubemap_face_view_proj,
};
use std::collections::{HashMap, HashSet};
use wgpu::util::DeviceExt;

#[inline]
fn select_probe_pipeline(
    pipelines: &ProbeCapturePipelines,
    is_cutout: bool,
    mirrored: bool,
    double_sided: bool,
) -> &wgpu::RenderPipeline {
    // Cubemap face view-proj has det = -1, so normal meshes flip CCW -> CW.
    match (is_cutout, double_sided, mirrored) {
        (true, true, _) => &pipelines.cutout_1x_double_sided,
        (true, false, true) => &pipelines.cutout_1x_ccw,
        (true, false, false) => &pipelines.cutout_1x_cw,
        (false, true, _) => &pipelines.pbr_1x_double_sided,
        (false, false, true) => &pipelines.pbr_1x_ccw,
        (false, false, false) => &pipelines.pbr_1x_cw,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ProbeBakeSignature {
    words: [u32; 9],
    resolution: u32,
    sky_sig: EnvironmentSignature,
}

impl ProbeBakeSignature {
    fn from_probe(item: &ExtractedReflectionProbe, sky_sig: EnvironmentSignature) -> Self {
        let s = item.probe.sanitized();
        let f = |v: f32| if v.is_finite() { v.to_bits() } else { 0 };
        Self {
            words: [
                f(item.center[0]),
                f(item.center[1]),
                f(item.center[2]),
                f(s.extents[0]),
                f(s.extents[1]),
                f(s.extents[2]),
                f(s.intensity),
                u32::from(s.box_projection),
                s.shape as u32,
            ],
            resolution: s.resolution,
            sky_sig,
        }
    }
}

struct CachedProbeEntry {
    env_target: CubemapTarget,
    irradiance_target: CubemapTarget,
    prefilter_target: CubemapTarget,
    probe_uniform_buffer: wgpu::Buffer,
    light_bind_group: wgpu::BindGroup,
    face_camera_buffers: [wgpu::Buffer; 6],
    face_camera_bind_groups: [wgpu::BindGroup; 6],
    last_signature: Option<ProbeBakeSignature>,
    last_dirty: bool,
}

/// Maps any sanitized probe face size (`64`, `128`, `256`) to its fixed depth pool slot index.
#[inline]
const fn probe_depth_bucket(size: u32) -> (usize, u32) {
    match size {
        0..=95 => (0, 64),
        96..=191 => (1, 128),
        _ => (2, 256),
    }
}

/// Persistent GPU cache owning localized cubemap targets and `@group(1)` bind groups for active
/// scene [`ae_plugin_api::ReflectionProbe`] entities.
#[derive(Default)]
pub struct ReflectionProbeCache {
    pipelines: Option<ProbeCapturePipelines>,
    depth_targets: [Option<wgpu::TextureView>; 3],
    entries: HashMap<u64, CachedProbeEntry>,
    seen_ids: HashSet<u64>,
    last_screen_space_rev: u64,
    last_material_palette_gen: u64,
}

impl ReflectionProbeCache {
    /// Creates an empty [`ReflectionProbeCache`] reserving zero GPU memory until a probe exists.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the localized `@group(1)` bind group for `probe_id` (`1`-based) or `global_fallback`.
    #[inline]
    #[must_use]
    pub fn bind_group_for_probe_id<'a>(
        &'a self,
        probe_id: u32,
        probes: &[ExtractedReflectionProbe],
        global_fallback: &'a wgpu::BindGroup,
    ) -> &'a wgpu::BindGroup {
        let Some(idx) = probe_id.checked_sub(1) else {
            return global_fallback;
        };
        let Some(probe) = probes.get(idx as usize) else {
            return global_fallback;
        };
        self.entries
            .get(&probe.entity_bits)
            .map_or(global_fallback, |entry| &entry.light_bind_group)
    }

    fn ensure_depth_view(&mut self, device: &wgpu::Device, size: u32) {
        let (bucket, exact) = probe_depth_bucket(size);
        if self.depth_targets[bucket].is_some() {
            return;
        }
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ReflectionProbe 1x Depth Target"),
            size: wgpu::Extent3d {
                width: exact,
                height: exact,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: ae_pbr::PBR_DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        self.depth_targets[bucket] = Some(tex.create_view(&wgpu::TextureViewDescriptor::default()));
    }

    #[inline]
    fn depth_view_for(&self, size: u32) -> Option<&wgpu::TextureView> {
        let (bucket, _) = probe_depth_bucket(size);
        self.depth_targets[bucket].as_ref()
    }
}

struct ProbeSceneDrawCtx<'a> {
    scene: &'a crate::render::RenderScene,
    model_batches: &'a [PreparedModelBatch],
    model_instances: &'a [RenderInstanceItem],
    asset_manager: &'a AssetManager,
}

impl RenderState {
    /// Returns `true` when any active scene [`ae_plugin_api::ReflectionProbe`] requires cubemap
    /// baking this frame so callers keep full scene instances staged for 6-face capture.
    ///
    /// Returns `false` in `O(1)` when no local probes are present.
    #[must_use]
    pub(crate) fn has_dirty_probes(&self, probes: &[ExtractedReflectionProbe]) -> bool {
        if probes.is_empty() {
            return false;
        }
        let sky_sig = EnvironmentSignature::from_sky(
            &self.uniforms.sky_uniform,
            self.graphics_settings.shadow_resolution.as_u32().min(256),
        );
        probes.iter().any(|item| {
            let res = item.probe.sanitized().resolution;
            let sig = ProbeBakeSignature::from_probe(item, sky_sig);
            match self.probe_cache.entries.get(&item.entity_bits) {
                None => true,
                Some(entry) => {
                    entry.env_target.size != res
                        || (item.probe.dirty && !entry.last_dirty)
                        || entry.last_signature != Some(sig)
                }
            }
        })
    }

    /// Synchronizes global procedural sky IBL and dirty/moved local [`ae_plugin_api::ReflectionProbe`]
    /// cubemaps before encoding the main forward render pass.
    ///
    /// Returns without GPU encoding work when neither the sky environment nor any local probe changed.
    pub(crate) fn prepare_ibl_and_probes(
        &mut self,
        scene: &crate::render::RenderScene,
        asset_manager: &AssetManager,
    ) {
        let mut encoder: Option<wgpu::CommandEncoder> = None;

        // 1. Update Physical Sky-Atmosphere LUTs and Global Sky IBL strictly on dirty changes.
        let mut sky_encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Atmosphere & IBL Sync Encoder"),
            });
        let luts_updated = self
            .sky_atmosphere
            .sync_if_dirty(&mut sky_encoder, &self.uniforms.sky_uniform);
        let sky_updated = self.ibl_system.sync_if_dirty(
            &self.device,
            &mut sky_encoder,
            &self.uniforms.sky_bind_group,
            &self.uniforms.sky_uniform,
        );
        if sky_updated {
            self.uniforms.set_global_ibl(
                &self.device,
                self.ibl_system.irradiance_view(),
                self.ibl_system.prefiltered_view(),
                &self.ibl_system.brdf_lut_view,
            );
        }
        if luts_updated || sky_updated {
            encoder = Some(sky_encoder);
        }

        // 2. Fast-exit when no local ReflectionProbe entities are active in scene.
        if scene.reflection_probes.is_empty() {
            if !self.probe_cache.entries.is_empty() {
                self.probe_cache.entries.clear();
            }
            if let Some(enc) = encoder {
                self.queue.submit(std::iter::once(enc.finish()));
            }
            return;
        }

        self.probe_cache.seen_ids.clear();
        for p in &scene.reflection_probes {
            self.probe_cache.seen_ids.insert(p.entity_bits);
        }
        self.probe_cache
            .entries
            .retain(|k, _| self.probe_cache.seen_ids.contains(k));

        let current_ss_rev = self.uniforms.screen_space_rev();
        let ss_targets_changed = self.probe_cache.last_screen_space_rev != current_ss_rev;
        if ss_targets_changed {
            for entry in self.probe_cache.entries.values_mut() {
                entry.light_bind_group = self.uniforms.create_probe_light_bind_group(
                    &self.device,
                    &entry.irradiance_target.cube_view,
                    &entry.prefilter_target.cube_view,
                    &self.ibl_system.brdf_lut_view,
                    &entry.probe_uniform_buffer,
                );
            }
            self.probe_cache.last_screen_space_rev = current_ss_rev;
        }
        let current_palette_gen = self.uniforms.material_palette_gen;
        if self.probe_cache.last_material_palette_gen != current_palette_gen {
            for entry in self.probe_cache.entries.values_mut() {
                entry.face_camera_bind_groups = std::array::from_fn(|face| {
                    self.uniforms
                        .create_camera_bind_group(&self.device, &entry.face_camera_buffers[face])
                });
            }
            self.probe_cache.last_material_palette_gen = current_palette_gen;
        }

        let sky_sig = EnvironmentSignature::from_sky(
            &self.uniforms.sky_uniform,
            self.graphics_settings.shadow_resolution.as_u32().min(256),
        );

        let pipelines = self.probe_cache.pipelines.get_or_insert_with(|| {
            ProbeCapturePipelines::new(
                &self.device,
                &self.uniforms.camera_bind_group_layout,
                &self.uniforms.light_bind_group_layout,
                &self.shadow.shadow_bind_group_layout,
                &self.uniforms.material_bind_group_layout,
                &self.uniforms.sky_bind_group_layout,
            )
        });

        // Pre-allocate/update entries for every active probe without borrowing `self` incompatibly.
        let mut dirty_probes: Vec<ExtractedReflectionProbe> = Vec::new();
        for item in &scene.reflection_probes {
            let res = item.probe.sanitized().resolution;
            let sig = ProbeBakeSignature::from_probe(item, sky_sig);
            let entry = self
                .probe_cache
                .entries
                .entry(item.entity_bits)
                .or_insert_with(|| {
                    let (env_target, irradiance_target, prefilter_target) =
                        ae_pbr::ibl::IblConvolver::allocate_probe_targets(
                            &self.device,
                            res,
                            "Local ReflectionProbe",
                        );
                    let probe_uniform =
                        ReflectionProbeUniform::from_probe(item.center, &item.probe);
                    let probe_uniform_buffer =
                        self.device
                            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("Local ReflectionProbe Uniform Buffer"),
                                contents: bytemuck::bytes_of(&probe_uniform),
                                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                            });
                    let light_bind_group = self.uniforms.create_probe_light_bind_group(
                        &self.device,
                        &irradiance_target.cube_view,
                        &prefilter_target.cube_view,
                        &self.ibl_system.brdf_lut_view,
                        &probe_uniform_buffer,
                    );
                    let face_camera_buffers = std::array::from_fn(|_| {
                        self.device.create_buffer(&wgpu::BufferDescriptor {
                            label: Some("Probe Face Camera Buffer"),
                            size: core::mem::size_of::<ae_camera::CameraUniform>() as u64,
                            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                            mapped_at_creation: false,
                        })
                    });
                    let face_camera_bind_groups = std::array::from_fn(|face| {
                        self.uniforms
                            .create_camera_bind_group(&self.device, &face_camera_buffers[face])
                    });
                    CachedProbeEntry {
                        env_target,
                        irradiance_target,
                        prefilter_target,
                        probe_uniform_buffer,
                        light_bind_group,
                        face_camera_buffers,
                        face_camera_bind_groups,
                        last_signature: None,
                        last_dirty: false,
                    }
                });

            if entry.env_target.size != res {
                let (env_target, irradiance_target, prefilter_target) =
                    ae_pbr::ibl::IblConvolver::allocate_probe_targets(
                        &self.device,
                        res,
                        "Local ReflectionProbe",
                    );
                entry.env_target = env_target;
                entry.irradiance_target = irradiance_target;
                entry.prefilter_target = prefilter_target;
                entry.light_bind_group = self.uniforms.create_probe_light_bind_group(
                    &self.device,
                    &entry.irradiance_target.cube_view,
                    &entry.prefilter_target.cube_view,
                    &self.ibl_system.brdf_lut_view,
                    &entry.probe_uniform_buffer,
                );
                entry.last_signature = None;
            }

            let rising_dirty = item.probe.dirty && !entry.last_dirty;
            entry.last_dirty = item.probe.dirty;
            if entry.last_signature != Some(sig) || rising_dirty {
                let probe_uniform = ReflectionProbeUniform::from_probe(item.center, &item.probe);
                self.queue.write_buffer(
                    &entry.probe_uniform_buffer,
                    0,
                    bytemuck::bytes_of(&probe_uniform),
                );
                entry.last_signature = Some(sig);
                dirty_probes.push(*item);
            }
        }

        let _ = pipelines;
        if dirty_probes.is_empty() {
            if let Some(enc) = encoder {
                self.queue.submit(std::iter::once(enc.finish()));
            }
            return;
        }

        for item in &dirty_probes {
            self.probe_cache
                .ensure_depth_view(&self.device, item.probe.sanitized().resolution);
        }

        let mut enc = encoder.unwrap_or_else(|| {
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("ReflectionProbe Bake Encoder"),
                })
        });
        let draw_ctx = ProbeSceneDrawCtx {
            scene,
            model_batches: &self.frame_scratch.model_batches,
            model_instances: &self.frame_scratch.model_instances,
            asset_manager,
        };

        for item in &dirty_probes {
            let Some(entry) = self.probe_cache.entries.get(&item.entity_bits) else {
                continue;
            };
            let Some(pipelines) = self.probe_cache.pipelines.as_ref() else {
                continue;
            };
            let Some(depth_view) = self.probe_cache.depth_view_for(entry.env_target.size) else {
                continue;
            };

            for face in 0..6 {
                let mut cam_u = ae_camera::CameraUniform::new();
                cam_u.view_proj = cubemap_face_view_proj(item.center, face, 0.1, 1000.0);
                cam_u.camera_pos = [item.center[0], item.center[1], item.center[2], 1.0];
                self.queue.write_buffer(
                    &entry.face_camera_buffers[face],
                    0,
                    bytemuck::bytes_of(&cam_u),
                );

                let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("ReflectionProbe 6-Face Capture Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &entry.env_target.mip_face_views[0][face],
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: depth_view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });

                pass.set_bind_group(0, &entry.face_camera_bind_groups[face], &[]);
                pass.set_pipeline(&pipelines.sky_1x);
                pass.set_bind_group(1, &self.uniforms.sky_bind_group, &[]);
                pass.draw(0..3, 0..1);

                self.encode_probe_scene_geometry(
                    &mut pass,
                    pipelines,
                    &entry.face_camera_bind_groups[face],
                    &draw_ctx,
                );
            }

            self.ibl_system.convolver.convolve_cubemap(
                &self.device,
                &mut enc,
                &entry.env_target,
                &entry.irradiance_target,
                &entry.prefilter_target,
            );
        }

        self.queue.submit(std::iter::once(enc.finish()));
    }

    fn encode_probe_scene_geometry<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        pipelines: &'a ProbeCapturePipelines,
        face_cam_bg: &'a wgpu::BindGroup,
        ctx: &ProbeSceneDrawCtx<'a>,
    ) {
        if self.frame_scratch.all_instances.is_empty() {
            return;
        }
        pass.set_bind_group(0, face_cam_bg, &[]);
        pass.set_bind_group(1, &self.uniforms.probe_capture_light_bind_group, &[]);
        pass.set_bind_group(2, &self.shadow.shadow_bind_group, &[]);

        let primitives = [
            (
                &ctx.scene.triangle_instances[..],
                self.tri_start_offset(ctx.scene),
                &self.geometry.vertex_buffer,
                self.geometry.triangle_num_vertices,
            ),
            (
                &ctx.scene.cube_instances[..],
                self.tri_start_offset(ctx.scene) + ctx.scene.triangle_instances.len(),
                &self.geometry.cube_vertex_buffer,
                36,
            ),
            (
                &ctx.scene.sphere_instances[..],
                self.tri_start_offset(ctx.scene)
                    + ctx.scene.triangle_instances.len()
                    + ctx.scene.cube_instances.len(),
                &self.geometry.sphere_vertex_buffer,
                self.geometry.sphere_num_vertices,
            ),
            (
                &ctx.scene.cylinder_instances[..],
                self.tri_start_offset(ctx.scene)
                    + ctx.scene.triangle_instances.len()
                    + ctx.scene.cube_instances.len()
                    + ctx.scene.sphere_instances.len(),
                &self.geometry.cylinder_vertex_buffer,
                self.geometry.cylinder_num_vertices,
            ),
            (
                &ctx.scene.capsule_instances[..],
                self.tri_start_offset(ctx.scene)
                    + ctx.scene.triangle_instances.len()
                    + ctx.scene.cube_instances.len()
                    + ctx.scene.sphere_instances.len()
                    + ctx.scene.cylinder_instances.len(),
                &self.geometry.capsule_vertex_buffer,
                self.geometry.capsule_num_vertices,
            ),
            (
                &ctx.scene.torus_instances[..],
                self.tri_start_offset(ctx.scene)
                    + ctx.scene.triangle_instances.len()
                    + ctx.scene.cube_instances.len()
                    + ctx.scene.sphere_instances.len()
                    + ctx.scene.cylinder_instances.len()
                    + ctx.scene.capsule_instances.len(),
                &self.geometry.torus_vertex_buffer,
                self.geometry.torus_num_vertices,
            ),
        ];

        for (instances, buf_start, v_buf, num_verts) in primitives {
            if instances.is_empty() {
                continue;
            }
            pass.set_vertex_buffer(0, v_buf.slice(..));
            let mut cur = 0;
            while cur < instances.len() {
                let start = cur;
                let spec =
                    PrimitiveBatchSpec::from_item(&instances[cur], &ctx.scene.material_overrides);
                while cur < instances.len()
                    && spec.same_draw_batch(&instances[cur], &ctx.scene.material_overrides, false)
                {
                    cur += 1;
                }
                pass.set_pipeline(select_probe_pipeline(
                    pipelines,
                    false,
                    spec.is_mirrored,
                    spec.double_sided,
                ));
                let mat_ov =
                    resolve_material_override(&ctx.scene.material_overrides, spec.material_id);
                let (uniform, slots) = resolve_surface_material_spec(
                    None,
                    None,
                    spec.override_tex,
                    mat_ov,
                    &ctx.asset_manager.textures,
                );
                let cache_id =
                    self.material_cache
                        .resolve_id(&uniform, &slots, &ctx.asset_manager.textures);
                pass.set_bind_group(3, self.material_cache.bind_group(cache_id), &[]);
                self.geometry.bind_instance_streams(pass, buf_start + start);
                pass.draw(0..num_verts, 0..(cur - start) as u32);
            }
        }

        for batch in ctx.model_batches {
            if batch.instance_count == 0 {
                continue;
            }
            let Some(model) = ctx.asset_manager.models.get(batch.handle) else {
                continue;
            };
            pass.set_vertex_buffer(0, model.vertex_buffer.slice(..));
            pass.set_index_buffer(model.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            let instances = &ctx.model_instances
                [batch.instance_start..batch.instance_start + batch.instance_count];
            let mut cur = 0;
            while cur < instances.len() {
                let start = cur;
                let override_tex = instances[cur].texture;
                let mat_id = instances[cur].material_id;
                let mirrored = instances[cur].is_mirrored;
                while cur < instances.len()
                    && instances[cur].texture == override_tex
                    && instances[cur].material_id == mat_id
                    && instances[cur].is_mirrored == mirrored
                {
                    cur += 1;
                }
                self.geometry
                    .bind_instance_streams(pass, batch.buffer_offset + start);
                let count = (cur - start) as u32;
                let mat_ov = resolve_material_override(&ctx.scene.material_overrides, mat_id);
                let ov_double_sided = mat_ov.is_some_and(|m| m.double_sided);
                if model.submeshes.is_empty() {
                    pass.set_pipeline(select_probe_pipeline(
                        pipelines,
                        false,
                        mirrored,
                        ov_double_sided,
                    ));
                    let (uniform, slots) = resolve_surface_material_spec(
                        Some(model),
                        None,
                        override_tex,
                        mat_ov,
                        &ctx.asset_manager.textures,
                    );
                    let cache_id = self.material_cache.resolve_id(
                        &uniform,
                        &slots,
                        &ctx.asset_manager.textures,
                    );
                    pass.set_bind_group(3, self.material_cache.bind_group(cache_id), &[]);
                    pass.draw_indexed(0..model.num_indices, 0, 0..count);
                } else {
                    for submesh in &model.submeshes {
                        let is_cutout = match submesh.alpha_mode {
                            SubmeshAlphaMode::Opaque => false,
                            SubmeshAlphaMode::Mask => true,
                            SubmeshAlphaMode::Blend => continue,
                        };
                        pass.set_pipeline(select_probe_pipeline(
                            pipelines,
                            is_cutout,
                            mirrored,
                            submesh.double_sided || ov_double_sided,
                        ));
                        let (uniform, slots) = resolve_surface_material_spec(
                            Some(model),
                            Some(submesh),
                            override_tex,
                            mat_ov,
                            &ctx.asset_manager.textures,
                        );
                        let cache_id = self.material_cache.resolve_id(
                            &uniform,
                            &slots,
                            &ctx.asset_manager.textures,
                        );
                        pass.set_bind_group(3, self.material_cache.bind_group(cache_id), &[]);
                        pass.draw_indexed(
                            submesh.start_index..(submesh.start_index + submesh.index_count),
                            0,
                            0..count,
                        );
                    }
                }
            }
        }
    }

    #[inline]
    fn tri_start_offset(&self, _scene: &crate::render::RenderScene) -> usize {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::probe_depth_bucket;

    #[test]
    fn test_probe_depth_bucket_maps_exact_probe_resolutions() {
        assert_eq!(probe_depth_bucket(0), (0, 64));
        assert_eq!(probe_depth_bucket(64), (0, 64));
        assert_eq!(probe_depth_bucket(128), (1, 128));
        assert_eq!(probe_depth_bucket(256), (2, 256));
        assert_eq!(probe_depth_bucket(4096), (2, 256));
    }
}
