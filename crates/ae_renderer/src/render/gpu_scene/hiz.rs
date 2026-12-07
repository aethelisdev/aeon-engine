// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Forward-Z conservative `MAX` Hi-Z occlusion depth pyramid built from completed Z-Prepass depth.
//!
//! Stores farthest cell depth across every `2x2` downsample footprint (`mip[0]` copy from
//! `1x` `Depth32Float` followed by `R32Float` `MAX` mip chain reductions) so next-frame GPU
//! compute culling safely rejects completely occluded objects without popping.

use ae_post_process::{compute_hiz_mip_count, compute_hiz_mip_size};
use std::borrow::Cow;
use wgpu::util::DeviceExt;

const HIZ_WORKGROUP_SIZE: u32 = 8;

struct HizPyramidResources {
    width: u32,
    height: u32,
    mip_count: u32,
    texture: wgpu::Texture,
    full_view: wgpu::TextureView,
    copy_bg: wgpu::BindGroup,
    downsample_bgs: Vec<wgpu::BindGroup>,
    bound_prepass_gen: u64,
}

/// Manages conservative `MAX` Hi-Z occlusion targets and compute pyramid generation.
pub struct GpuOcclusionHiz {
    copy_bgl: wgpu::BindGroupLayout,
    copy_pipeline: wgpu::ComputePipeline,
    downsample_bgl: wgpu::BindGroupLayout,
    downsample_pipeline: wgpu::ComputePipeline,
    fallback_tex: wgpu::Texture,
    fallback_view: wgpu::TextureView,
    pyramid: Option<HizPyramidResources>,
    retired_textures: Vec<wgpu::Texture>,
    view_generation: u64,
    has_valid_history: bool,
    prev_view_proj: [[f32; 4]; 4],
}

impl GpuOcclusionHiz {
    /// Initializes compute pipelines and a 1x1 far-depth (`1.0`) fallback `R32Float` view.
    ///
    /// Allocates zero full-screen Hi-Z VRAM until [`Self::record_build`] observes an active Z-prepass target.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let fallback_tex = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("Occlusion Hi-Z Fallback 1x1"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            bytemuck::bytes_of(&1.0_f32),
        );
        let fallback_view = fallback_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let copy_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Occlusion Hi-Z MAX Copy BGL"),
            entries: &[
                bgl_tex_2d(0, wgpu::TextureSampleType::Depth),
                bgl_storage_r32f_wo(1),
            ],
        });
        let copy_pipeline = create_compute_pipeline(
            device,
            "Occlusion Hi-Z MAX Copy",
            &copy_bgl,
            include_str!("../../shaders/gpu_hiz_max_copy.wgsl"),
            "cs_hiz_max_copy",
        );

        let downsample_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Occlusion Hi-Z MAX Downsample BGL"),
            entries: &[
                bgl_tex_2d(0, wgpu::TextureSampleType::Float { filterable: false }),
                bgl_storage_r32f_wo(1),
            ],
        });
        let downsample_pipeline = create_compute_pipeline(
            device,
            "Occlusion Hi-Z MAX Downsample",
            &downsample_bgl,
            include_str!("../../shaders/gpu_hiz_max.wgsl"),
            "cs_hiz_max_downsample",
        );

        let identity = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        Self {
            copy_bgl,
            copy_pipeline,
            downsample_bgl,
            downsample_pipeline,
            fallback_tex,
            fallback_view,
            pyramid: None,
            retired_textures: Vec::new(),
            view_generation: 0,
            has_valid_history: false,
            prev_view_proj: identity,
        }
    }

    /// Marks previous-frame Hi-Z occlusion data stale (after resize, teleport, or disabling 3D).
    ///
    /// Advances `view_generation` when invalidating active history so [`super::GpuCullingSystem`]
    /// rebinds to the `1x1` fallback view before encoding.
    #[inline]
    pub fn invalidate_history(&mut self) {
        if self.has_valid_history {
            self.has_valid_history = false;
            self.view_generation = self.view_generation.wrapping_add(1);
        }
    }

    /// Destroys retired Hi-Z textures deferred until after `Queue::submit` completes command
    /// recording, reclaiming VRAM without invalidating in-frame compute dispatches.
    pub fn flush_retired(&mut self) {
        for tex in self.retired_textures.drain(..) {
            tex.destroy();
        }
    }

    /// Retires allocated Hi-Z pyramid textures when pre-pass depth targets are released,
    /// deferring `.destroy()` until [`Self::flush_retired`] runs after `Queue::submit`.
    pub fn release_targets(&mut self) {
        if let Some(old) = self.pyramid.take() {
            self.retired_textures.push(old.texture);
            self.view_generation = self.view_generation.wrapping_add(1);
        }
        self.has_valid_history = false;
    }

    /// Returns `(texture_view, width, height, mip_count, has_valid_history, view_generation)` for
    /// the current-frame compute culling shader before the new Z-prepass overwrites history.
    ///
    /// Binds `fallback_view` whenever history is invalid so pending mid-frame target rebuilds
    /// cannot invalidate active compute culling dispatches.
    #[must_use]
    pub fn culling_binding_info(&self) -> (&wgpu::TextureView, u32, u32, u32, bool, u64) {
        if self.has_valid_history
            && let Some(ref p) = self.pyramid
        {
            (
                &p.full_view,
                p.width,
                p.height,
                p.mip_count,
                true,
                self.view_generation,
            )
        } else {
            (&self.fallback_view, 1, 1, 1, false, self.view_generation)
        }
    }

    /// Returns the completed `view_proj` matrix matching the retained Hi-Z pyramid.
    #[inline]
    #[must_use]
    pub const fn prev_view_proj(&self) -> [[f32; 4]; 4] {
        self.prev_view_proj
    }

    /// Records `cs_hiz_max_copy` + full `MAX` downsample chain from the newly rendered `prepass_depth`.
    ///
    /// Automatically reallocates the pyramid (retiring old textures until post-submit
    /// [`Self::flush_retired`]) when dimensions or `prepass_gen` change, then commits
    /// `completed_view_proj` for next frame.
    /// Rebuilds the conservative `MAX` occlusion Hi-Z pyramid from the active 1x Z-prepass depth
    /// view and records the view-projection matrix for the next frame, returning compute dispatches.
    pub fn record_build(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        prepass_target: Option<(&wgpu::TextureView, u32, u32, u64)>,
        completed_view_proj: [[f32; 4]; 4],
    ) -> u32 {
        let Some((depth_view, width, height, prepass_gen)) = prepass_target else {
            self.release_targets();
            return 0;
        };
        if width == 0 || height == 0 {
            self.release_targets();
            return 0;
        }

        let needs_rebuild = match &self.pyramid {
            Some(p) => p.width != width || p.height != height || p.bound_prepass_gen != prepass_gen,
            None => true,
        };
        if needs_rebuild {
            self.rebuild_pyramid(device, depth_view, width, height, prepass_gen);
        }

        let Some(ref p) = self.pyramid else {
            return 0;
        };

        dispatch_2d(
            encoder,
            "Occlusion Hi-Z MAX Mip0 Copy",
            &self.copy_pipeline,
            &p.copy_bg,
            p.width,
            p.height,
        );
        for (idx, bg) in p.downsample_bgs.iter().enumerate() {
            let [mw, mh] = compute_hiz_mip_size(p.width, p.height, (idx + 1) as u32);
            dispatch_2d(
                encoder,
                "Occlusion Hi-Z MAX Downsample",
                &self.downsample_pipeline,
                bg,
                mw,
                mh,
            );
        }

        self.prev_view_proj = completed_view_proj;
        self.has_valid_history = true;
        1 + p.downsample_bgs.len() as u32
    }

    /// Returns estimated VRAM footprint (in bytes) held by the `MAX` Hi-Z mip pyramid.
    #[must_use]
    pub fn vram_bytes(&self) -> usize {
        let Some(ref p) = self.pyramid else {
            return 4; // 1x1 R32Float fallback
        };
        let px = (p.width as usize).saturating_mul(p.height as usize);
        (px.saturating_mul(4).saturating_mul(4)) / 3
    }

    fn rebuild_pyramid(
        &mut self,
        device: &wgpu::Device,
        prepass_depth_view: &wgpu::TextureView,
        width: u32,
        height: u32,
        prepass_gen: u64,
    ) {
        if let Some(old) = self.pyramid.take() {
            self.retired_textures.push(old.texture);
            self.view_generation = self.view_generation.wrapping_add(1);
        }
        let mip_count = compute_hiz_mip_count(width, height);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Occlusion Hi-Z MAX Pyramid"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: mip_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING,
            view_formats: &[],
        });
        let full_view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mip_views: Vec<wgpu::TextureView> = (0..mip_count)
            .map(|mip| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    label: Some("Occlusion Hi-Z MAX Mip View"),
                    base_mip_level: mip,
                    mip_level_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();

        let copy_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Occlusion Hi-Z MAX Copy BG"),
            layout: &self.copy_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(prepass_depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&mip_views[0]),
                },
            ],
        });
        let downsample_bgs = (1..mip_views.len())
            .map(|mip| {
                device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Occlusion Hi-Z MAX Downsample BG"),
                    layout: &self.downsample_bgl,
                    entries: &[
                        wgpu::BindGroupEntry {
                            binding: 0,
                            resource: wgpu::BindingResource::TextureView(&mip_views[mip - 1]),
                        },
                        wgpu::BindGroupEntry {
                            binding: 1,
                            resource: wgpu::BindingResource::TextureView(&mip_views[mip]),
                        },
                    ],
                })
            })
            .collect();

        let _ = &self.fallback_tex;
        self.pyramid = Some(HizPyramidResources {
            width,
            height,
            mip_count,
            texture,
            full_view,
            copy_bg,
            downsample_bgs,
            bound_prepass_gen: prepass_gen,
        });
        self.view_generation = self.view_generation.wrapping_add(1);
        self.has_valid_history = false;
    }
}

fn bgl_tex_2d(binding: u32, sample_type: wgpu::TextureSampleType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            view_dimension: wgpu::TextureViewDimension::D2,
            sample_type,
        },
        count: None,
    }
}

fn bgl_storage_r32f_wo(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: wgpu::TextureFormat::R32Float,
            view_dimension: wgpu::TextureViewDimension::D2,
        },
        count: None,
    }
}

fn create_compute_pipeline(
    device: &wgpu::Device,
    label: &str,
    bgl: &wgpu::BindGroupLayout,
    source: &'static str,
    entry_point: &str,
) -> wgpu::ComputePipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(source)),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(bgl)],
        immediate_size: 0,
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        module: &shader,
        entry_point: Some(entry_point),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    })
}

fn dispatch_2d(
    encoder: &mut wgpu::CommandEncoder,
    label: &str,
    pipeline: &wgpu::ComputePipeline,
    bind_group: &wgpu::BindGroup,
    width: u32,
    height: u32,
) {
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: Some(label),
        timestamp_writes: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, bind_group, &[]);
    pass.dispatch_workgroups(
        width.max(1).div_ceil(HIZ_WORKGROUP_SIZE),
        height.max(1).div_ceil(HIZ_WORKGROUP_SIZE),
        1,
    );
}