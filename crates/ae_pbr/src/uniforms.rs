// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU uniform buffer and bind-group manager for camera, lighting, PBR config, sky, and materials.

use crate::config::PbrGlobalConfigUniform;
use crate::material::create_material_bind_group_layout;
use crate::uniform_fallbacks::{
    CameraBindGroupSources, EnvironmentFallbackBindings, IndirectSceneFallbacks,
    build_camera_bind_group, create_camera_bind_group_layout, hash_material_palette,
};
use ae_light::{EnvironmentLightConfig, LightUniform, SkyUniform, evaluate_environment};
use wgpu::util::DeviceExt;

/// Central GPU uniform manager owning camera, global PBR config, scene light, procedural sky,
/// PBR material layout, and single-texture sprite layouts.
pub struct SceneUniforms {
    pub camera_bind_group: wgpu::BindGroup,
    pub camera_buffer: wgpu::Buffer,
    pub camera_bind_group_layout: wgpu::BindGroupLayout,
    pub camera_uniform: ae_camera::CameraUniform,

    pub pbr_config_buffer: wgpu::Buffer,
    pub pbr_config_uniform: PbrGlobalConfigUniform,
    /// Read-only storage buffer storing per-material [`crate::PbrMaterialUniform`] entries for
    /// `@group(0) @binding(2) material_palette` indexed draws.
    pub material_palette_buffer: wgpu::Buffer,
    /// Current capacity in [`crate::PbrMaterialUniform`] elements allocated in `material_palette_buffer`.
    pub material_palette_capacity: usize,
    /// Monotonic generation counter incremented whenever `material_palette_buffer` reallocates.
    pub material_palette_gen: u64,
    material_palette_hash: u64,
    material_palette_len: usize,

    pub light_bind_group: wgpu::BindGroup,
    /// Global sky light bind group paired with `1x1` neutral GTAO/SSR fallbacks for view-independent cubemap captures.
    pub probe_capture_light_bind_group: wgpu::BindGroup,
    pub light_buffer: wgpu::Buffer,
    pub light_bind_group_layout: wgpu::BindGroupLayout,
    pub light_uniform: LightUniform,

    pub material_bind_group_layout: wgpu::BindGroupLayout,
    pub texture_bind_group_layout: wgpu::BindGroupLayout,

    pub sky_bind_group: wgpu::BindGroup,
    pub sky_buffer: wgpu::Buffer,
    pub sky_bind_group_layout: wgpu::BindGroupLayout,
    pub sky_uniform: SkyUniform,
    pub start_time: std::time::Instant,
    live_irradiance_view: Option<wgpu::TextureView>,
    live_prefiltered_view: Option<wgpu::TextureView>,
    live_brdf_lut_view: Option<wgpu::TextureView>,
    live_gtao_view: Option<wgpu::TextureView>,
    live_ssr_view: Option<wgpu::TextureView>,
    screen_space_rev: u64,
    _env_fallbacks: EnvironmentFallbackBindings,
    indirect_fallbacks: IndirectSceneFallbacks,
    live_indirect_sources: Option<(wgpu::Buffer, wgpu::Buffer, wgpu::Buffer)>,
    bound_indirect_key: (u64, u64),
}

fn create_sky_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let lut_tex = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            view_dimension: wgpu::TextureViewDimension::D2,
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
        },
        count: None,
    };
    let sampler_entry = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("sky_bind_group_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            lut_tex(1),
            lut_tex(2),
            sampler_entry(3),
            sampler_entry(4),
        ],
    })
}

fn assemble_sky_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sky_buffer: &wgpu::Buffer,
    transmittance_view: &wgpu::TextureView,
    sky_view: &wgpu::TextureView,
    env: &EnvironmentFallbackBindings,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("sky_bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: sky_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(transmittance_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(sky_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::Sampler(&env.sky_lut_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&env.sky_trans_sampler),
            },
        ],
    })
}

/// Initial slot count allocated for `@group(0) @binding(2) material_palette`.
const INITIAL_MATERIAL_PALETTE_CAPACITY: usize = 64;

fn create_camera_group(
    device: &wgpu::Device,
    camera_uniform: &ae_camera::CameraUniform,
    pbr_config: &PbrGlobalConfigUniform,
    indirect_fallbacks: &IndirectSceneFallbacks,
) -> (
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::Buffer,
    wgpu::BindGroupLayout,
    wgpu::BindGroup,
) {
    let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Camera Buffer"),
        contents: bytemuck::bytes_of(camera_uniform),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let pbr_config_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("PBR Global Config Buffer"),
        contents: bytemuck::bytes_of(pbr_config),
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
    });
    let initial_palette =
        vec![crate::PbrMaterialUniform::default(); INITIAL_MATERIAL_PALETTE_CAPACITY];
    let material_palette_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("PBR Material Palette Buffer"),
        contents: bytemuck::cast_slice(&initial_palette),
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    });
    let bgl = create_camera_bind_group_layout(device);
    let bg = build_camera_bind_group(
        device,
        &bgl,
        &CameraBindGroupSources {
            camera_buffer: &camera_buffer,
            pbr_config_buffer: &pbr_config_buffer,
            material_palette_buffer: &material_palette_buffer,
            indirect_instances: &indirect_fallbacks.instance_buffer,
            indirect_metas: &indirect_fallbacks.meta_buffer,
            indirect_visible_ids: &indirect_fallbacks.visible_ids_buffer,
        },
        "camera_bind_group",
    );
    (
        camera_buffer,
        pbr_config_buffer,
        material_palette_buffer,
        bgl,
        bg,
    )
}

fn create_light_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let sampled_tex =
        |binding: u32, dimension: wgpu::TextureViewDimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                multisampled: false,
                view_dimension: dimension,
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
            },
            count: None,
        };
    let filtering_sampler = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    };

    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("light_bind_group_layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            sampled_tex(1, wgpu::TextureViewDimension::Cube),
            sampled_tex(2, wgpu::TextureViewDimension::Cube),
            sampled_tex(3, wgpu::TextureViewDimension::D2),
            filtering_sampler(4),
            sampled_tex(5, wgpu::TextureViewDimension::D2),
            sampled_tex(6, wgpu::TextureViewDimension::D2),
            filtering_sampler(7),
            wgpu::BindGroupLayoutEntry {
                binding: 8,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

struct LightBindGroupResources<'a> {
    light_buffer: &'a wgpu::Buffer,
    irradiance_view: &'a wgpu::TextureView,
    prefiltered_view: &'a wgpu::TextureView,
    brdf_lut_view: &'a wgpu::TextureView,
    gtao_view: &'a wgpu::TextureView,
    ssr_view: &'a wgpu::TextureView,
    probe_buffer: &'a wgpu::Buffer,
    env: &'a EnvironmentFallbackBindings,
}

fn assemble_light_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    res: &LightBindGroupResources<'_>,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("light_bind_group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: res.light_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(res.irradiance_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(res.prefiltered_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(res.brdf_lut_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(&res.env.ibl_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(res.gtao_view),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::TextureView(res.ssr_view),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::Sampler(&res.env.screen_sampler),
            },
            wgpu::BindGroupEntry {
                binding: 8,
                resource: res.probe_buffer.as_entire_binding(),
            },
        ],
    })
}

fn build_light_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    light_buffer: &wgpu::Buffer,
    env: &EnvironmentFallbackBindings,
) -> wgpu::BindGroup {
    assemble_light_bind_group(
        device,
        layout,
        &LightBindGroupResources {
            light_buffer,
            irradiance_view: &env.ibl_irradiance_view,
            prefiltered_view: &env.ibl_prefiltered_view,
            brdf_lut_view: &env.ibl_brdf_lut_view,
            gtao_view: &env.gtao_view,
            ssr_view: &env.ssr_view,
            probe_buffer: &env.global_probe_buffer,
            env,
        },
    )
}

/// Creates the shared 2-binding `@group` layout `(texture_2d<f32>, sampler)` used by 2D and 3D texture uploads.
#[must_use]
pub fn create_texture_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    multisampled: false,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            },
        ],
        label: Some("texture_bind_group_layout"),
    })
}

impl SceneUniforms {
    /// Initializes GPU uniform buffers and bind group layouts for camera, PBR config,
    /// lighting/IBL, sky, multi-map PBR materials, and single-texture sprites.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, camera: &ae_camera::Camera) -> Self {
        let mut camera_uniform = ae_camera::CameraUniform::new();
        camera_uniform.update_view_proj(camera);
        let pbr_config_uniform = PbrGlobalConfigUniform::default();
        let indirect_fallbacks = IndirectSceneFallbacks::new(device);
        let (
            camera_buffer,
            pbr_config_buffer,
            material_palette_buffer,
            camera_bind_group_layout,
            camera_bind_group,
        ) = create_camera_group(
            device,
            &camera_uniform,
            &pbr_config_uniform,
            &indirect_fallbacks,
        );

        let light_uniform = LightUniform::default();
        let light_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Light Buffer"),
            contents: bytemuck::bytes_of(&light_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let light_bind_group_layout = create_light_bind_group_layout(device);
        let env_fallbacks = EnvironmentFallbackBindings::new(device, queue);
        let light_bind_group = build_light_bind_group(
            device,
            &light_bind_group_layout,
            &light_buffer,
            &env_fallbacks,
        );
        let probe_capture_light_bind_group = build_light_bind_group(
            device,
            &light_bind_group_layout,
            &light_buffer,
            &env_fallbacks,
        );

        let material_bind_group_layout = create_material_bind_group_layout(device);
        let texture_bind_group_layout = create_texture_bind_group_layout(device);

        let sky_uniform = SkyUniform::default();
        let sky_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Sky Buffer"),
            contents: bytemuck::bytes_of(&sky_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let sky_bind_group_layout = create_sky_bind_group_layout(device);
        let sky_bind_group = assemble_sky_bind_group(
            device,
            &sky_bind_group_layout,
            &sky_buffer,
            &env_fallbacks.sky_lut_fallback_view,
            &env_fallbacks.sky_lut_fallback_view,
            &env_fallbacks,
        );

        Self {
            camera_bind_group,
            camera_buffer,
            camera_bind_group_layout,
            camera_uniform,
            pbr_config_buffer,
            pbr_config_uniform,
            material_palette_buffer,
            material_palette_capacity: INITIAL_MATERIAL_PALETTE_CAPACITY,
            material_palette_gen: 0,
            material_palette_hash: 0,
            material_palette_len: 0,
            light_bind_group,
            probe_capture_light_bind_group,
            light_buffer,
            light_bind_group_layout,
            light_uniform,
            material_bind_group_layout,
            texture_bind_group_layout,
            sky_bind_group,
            sky_buffer,
            sky_bind_group_layout,
            sky_uniform,
            start_time: std::time::Instant::now(),
            live_irradiance_view: None,
            live_prefiltered_view: None,
            live_brdf_lut_view: None,
            live_gtao_view: None,
            live_ssr_view: None,
            screen_space_rev: 0,
            _env_fallbacks: env_fallbacks,
            indirect_fallbacks,
            live_indirect_sources: None,
            bound_indirect_key: (u64::MAX, u64::MAX),
        }
    }

    /// Updates and uploads the camera view-projection uniform buffer.
    pub fn update(&mut self, queue: &wgpu::Queue, camera: &ae_camera::Camera) {
        self.camera_uniform.update_view_proj(camera);
        queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::cast_slice(&[self.camera_uniform]),
        );
    }

    /// Uploads updated global PBR quality tier and feature flags when changed.
    pub fn update_pbr_config(&mut self, queue: &wgpu::Queue, config: PbrGlobalConfigUniform) {
        if self.pbr_config_uniform == config {
            return;
        }
        self.pbr_config_uniform = config;
        queue.write_buffer(
            &self.pbr_config_buffer,
            0,
            bytemuck::cast_slice(&[self.pbr_config_uniform]),
        );
    }

    /// Replaces `@group(1)` sky atmosphere LUT texture views with live baked Transmittance & Sky-View LUTs.
    pub fn set_sky_luts(
        &mut self,
        device: &wgpu::Device,
        transmittance_view: &wgpu::TextureView,
        sky_view: &wgpu::TextureView,
    ) {
        self.sky_bind_group = assemble_sky_bind_group(
            device,
            &self.sky_bind_group_layout,
            &self.sky_buffer,
            transmittance_view,
            sky_view,
            &self._env_fallbacks,
        );
    }

    fn rebuild_global_light_bind_group(&mut self, device: &wgpu::Device) {
        let irr = self
            .live_irradiance_view
            .as_ref()
            .unwrap_or(&self._env_fallbacks.ibl_irradiance_view);
        let pref = self
            .live_prefiltered_view
            .as_ref()
            .unwrap_or(&self._env_fallbacks.ibl_prefiltered_view);
        let brdf = self
            .live_brdf_lut_view
            .as_ref()
            .unwrap_or(&self._env_fallbacks.ibl_brdf_lut_view);

        self.light_bind_group = assemble_light_bind_group(
            device,
            &self.light_bind_group_layout,
            &LightBindGroupResources {
                light_buffer: &self.light_buffer,
                irradiance_view: irr,
                prefiltered_view: pref,
                brdf_lut_view: brdf,
                gtao_view: self
                    .live_gtao_view
                    .as_ref()
                    .unwrap_or(&self._env_fallbacks.gtao_view),
                ssr_view: self
                    .live_ssr_view
                    .as_ref()
                    .unwrap_or(&self._env_fallbacks.ssr_view),
                probe_buffer: &self._env_fallbacks.global_probe_buffer,
                env: &self._env_fallbacks,
            },
        );
        self.probe_capture_light_bind_group = assemble_light_bind_group(
            device,
            &self.light_bind_group_layout,
            &LightBindGroupResources {
                light_buffer: &self.light_buffer,
                irradiance_view: irr,
                prefiltered_view: pref,
                brdf_lut_view: brdf,
                gtao_view: &self._env_fallbacks.gtao_view,
                ssr_view: &self._env_fallbacks.ssr_view,
                probe_buffer: &self._env_fallbacks.global_probe_buffer,
                env: &self._env_fallbacks,
            },
        );
    }

    /// Replaces global `@group(1)` IBL texture views with live Split-Sum cubemaps and BRDF LUT.
    pub fn set_global_ibl(
        &mut self,
        device: &wgpu::Device,
        irradiance_view: &wgpu::TextureView,
        prefiltered_view: &wgpu::TextureView,
        brdf_lut_view: &wgpu::TextureView,
    ) {
        self.live_irradiance_view = Some(irradiance_view.clone());
        self.live_prefiltered_view = Some(prefiltered_view.clone());
        self.live_brdf_lut_view = Some(brdf_lut_view.clone());
        self.rebuild_global_light_bind_group(device);
    }

    /// Binds live Stage 5 screen-space `gtao_texture` and `ssr_texture` views into `@group(1)`
    /// or restores `1x1` neutral fallbacks when `None` is passed.
    pub fn set_screen_space_targets(
        &mut self,
        device: &wgpu::Device,
        gtao_view: Option<&wgpu::TextureView>,
        ssr_view: Option<&wgpu::TextureView>,
    ) {
        self.live_gtao_view = gtao_view.cloned();
        self.live_ssr_view = ssr_view.cloned();
        self.screen_space_rev = self.screen_space_rev.wrapping_add(1);
        self.rebuild_global_light_bind_group(device);
    }

    /// Monotonic revision incremented whenever Stage 5 screen-space `@group(1)` target views change.
    #[inline]
    #[must_use]
    pub const fn screen_space_rev(&self) -> u64 {
        self.screen_space_rev
    }

    /// Creates a localized `@group(1)` bind group overriding IBL cubemaps and parallax volume
    /// bounds for a captured [`ae_plugin_api::ReflectionProbe`].
    #[must_use]
    pub fn create_probe_light_bind_group(
        &self,
        device: &wgpu::Device,
        irradiance_view: &wgpu::TextureView,
        prefiltered_view: &wgpu::TextureView,
        brdf_lut_view: &wgpu::TextureView,
        probe_buffer: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        assemble_light_bind_group(
            device,
            &self.light_bind_group_layout,
            &LightBindGroupResources {
                light_buffer: &self.light_buffer,
                irradiance_view,
                prefiltered_view,
                brdf_lut_view,
                gtao_view: self
                    .live_gtao_view
                    .as_ref()
                    .unwrap_or(&self._env_fallbacks.gtao_view),
                ssr_view: self
                    .live_ssr_view
                    .as_ref()
                    .unwrap_or(&self._env_fallbacks.ssr_view),
                probe_buffer,
                env: &self._env_fallbacks,
            },
        )
    }

    fn active_indirect_buffers(&self) -> (&wgpu::Buffer, &wgpu::Buffer, &wgpu::Buffer) {
        match &self.live_indirect_sources {
            Some((inst, meta, vis)) => (inst, meta, vis),
            None => (
                &self.indirect_fallbacks.instance_buffer,
                &self.indirect_fallbacks.meta_buffer,
                &self.indirect_fallbacks.visible_ids_buffer,
            ),
        }
    }

    fn rebuild_camera_bind_group(&mut self, device: &wgpu::Device) {
        let (indirect_instances, indirect_metas, indirect_visible_ids) =
            self.active_indirect_buffers();
        self.camera_bind_group = build_camera_bind_group(
            device,
            &self.camera_bind_group_layout,
            &CameraBindGroupSources {
                camera_buffer: &self.camera_buffer,
                pbr_config_buffer: &self.pbr_config_buffer,
                material_palette_buffer: &self.material_palette_buffer,
                indirect_instances,
                indirect_metas,
                indirect_visible_ids,
            },
            "camera_bind_group",
        );
    }

    /// Rebinds `@group(0) @binding(3..5)` onto retained GPU scene instance/meta and visible ID
    /// buffers whenever `(scene_gen, visible_ids_gen)` changes (zero steady-state work).
    pub fn bind_indirect_scene(
        &mut self,
        device: &wgpu::Device,
        instances: &wgpu::Buffer,
        metas: &wgpu::Buffer,
        visible_ids: &wgpu::Buffer,
        gen_key: (u64, u64),
    ) -> bool {
        if self.live_indirect_sources.is_some() && self.bound_indirect_key == gen_key {
            return false;
        }
        self.live_indirect_sources = Some((instances.clone(), metas.clone(), visible_ids.clone()));
        self.bound_indirect_key = gen_key;
        self.rebuild_camera_bind_group(device);
        self.material_palette_gen = self.material_palette_gen.wrapping_add(1);
        true
    }

    /// Creates a `@group(0)` camera bind group for an auxiliary camera buffer (such as a probe face
    /// capture view) paired with the live global PBR config uniform buffer.
    #[must_use]
    pub fn create_camera_bind_group(
        &self,
        device: &wgpu::Device,
        camera_buffer: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        let (indirect_instances, indirect_metas, indirect_visible_ids) =
            self.active_indirect_buffers();
        build_camera_bind_group(
            device,
            &self.camera_bind_group_layout,
            &CameraBindGroupSources {
                camera_buffer,
                pbr_config_buffer: &self.pbr_config_buffer,
                material_palette_buffer: &self.material_palette_buffer,
                indirect_instances,
                indirect_metas,
                indirect_visible_ids,
            },
            "Auxiliary Camera BindGroup",
        )
    }

    /// Uploads a frame's compacted GPU [`crate::PbrMaterialUniform`] palette to `@group(0) @binding(2)`.
    ///
    /// Returns `true` when the backing storage buffer reallocated and rebuilt `self.camera_bind_group`,
    /// signaling subsystems with cached camera bind groups (such as local reflection probe faces)
    /// to rebind against the updated `material_palette_buffer`.
    pub fn update_material_palette(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        palette: &[crate::PbrMaterialUniform],
    ) -> bool {
        let fallback = [crate::PbrMaterialUniform::default()];
        let upload_slice = if palette.is_empty() {
            &fallback[..]
        } else {
            palette
        };
        let hash = hash_material_palette(upload_slice);
        if self.material_palette_len == upload_slice.len() && self.material_palette_hash == hash {
            return false;
        }
        self.material_palette_len = upload_slice.len();
        self.material_palette_hash = hash;

        let mut resized = false;
        if upload_slice.len() > self.material_palette_capacity {
            let new_cap = upload_slice
                .len()
                .next_power_of_two()
                .max(INITIAL_MATERIAL_PALETTE_CAPACITY);
            self.material_palette_buffer.destroy();
            self.material_palette_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("PBR Material Palette Buffer"),
                size: (new_cap * std::mem::size_of::<crate::PbrMaterialUniform>())
                    as wgpu::BufferAddress,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.material_palette_capacity = new_cap;
            self.rebuild_camera_bind_group(device);
            self.material_palette_gen = self.material_palette_gen.wrapping_add(1);
            resized = true;
        }

        queue.write_buffer(
            &self.material_palette_buffer,
            0,
            bytemuck::cast_slice(upload_slice),
        );
        resized
    }

    /// Synchronizes procedural sky, directional light, and dynamic point lights into GPU uniforms.
    pub fn update_environment(
        &mut self,
        queue: &wgpu::Queue,
        config: &EnvironmentLightConfig,
        scene_lights: &LightUniform,
    ) {
        let eval = evaluate_environment(
            config,
            self.start_time.elapsed().as_secs_f32(),
            self.light_uniform.grid_scale,
        );
        self.sky_uniform = eval.sky;
        self.light_uniform = eval.light;
        self.light_uniform.point_light_count = scene_lights.point_light_count;
        self.light_uniform.point_lights = scene_lights.point_lights;

        queue.write_buffer(
            &self.sky_buffer,
            0,
            bytemuck::cast_slice(&[self.sky_uniform]),
        );
        queue.write_buffer(
            &self.light_buffer,
            0,
            bytemuck::cast_slice(&[self.light_uniform]),
        );
    }
}
