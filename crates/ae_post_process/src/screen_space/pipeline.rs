// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU compute pipeline orchestration for Forward-Z Hi-Z `MIN` generation, GTAO, and SSR.
//!
//! Pre-builds per-resize compute bind groups so per-frame execution allocates zero heap buffers
//! or WebGPU descriptor objects. When `ScreenSpaceConfig::is_active()` is `false`, releases GPU
//! target memory and performs zero command passes.

use super::config::{
    ScreenSpaceCameraData, ScreenSpaceConfig, ScreenSpaceUniform, compute_hiz_mip_size,
};
use super::targets::{GTAO_TARGET_FORMAT, HIZ_DEPTH_FORMAT, SSR_TARGET_FORMAT, ScreenSpaceTargets};
use std::borrow::Cow;
use wgpu::util::DeviceExt;

const WORKGROUP_SIZE: u32 = 8;

struct ScreenSpaceBindBundle {
    hiz_copy_bg: wgpu::BindGroup,
    hiz_downsample_bgs: Vec<wgpu::BindGroup>,
    gtao_trace_bg: wgpu::BindGroup,
    gtao_denoise_bg: wgpu::BindGroup,
    ssr_trace_bg_slot0: wgpu::BindGroup,
    ssr_trace_bg_slot1: wgpu::BindGroup,
    ssr_resolve_bg: wgpu::BindGroup,
}

/// Manages compute pipelines, target allocation lifecycle, `prev_view_proj` history, and
/// bind groups for Hi-Z `MIN`, GTAO, and Hi-Z SSR.
pub struct ScreenSpacePass {
    uniform_buffer: wgpu::Buffer,
    dummy_ao_view: wgpu::TextureView,
    linear_sampler: wgpu::Sampler,

    hiz_copy_bgl: wgpu::BindGroupLayout,
    hiz_copy_pipeline: wgpu::ComputePipeline,
    hiz_downsample_bgl: wgpu::BindGroupLayout,
    hiz_downsample_pipeline: wgpu::ComputePipeline,

    gtao_bgl: wgpu::BindGroupLayout,
    gtao_trace_pipeline: wgpu::ComputePipeline,
    gtao_denoise_pipeline: wgpu::ComputePipeline,

    ssr_bgl: wgpu::BindGroupLayout,
    ssr_trace_pipeline: wgpu::ComputePipeline,
    ssr_resolve_pipeline: wgpu::ComputePipeline,

    targets: Option<ScreenSpaceTargets>,
    binds: Option<ScreenSpaceBindBundle>,
    bound_scene_views: [Option<wgpu::TextureView>; 2],
    prev_view_proj: [[f32; 4]; 4],
    has_prev_camera: bool,
    last_uploaded_uniform: Option<ScreenSpaceUniform>,
    generation: u64,
}

fn bgl_compute_tex(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayoutEntry {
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

fn bgl_compute_storage_wo(binding: u32, format: wgpu::TextureFormat) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format,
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

fn dispatch_compute_2d(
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
        width.max(1).div_ceil(WORKGROUP_SIZE),
        height.max(1).div_ceil(WORKGROUP_SIZE),
        1,
    );
}

impl ScreenSpacePass {
    /// Initializes compute pipelines and uniforms without allocating full-screen targets until activated.
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let identity = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let dummy_ao = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("ScreenSpace Dummy 1x1"),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: GTAO_TARGET_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &[255, 255, 255, 255],
        );
        let dummy_ao_view = dummy_ao.create_view(&wgpu::TextureViewDescriptor::default());
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("SSR Prev HDR Linear Clamp Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let zero_uniform = bytemuck::Zeroable::zeroed();
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("ScreenSpace Uniform Buffer"),
            contents: bytemuck::bytes_of::<ScreenSpaceUniform>(&zero_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let hiz_copy_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Hi-Z Copy BGL"),
            entries: &[
                bgl_compute_tex(0, wgpu::TextureSampleType::Depth),
                bgl_compute_storage_wo(1, HIZ_DEPTH_FORMAT),
            ],
        });
        let hiz_copy_pipeline = create_compute_pipeline(
            device,
            "Hi-Z Depth Copy",
            &hiz_copy_bgl,
            include_str!("../shaders/hiz_copy.wgsl"),
            "cs_depth_copy",
        );

        let non_filterable = wgpu::TextureSampleType::Float { filterable: false };
        let filterable = wgpu::TextureSampleType::Float { filterable: true };

        let hiz_downsample_bgl =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Hi-Z Downsample MIN BGL"),
                entries: &[
                    bgl_compute_tex(0, non_filterable),
                    bgl_compute_storage_wo(1, HIZ_DEPTH_FORMAT),
                ],
            });
        let hiz_downsample_pipeline = create_compute_pipeline(
            device,
            "Hi-Z Downsample MIN",
            &hiz_downsample_bgl,
            include_str!("../shaders/hiz_min.wgsl"),
            "cs_downsample_min",
        );

        let uniform_entry = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };

        let gtao_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GTAO Compute BGL"),
            entries: &[
                uniform_entry,
                bgl_compute_tex(1, non_filterable),
                bgl_compute_tex(2, filterable),
                bgl_compute_tex(3, filterable),
                bgl_compute_storage_wo(4, GTAO_TARGET_FORMAT),
            ],
        });
        let gtao_shader = include_str!("../shaders/gtao.wgsl");
        let gtao_trace_pipeline = create_compute_pipeline(
            device,
            "GTAO Horizon Trace",
            &gtao_bgl,
            gtao_shader,
            "cs_gtao",
        );
        let gtao_denoise_pipeline = create_compute_pipeline(
            device,
            "GTAO Bilateral Denoise",
            &gtao_bgl,
            gtao_shader,
            "cs_gtao_denoise",
        );

        let ssr_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SSR Compute BGL"),
            entries: &[
                uniform_entry,
                bgl_compute_tex(1, non_filterable),
                bgl_compute_tex(2, filterable),
                bgl_compute_tex(3, filterable),
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                bgl_compute_storage_wo(5, SSR_TARGET_FORMAT),
            ],
        });
        let ssr_shader = include_str!("../shaders/ssr.wgsl");
        let ssr_trace_pipeline = create_compute_pipeline(
            device,
            "Hi-Z SSR Trace",
            &ssr_bgl,
            ssr_shader,
            "cs_ssr_trace",
        );
        let ssr_resolve_pipeline = create_compute_pipeline(
            device,
            "SSR Bilateral Resolve",
            &ssr_bgl,
            ssr_shader,
            "cs_ssr_resolve",
        );

        Self {
            uniform_buffer,
            dummy_ao_view,
            linear_sampler,
            hiz_copy_bgl,
            hiz_copy_pipeline,
            hiz_downsample_bgl,
            hiz_downsample_pipeline,
            gtao_bgl,
            gtao_trace_pipeline,
            gtao_denoise_pipeline,
            ssr_bgl,
            ssr_trace_pipeline,
            ssr_resolve_pipeline,
            targets: None,
            binds: None,
            bound_scene_views: [None, None],
            prev_view_proj: identity,
            has_prev_camera: false,
            last_uploaded_uniform: None,
            generation: 0,
        }
    }

    /// Monotonic revision incremented whenever active targets are allocated, resized, or released.
    #[inline]
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }

    /// Returns `true` when screen-space targets are currently allocated for this viewport.
    #[inline]
    #[must_use]
    pub const fn has_targets(&self) -> bool {
        self.targets.is_some()
    }

    /// Returns active Z-prepass `(depth_view, normal_roughness_view)` when screen-space targets exist.
    #[inline]
    #[must_use]
    pub fn prepass_targets(&self) -> Option<(&wgpu::TextureView, &wgpu::TextureView)> {
        self.targets
            .as_ref()
            .map(|t| (&t.prepass_depth_view, &t.prepass_normal_view))
    }

    /// Returns active Z-prepass depth target metadata `(depth_view, width, height, generation)`
    /// for building hierarchical occlusion pyramids.
    #[inline]
    #[must_use]
    pub fn prepass_depth_target(&self) -> Option<(&wgpu::TextureView, u32, u32, u64)> {
        self.targets
            .as_ref()
            .map(|t| (&t.prepass_depth_view, t.width, t.height, self.generation))
    }

    /// Returns live `(gtao_view, ssr_view)` output views when active.
    #[inline]
    #[must_use]
    pub fn output_views(&self) -> Option<(&wgpu::TextureView, &wgpu::TextureView)> {
        self.targets.as_ref().map(|t| (&t.gtao_view, &t.ssr_view))
    }

    /// Marks previous-frame camera reprojection history invalid (on resize, mode switch, or teleport).
    #[inline]
    pub fn invalidate_history(&mut self) {
        self.has_prev_camera = false;
    }

    /// Forces pre-built SSR scene bind groups to rebind on the next [`ScreenSpacePass::sync_targets`] call.
    #[inline]
    pub fn invalidate_scene_bindings(&mut self) {
        self.has_prev_camera = false;
        self.bound_scene_views = [None, None];
    }

    /// Synchronizes target allocation and pre-built bind groups for `(width, height)`, `config`,
    /// and ping-pong scene texture views `scene_views = [slot_0_view, slot_1_view]`.
    pub fn sync_targets(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
        config: ScreenSpaceConfig,
        scene_views: [&wgpu::TextureView; 2],
        force_rebind_scene_views: bool,
    ) {
        let w = width.max(1);
        let h = height.max(1);
        if !config.is_active() {
            if self.targets.is_some() {
                self.targets = None;
                self.binds = None;
                self.bound_scene_views = [None, None];
                self.has_prev_camera = false;
                self.generation = self.generation.wrapping_add(1);
            }
            return;
        }

        let needs_alloc = self
            .targets
            .as_ref()
            .is_none_or(|t| t.width != w || t.height != h);

        if needs_alloc {
            let targets = ScreenSpaceTargets::new(device, w, h);
            self.bound_scene_views = [Some(scene_views[0].clone()), Some(scene_views[1].clone())];
            self.binds = Some(self.build_bind_bundle(device, &targets, scene_views));
            self.targets = Some(targets);
            self.has_prev_camera = false;
            self.generation = self.generation.wrapping_add(1);
        } else if (force_rebind_scene_views || self.bound_scene_views[0].is_none())
            && let Some(ref targets) = self.targets
        {
            self.bound_scene_views = [Some(scene_views[0].clone()), Some(scene_views[1].clone())];
            self.binds = Some(self.build_bind_bundle(device, targets, scene_views));
        }
    }

    fn build_bind_bundle(
        &self,
        device: &wgpu::Device,
        targets: &ScreenSpaceTargets,
        scene_views: [&wgpu::TextureView; 2],
    ) -> ScreenSpaceBindBundle {
        let hiz_copy_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Hi-Z Copy Mip0 BG"),
            layout: &self.hiz_copy_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&targets.prepass_depth_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&targets.hiz_mip_views[0]),
                },
            ],
        });

        let mut hiz_downsample_bgs =
            Vec::with_capacity(targets.hiz_mip_views.len().saturating_sub(1));
        for mip in 1..targets.hiz_mip_views.len() {
            hiz_downsample_bgs.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Hi-Z Downsample MIN BG"),
                layout: &self.hiz_downsample_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(
                            &targets.hiz_mip_views[mip - 1],
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&targets.hiz_mip_views[mip]),
                    },
                ],
            }));
        }

        let build_gtao_bg = |label: &str, read_ao: &wgpu::TextureView, dst: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.gtao_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&targets.hiz_full_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&targets.prepass_normal_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(read_ao),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(dst),
                    },
                ],
            })
        };

        let gtao_trace_bg =
            build_gtao_bg("GTAO Trace BG", &self.dummy_ao_view, &targets.ao_raw_view);
        let gtao_denoise_bg =
            build_gtao_bg("GTAO Denoise BG", &targets.ao_raw_view, &targets.gtao_view);

        let build_ssr_bg = |label: &str, src_hdr: &wgpu::TextureView, dst: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &self.ssr_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: self.uniform_buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&targets.hiz_full_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&targets.prepass_normal_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(src_hdr),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::Sampler(&self.linear_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 5,
                        resource: wgpu::BindingResource::TextureView(dst),
                    },
                ],
            })
        };

        let ssr_trace_bg_slot0 = build_ssr_bg(
            "SSR Trace Prev Slot 0 BG",
            scene_views[0],
            &targets.ssr_raw_view,
        );
        let ssr_trace_bg_slot1 = build_ssr_bg(
            "SSR Trace Prev Slot 1 BG",
            scene_views[1],
            &targets.ssr_raw_view,
        );
        let ssr_resolve_bg =
            build_ssr_bg("SSR Resolve BG", &targets.ssr_raw_view, &targets.ssr_view);

        ScreenSpaceBindBundle {
            hiz_copy_bg,
            hiz_downsample_bgs,
            gtao_trace_bg,
            gtao_denoise_bg,
            ssr_trace_bg_slot0,
            ssr_trace_bg_slot1,
            ssr_resolve_bg,
        }
    }

    /// Executes Hi-Z `MIN`, GTAO, and Hi-Z SSR compute passes after Z-Prepass and before Forward Pass,
    /// returning the exact count of compute dispatches recorded onto `encoder`.
    ///
    /// `prev_scene_slot_idx` (`0` or `1`) identifies the read-only ping-pong HDR buffer rendered on
    /// the previous frame (`!active_scene_idx`), guaranteeing zero WebGPU barrier conflict.
    pub fn execute_compute_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        camera: &ScreenSpaceCameraData,
        config: ScreenSpaceConfig,
        prev_scene_slot_idx: usize,
        has_valid_prev_scene: bool,
    ) -> u32 {
        let Some(ref targets) = self.targets else {
            return 0;
        };
        let Some(ref binds) = self.binds else {
            return 0;
        };

        let clean = config.sanitized();
        if !clean.is_active() {
            return 0;
        }

        let prev_vp = if self.has_prev_camera {
            self.prev_view_proj
        } else {
            camera.view_proj
        };
        let can_sample_prev = has_valid_prev_scene && self.has_prev_camera;
        let uniform = ScreenSpaceUniform::build(
            camera,
            prev_vp,
            (targets.width, targets.height),
            targets.hiz_mip_count,
            clean,
            can_sample_prev,
        );
        if self.last_uploaded_uniform.as_ref() != Some(&uniform) {
            queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
            self.last_uploaded_uniform = Some(uniform);
        }

        let mut dispatches = 1_u32;

        // 1. Copy 1x Z-Prepass depth to Hi-Z Mip[0] and build conservative Forward-Z MIN pyramid.
        dispatch_compute_2d(
            encoder,
            "Hi-Z Mip 0 Copy",
            &self.hiz_copy_pipeline,
            &binds.hiz_copy_bg,
            targets.width,
            targets.height,
        );

        let downsample_mips = if clean.is_ssr_active() {
            binds.hiz_downsample_bgs.len()
        } else {
            0
        };
        for (idx, bg) in binds
            .hiz_downsample_bgs
            .iter()
            .take(downsample_mips)
            .enumerate()
        {
            let mip_level = (idx + 1) as u32;
            let [mw, mh] = compute_hiz_mip_size(targets.width, targets.height, mip_level);
            dispatch_compute_2d(
                encoder,
                "Hi-Z Mip MIN Downsample",
                &self.hiz_downsample_pipeline,
                bg,
                mw,
                mh,
            );
            dispatches += 1;
        }

        // 2. GTAO Horizon Integration + Bilateral Edge-Preserving Denoise -> gtao_view
        if clean.is_gtao_active() {
            dispatch_compute_2d(
                encoder,
                "GTAO Horizon Trace",
                &self.gtao_trace_pipeline,
                &binds.gtao_trace_bg,
                targets.width,
                targets.height,
            );
            dispatch_compute_2d(
                encoder,
                "GTAO Bilateral Denoise",
                &self.gtao_denoise_pipeline,
                &binds.gtao_denoise_bg,
                targets.width,
                targets.height,
            );
            dispatches += 2;
        }

        // 3. Hi-Z SSR Trace (sampling previous-frame HDR buffer via prev_view_proj) + Bilateral Resolve
        if clean.is_ssr_active() {
            let trace_bg = if prev_scene_slot_idx == 1 {
                &binds.ssr_trace_bg_slot1
            } else {
                &binds.ssr_trace_bg_slot0
            };
            dispatch_compute_2d(
                encoder,
                "Hi-Z SSR Raymarch",
                &self.ssr_trace_pipeline,
                trace_bg,
                targets.width,
                targets.height,
            );
            dispatch_compute_2d(
                encoder,
                "SSR Bilateral Resolve",
                &self.ssr_resolve_pipeline,
                &binds.ssr_resolve_bg,
                targets.width,
                targets.height,
            );
            dispatches += 2;
        }
        dispatches
    }

    /// Commits the current frame's `view_proj` as next frame's `prev_view_proj` for SSR reprojection.
    #[inline]
    pub fn record_completed_camera(&mut self, view_proj: [[f32; 4]; 4]) {
        self.prev_view_proj = view_proj;
        self.has_prev_camera = true;
    }
}
