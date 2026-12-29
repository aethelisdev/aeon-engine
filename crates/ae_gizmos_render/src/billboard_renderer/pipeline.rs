// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Viewport 3D Billboard WGPU Pipeline
//!
//! Pipeline layout, shader compilation, and texture array atlas loading
//! for 3D billboard icon badge rendering.

use ae_gizmos::BillboardVertex;

const BILLBOARD_ATTRIBS: [wgpu::VertexAttribute; 7] = wgpu::vertex_attr_array![
    0 => Float32x3, // world_pos
    1 => Float32x2, // quad_offset
    2 => Float32x2, // uv
    3 => Float32,   // layer
    4 => Float32x4, // bg_color
    5 => Float32x4, // border_color
    6 => Float32x4  // icon_tint
];

/// Returns the WGPU vertex buffer layout descriptor matching [`ae_gizmos::BillboardVertex`].
#[must_use]
pub fn billboard_vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: std::mem::size_of::<BillboardVertex>() as wgpu::BufferAddress,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &BILLBOARD_ATTRIBS,
    }
}

/// Manages WGPU pipeline and texture bindings for billboard badge rendering.
pub struct BillboardPipeline {
    /// Active render pipeline configured for alpha blending and MSAA.
    pub pipeline: wgpu::RenderPipeline,
    /// Bind group layout for camera uniform buffer.
    pub camera_bgl: wgpu::BindGroupLayout,
    /// Bind group layout for texture array atlas and sampler.
    pub texture_bgl: wgpu::BindGroupLayout,
    /// Bind group containing texture array atlas and sampler.
    pub texture_bind_group: wgpu::BindGroup,
    /// Texture array atlas view.
    pub texture_view: wgpu::TextureView,
}

impl BillboardPipeline {
    /// Creates a new `BillboardPipeline` configured for post-tonemap overlay rendering onto
    /// `surface_format` with hardware `msaa_samples`.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) -> Self {
        let camera_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Billboard Camera BGL"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let texture_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Billboard Texture BGL"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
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
        });

        let (texture_view, texture_bind_group) =
            Self::create_texture_atlas(device, queue, &texture_bgl);

        let pipeline = Self::build_pipeline(
            device,
            surface_format,
            msaa_samples,
            &camera_bgl,
            &texture_bgl,
        );

        Self {
            pipeline,
            camera_bgl,
            texture_bgl,
            texture_bind_group,
            texture_view,
        }
    }

    /// Rebuilds the render pipeline when Pass 3 overlay MSAA sample count or target format changes.
    pub fn rebuild_pipeline(
        &mut self,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
    ) {
        self.pipeline = Self::build_pipeline(
            device,
            surface_format,
            msaa_samples,
            &self.camera_bgl,
            &self.texture_bgl,
        );
    }

    /// Builds the internal WGPU render pipeline for post-tonemap surface targets.
    fn build_pipeline(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        msaa_samples: u32,
        camera_bgl: &wgpu::BindGroupLayout,
        texture_bgl: &wgpu::BindGroupLayout,
    ) -> wgpu::RenderPipeline {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Billboard WGSL Module"),
            source: wgpu::ShaderSource::Wgsl(include_str!("../shaders/billboard.wgsl").into()),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Billboard Pipeline Layout"),
            bind_group_layouts: &[Some(camera_bgl), Some(texture_bgl)],
            immediate_size: 0,
        });

        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Billboard Render Pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(billboard_vertex_layout())],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: msaa_samples.max(1),
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            multiview_mask: None,
            cache: None,
        })
    }

    /// Loads the embedded 64x64 icon atlas from [`ae_icons`] as an isolated 2D texture array into GPU memory.
    fn create_texture_atlas(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bgl: &wgpu::BindGroupLayout,
    ) -> (wgpu::TextureView, wgpu::BindGroup) {
        let img = image::load_from_memory(ae_icons::EDITOR_ATLAS_BYTES)
            .expect("Failed to decode embedded editor_atlas.png");
        let rgba = img.to_rgba8();
        let (width, height) = rgba.dimensions();
        let raw_rgba = rgba.as_raw();

        let tile_size = ae_icons::EDITOR_ATLAS_TILE_SIZE;
        let cols = width / tile_size;
        let rows = height / tile_size;
        let layer_count = (cols * rows).max(16);
        let mip_level_count = if tile_size == 0 {
            1
        } else {
            tile_size.ilog2() + 1
        };

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Billboard Atlas Texture Array"),
            size: wgpu::Extent3d {
                width: tile_size,
                height: tile_size,
                depth_or_array_layers: layer_count,
            },
            mip_level_count,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });

        let mut tile_pixels = Vec::with_capacity((tile_size * tile_size * 4) as usize);
        let mut mip_a = Vec::new();
        let mut mip_b = Vec::new();

        // Copy each 64x64 icon tile and its alpha-weighted mip chain into its array layer.
        for r in 0..rows {
            for c in 0..cols {
                let layer = r * cols + c;
                if layer >= layer_count {
                    break;
                }

                tile_pixels.clear();
                for y in 0..tile_size {
                    let src_y = r * tile_size + y;
                    let src_x_start = c * tile_size;
                    let start_idx = ((src_y * width + src_x_start) * 4) as usize;
                    let end_idx = start_idx + (tile_size * 4) as usize;
                    tile_pixels.extend_from_slice(&raw_rgba[start_idx..end_idx]);
                }

                write_atlas_mip(
                    queue,
                    &texture,
                    layer,
                    0,
                    tile_size,
                    tile_size,
                    &tile_pixels,
                );

                let mut cur_w = tile_size;
                let mut cur_h = tile_size;
                let mut using_a = false;
                for mip_level in 1..mip_level_count {
                    let (next_w, next_h) = if mip_level == 1 {
                        using_a = true;
                        downsample_rgba_2x2(&tile_pixels, cur_w, cur_h, &mut mip_a)
                    } else if using_a {
                        using_a = false;
                        downsample_rgba_2x2(&mip_a, cur_w, cur_h, &mut mip_b)
                    } else {
                        using_a = true;
                        downsample_rgba_2x2(&mip_b, cur_w, cur_h, &mut mip_a)
                    };
                    let bytes = if using_a { &mip_a } else { &mip_b };
                    write_atlas_mip(queue, &texture, layer, mip_level, next_w, next_h, bytes);
                    cur_w = next_w;
                    cur_h = next_h;
                }
            }
        }

        let texture_view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("Billboard Texture Array View"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Billboard Texture Sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Billboard Texture Bind Group"),
            layout: bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        (texture_view, bind_group)
    }
}

fn write_atlas_mip(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    layer: u32,
    mip_level: u32,
    width: u32,
    height: u32,
    bytes: &[u8],
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level,
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: layer,
            },
            aspect: wgpu::TextureAspect::All,
        },
        bytes,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

/// Downsamples an RGBA8 tile by 2x using alpha-weighted RGB averaging into `dst`.
///
/// Prevents fully transparent white/black padding texels from bleeding halo fringes into
/// semi-transparent billboard icon silhouettes during minification.
fn downsample_rgba_2x2(src: &[u8], src_w: u32, src_h: u32, dst: &mut Vec<u8>) -> (u32, u32) {
    dst.clear();
    if src_w == 0 || src_h == 0 || src.len() < (src_w as usize) * (src_h as usize) * 4 {
        return (0, 0);
    }
    let next_w = (src_w / 2).max(1);
    let next_h = (src_h / 2).max(1);
    dst.reserve((next_w as usize) * (next_h as usize) * 4);

    for ny in 0..next_h {
        let y0 = ny * 2;
        let y1 = (y0 + 1).min(src_h - 1);
        for nx in 0..next_w {
            let x0 = nx * 2;
            let x1 = (x0 + 1).min(src_w - 1);
            let offsets = [
                ((y0 * src_w + x0) * 4) as usize,
                ((y0 * src_w + x1) * 4) as usize,
                ((y1 * src_w + x0) * 4) as usize,
                ((y1 * src_w + x1) * 4) as usize,
            ];

            let mut rgb_sum = [0u32; 3];
            let mut alpha_sum = 0u32;
            for off in offsets {
                let a = u32::from(src[off + 3]);
                alpha_sum += a;
                rgb_sum[0] += u32::from(src[off]) * a;
                rgb_sum[1] += u32::from(src[off + 1]) * a;
                rgb_sum[2] += u32::from(src[off + 2]) * a;
            }
            if let Some(div) = std::num::NonZeroU32::new(alpha_sum) {
                let d = div.get();
                dst.push((rgb_sum[0] / d) as u8);
                dst.push((rgb_sum[1] / d) as u8);
                dst.push((rgb_sum[2] / d) as u8);
                dst.push((alpha_sum / 4) as u8);
            } else {
                dst.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }

    (next_w, next_h)
}

#[cfg(test)]
mod tests {
    use super::downsample_rgba_2x2;

    #[test]
    fn test_downsample_rgba_2x2_weights_rgb_by_alpha_and_handles_edge_sizes() {
        let src = [
            // One opaque red pixel + three transparent white pixels.
            255, 0, 0, 255, 255, 255, 255, 0, 255, 255, 255, 0, 255, 255, 255, 0,
        ];
        let mut dst = Vec::new();
        assert_eq!(downsample_rgba_2x2(&src, 2, 2, &mut dst), (1, 1));
        assert_eq!(dst, vec![255, 0, 0, 63]);

        assert_eq!(downsample_rgba_2x2(&[], 0, 0, &mut dst), (0, 0));
        assert!(dst.is_empty());

        let short = [0u8; 4];
        assert_eq!(downsample_rgba_2x2(&short, 2, 2, &mut dst), (0, 0));
    }
}
