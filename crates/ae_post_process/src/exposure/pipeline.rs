// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! WGPU compute passes executing Stage 7 64-bin log2-luminance histogram collection and
//! temporal eye-adaptation into a GPU-resident uniform/storage buffer.

use super::config::{
    AutoExposureConfig, AutoExposureUniform, GpuExposureState, HISTOGRAM_BIN_COUNT,
};
use wgpu::util::DeviceExt;

/// Computes `(groups_x, groups_y)` compute dispatch dimensions for 2×2 decimated `16x16` histogram tiles.
///
/// Guards collapsed zero dimensions safely so dispatches are always at least `(1, 1)`.
#[must_use]
pub const fn compute_histogram_dispatch(width: u32, height: u32) -> (u32, u32) {
    let safe_w = if width > 0 { width } else { 1 };
    let safe_h = if height > 0 { height } else { 1 };
    let sample_w = safe_w.div_ceil(2);
    let sample_h = safe_h.div_ceil(2);
    (sample_w.div_ceil(16), sample_h.div_ceil(16))
}

fn create_histogram_tex_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("AutoExposure Scene Texture BGL"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                multisampled: false,
                view_dimension: wgpu::TextureViewDimension::D2,
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
            },
            count: None,
        }],
    })
}

fn create_histogram_buf_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("AutoExposure Histogram Buffers BGL"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

fn create_adapt_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("AutoExposure Adapt BGL"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Persistent GPU compute subsystem maintaining frame luminance histograms and eye adaptation.
pub struct AutoExposurePass {
    histogram_tex_bgl: wgpu::BindGroupLayout,
    histogram_pipeline: wgpu::ComputePipeline,
    adapt_pipeline: wgpu::ComputePipeline,
    uniform_buffer: wgpu::Buffer,
    exposure_buffer: wgpu::Buffer,
    histogram_buf_bg: wgpu::BindGroup,
    adapt_bg: wgpu::BindGroup,
    scene_tex_bgs: [Option<wgpu::BindGroup>; 2],
    last_uniform: AutoExposureUniform,
    is_unity_state: bool,
}

impl AutoExposurePass {
    /// Initializes histogram and eye-adaptation compute pipelines and persistent GPU buffers.
    #[must_use]
    pub fn new(device: &wgpu::Device) -> Self {
        let histogram_tex_bgl = create_histogram_tex_bgl(device);
        let histogram_buf_bgl = create_histogram_buf_bgl(device);
        let adapt_bgl = create_adapt_bgl(device);

        let histogram_shader =
            device.create_shader_module(wgpu::include_wgsl!("../shaders/exposure_histogram.wgsl"));
        let adapt_shader =
            device.create_shader_module(wgpu::include_wgsl!("../shaders/exposure_adapt.wgsl"));

        let histogram_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("AutoExposure Histogram Pipeline Layout"),
            bind_group_layouts: &[Some(&histogram_tex_bgl), Some(&histogram_buf_bgl)],
            immediate_size: 0,
        });
        let histogram_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("AutoExposure Histogram Compute Pipeline"),
            layout: Some(&histogram_layout),
            module: &histogram_shader,
            entry_point: Some("cs_histogram"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        let adapt_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("AutoExposure Adapt Pipeline Layout"),
            bind_group_layouts: &[Some(&adapt_bgl)],
            immediate_size: 0,
        });
        let adapt_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("AutoExposure Adapt Compute Pipeline"),
            layout: Some(&adapt_layout),
            module: &adapt_shader,
            entry_point: Some("cs_adapt"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });

        let zero_bins = [0u32; HISTOGRAM_BIN_COUNT];
        let histogram_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AutoExposure Histogram Buffer"),
            contents: bytemuck::cast_slice(&zero_bins),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        let initial_uniform = AutoExposureConfig::disabled().to_uniform(0.0);
        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AutoExposure Uniform Buffer"),
            contents: bytemuck::bytes_of(&initial_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let initial_state = GpuExposureState::unity();
        let exposure_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("AutoExposure GPU State Buffer"),
            contents: bytemuck::bytes_of(&initial_state),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::UNIFORM
                | wgpu::BufferUsages::COPY_DST,
        });

        let histogram_buf_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AutoExposure Histogram Buffers BG"),
            layout: &histogram_buf_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: histogram_buffer.as_entire_binding(),
                },
            ],
        });

        let adapt_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AutoExposure Adapt BG"),
            layout: &adapt_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: histogram_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: exposure_buffer.as_entire_binding(),
                },
            ],
        });

        Self {
            histogram_tex_bgl,
            histogram_pipeline,
            adapt_pipeline,
            uniform_buffer,
            exposure_buffer,
            histogram_buf_bg,
            adapt_bg,
            scene_tex_bgs: [None, None],
            last_uniform: initial_uniform,
            is_unity_state: true,
        }
    }

    /// Returns the GPU-resident [`GpuExposureState`] buffer bound as `@uniform` in `bloom.wgsl`.
    #[inline]
    #[must_use]
    pub fn exposure_buffer(&self) -> &wgpu::Buffer {
        &self.exposure_buffer
    }

    /// Binds one of the two HDR scene ping-pong texture views (`slot_idx` in `0..=1`) for histogram sampling.
    pub fn bind_scene_slot(
        &mut self,
        device: &wgpu::Device,
        slot_idx: usize,
        scene_view: &wgpu::TextureView,
    ) {
        let Some(target) = self.scene_tex_bgs.get_mut(slot_idx) else {
            return;
        };
        *target = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("AutoExposure Scene Texture BG"),
            layout: &self.histogram_tex_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(scene_view),
            }],
        }));
    }

    /// Clears a cached scene slot bind group (for example when freeing ping-pong slot `1`).
    pub fn clear_scene_slot(&mut self, slot_idx: usize) {
        if let Some(target) = self.scene_tex_bgs.get_mut(slot_idx) {
            *target = None;
        }
    }

    /// Resets the GPU exposure multiplier to exact `1.0` immediately without stalling the CPU.
    pub fn reset_to_unity(&mut self, queue: &wgpu::Queue) {
        if !self.is_unity_state {
            queue.write_buffer(
                &self.exposure_buffer,
                0,
                bytemuck::bytes_of(&GpuExposureState::unity()),
            );
            self.is_unity_state = true;
        }
    }

    /// Dispatches the histogram and eye-adaptation compute passes when enabled, returning the number
    /// of compute dispatches recorded (`2` when active, `0` when disabled or unbound).
    pub fn execute(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        queue: &wgpu::Queue,
        slot_idx: usize,
        extent: (u32, u32),
        delta_time: f32,
        config: AutoExposureConfig,
    ) -> u32 {
        if !config.enabled {
            self.reset_to_unity(queue);
            return 0;
        }

        let Some(scene_bg) = self.scene_tex_bgs.get(slot_idx).and_then(Option::as_ref) else {
            self.reset_to_unity(queue);
            return 0;
        };

        let uniform = config.to_uniform(delta_time);
        if uniform != self.last_uniform {
            queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
            self.last_uniform = uniform;
        }
        self.is_unity_state = false;

        let (gx, gy) = compute_histogram_dispatch(extent.0, extent.1);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("AutoExposure Histogram Pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.histogram_pipeline);
            pass.set_bind_group(0, scene_bg, &[]);
            pass.set_bind_group(1, &self.histogram_buf_bg, &[]);
            pass.dispatch_workgroups(gx, gy, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("AutoExposure Adapt Pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.adapt_pipeline);
            pass.set_bind_group(0, &self.adapt_bg, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        2
    }
}

#[cfg(test)]
mod tests {
    use super::compute_histogram_dispatch;

    #[test]
    fn test_compute_histogram_dispatch_bounds_and_odd_sizes() {
        // Collapsed 0x0 or 1x1 viewport safely dispatches a single (1, 1) tile
        assert_eq!(compute_histogram_dispatch(0, 0), (1, 1));
        assert_eq!(compute_histogram_dispatch(1, 1), (1, 1));
        // 32x32 decimated by 2 -> 16x16 samples -> exact (1, 1) workgroup
        assert_eq!(compute_histogram_dispatch(32, 32), (1, 1));
        // 33x33 decimated by 2 -> 17x17 samples -> rounds up to (2, 2) workgroups
        assert_eq!(compute_histogram_dispatch(33, 33), (2, 2));
        // 1920x1080 decimated by 2 -> 960x540 -> ceil(960/16)=60, ceil(540/16)=34
        assert_eq!(compute_histogram_dispatch(1920, 1080), (60, 34));
    }
}
