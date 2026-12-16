// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Analytical screen-space anti-aliased 2D XY viewport grid pipeline (`shaders/grid2d.wgsl`).
//!
//! Renders a single vertex-bufferless full-screen triangle mapped to world XY via the inverse
//! orthographic view-projection matrix, keeping per-frame updates allocation-free.

/// GPU uniform packet backing the 2D analytical grid shader (80 bytes, 16-byte aligned).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Grid2DUniform {
    /// Column-major inverse view-projection matrix mapping clip NDC `(x, y, 0, 1)` to world XY.
    pub inv_view_proj: [[f32; 4]; 4],
    /// Minor grid cell spacing in world units (clamped to `[0.05, 1000.0]`).
    pub grid_scale: f32,
    /// Padding preserving 16-byte WGSL uniform alignment.
    pub _pad: [f32; 3],
}

impl Grid2DUniform {
    /// Computes a [`Grid2DUniform`] from a column-major camera `view_proj` matrix and snap `grid_scale`.
    ///
    /// Safely falls back to identity transform if `view_proj` is singular or non-finite, and clamps
    /// invalid `grid_scale` values to `[0.05, 1000.0]`.
    #[must_use]
    pub fn from_view_proj(view_proj: &[[f32; 4]; 4], grid_scale: f32) -> Self {
        let mat = glam::Mat4::from_cols_array_2d(view_proj);
        let det = mat.determinant();
        let inv = if mat.is_finite() && det.is_finite() && det.abs() > 1e-12 {
            let candidate = mat.inverse();
            if candidate.is_finite() {
                candidate
            } else {
                glam::Mat4::IDENTITY
            }
        } else {
            glam::Mat4::IDENTITY
        };
        let sanitized_scale = if grid_scale.is_finite() {
            grid_scale.clamp(0.05, 1000.0)
        } else {
            1.0
        };
        Self {
            inv_view_proj: inv.to_cols_array_2d(),
            grid_scale: sanitized_scale,
            _pad: [0.0; 3],
        }
    }
}

/// Compiled WGPU pipeline, uniform buffer, and bind group for drawing the 2D XY editor grid.
pub struct Grid2DPipeline {
    /// Alpha-blended render pipeline executing `shaders/grid2d.wgsl`.
    pub pipeline: wgpu::RenderPipeline,
    /// Bind group referencing `uniform_buffer` at `@group(0) @binding(0)`.
    pub bind_group: wgpu::BindGroup,
    /// Persistent 80-byte GPU uniform buffer updated in-place via `queue.write_buffer`.
    pub uniform_buffer: wgpu::Buffer,
}

impl Grid2DPipeline {
    /// Creates a compiled 2D analytical grid pipeline targeting `target_format`, optional `depth_format`,
    /// and `msaa_samples`.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        msaa_samples: u32,
    ) -> Self {
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Grid2D Uniform BindGroupLayout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: Some(
                        std::num::NonZeroU64::new(size_of::<Grid2DUniform>() as u64)
                            .expect("Grid2DUniform is non-zero sized"),
                    ),
                },
                count: None,
            }],
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Grid2D Uniform Buffer"),
            size: size_of::<Grid2DUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Grid2D BindGroup"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });

        let shader = device.create_shader_module(wgpu::include_wgsl!("shaders/grid2d.wgsl"));
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Grid2D Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let depth_stencil = depth_format.map(|format| wgpu::DepthStencilState {
            format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Grid2D Render Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count: msaa_samples.max(1),
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            bind_group,
            uniform_buffer,
        }
    }

    /// Uploads updated inverse camera projection and grid scale into the persistent uniform buffer.
    pub fn update_uniform(&self, queue: &wgpu::Queue, view_proj: &[[f32; 4]; 4], grid_scale: f32) {
        let uniform = Grid2DUniform::from_view_proj(view_proj, grid_scale);
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniform));
    }

    /// Records the full-screen 2D analytical grid draw call onto `pass`.
    pub fn render<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid2d_uniform_layout_and_orthographic_inversion() {
        assert_eq!(size_of::<Grid2DUniform>(), 80);

        let ortho =
            glam::camera::rh::proj::directx::orthographic(-8.0, 8.0, -4.5, 4.5, -10.0, 10.0);
        let u = Grid2DUniform::from_view_proj(&ortho.to_cols_array_2d(), 0.25);
        assert!((u.grid_scale - 0.25).abs() < 1e-6);

        let inv = glam::Mat4::from_cols_array_2d(&u.inv_view_proj);
        // NDC (+1, +1, 0, 1) must invert back to world top-right (+8.0, +4.5).
        let world_tr = inv * glam::Vec4::new(1.0, 1.0, 0.0, 1.0);
        assert!((world_tr.x - 8.0).abs() < 1e-4);
        assert!((world_tr.y - 4.5).abs() < 1e-4);
    }

    #[test]
    fn grid2d_uniform_rejects_singular_matrix_and_bad_scale() {
        let zero = [[0.0; 4]; 4];
        let u_zero = Grid2DUniform::from_view_proj(&zero, f32::NAN);
        assert_eq!(u_zero.grid_scale, 1.0);
        assert_eq!(
            u_zero.inv_view_proj,
            glam::Mat4::IDENTITY.to_cols_array_2d()
        );

        let nan_mat = [[f32::INFINITY; 4]; 4];
        let u_nan = Grid2DUniform::from_view_proj(&nan_mat, -5.0);
        assert_eq!(u_nan.grid_scale, 0.05);
        assert_eq!(u_nan.inv_view_proj, glam::Mat4::IDENTITY.to_cols_array_2d());
    }
}
