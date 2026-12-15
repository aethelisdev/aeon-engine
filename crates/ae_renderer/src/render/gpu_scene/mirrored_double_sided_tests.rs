// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU pixel-readback regression tests for negative-scale (`mirrored`) meshes paired with
//! `double_sided: true` across Forward PBR and Z-Prepass normal encoding pipelines.

use crate::asset::AssetManager;
use crate::render::resources::PBR_MATERIAL_TEXTURE_SLOTS;
use ae_camera::{Camera, ProjectionMode};
use ae_pbr::{
    Instance, InstanceMaterialIndex, PbrDebugView, PbrGlobalConfigUniform, PbrMaterialUniform,
};
use wgpu::util::DeviceExt;

fn f16_to_f32(bits: u16) -> f32 {
    let sign = ((bits & 0x8000) as u32) << 16;
    let exp = ((bits >> 10) & 0x1F) as i32;
    let frac = (bits & 0x03FF) as u32;
    let f32_bits = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            let mut f = frac << 13;
            let mut e = 127 - 14;
            while (f & 0x0080_0000) == 0 {
                f <<= 1;
                e -= 1;
            }
            sign | ((e as u32) << 23) | (f & 0x007F_FFFF)
        }
    } else if exp == 31 {
        sign | 0x7F80_0000 | (frac << 13)
    } else {
        sign | (((exp + 112) as u32) << 23) | (frac << 13)
    };
    f32::from_bits(f32_bits)
}

fn oct_decode(ox: f32, oy: f32) -> [f32; 3] {
    let z = 1.0 - ox.abs() - oy.abs();
    let (x, y) = if z < 0.0 {
        (
            (1.0 - oy.abs()) * ox.signum(),
            (1.0 - ox.abs()) * oy.signum(),
        )
    } else {
        (ox, oy)
    };
    let len = (x * x + y * y + z * z).sqrt().max(1e-6);
    [x / len, y / len, z / len]
}

fn block_immediate<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    match fut.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(out) => out,
        std::task::Poll::Pending => panic!("wgpu synchronous future stayed pending"),
    }
}

#[test]
fn test_mirrored_double_sided_forward_and_prepass_preserve_outward_normals() {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let Ok(adapter) = block_immediate(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    })) else {
        return;
    };
    let Ok((device, queue)) = block_immediate(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("Mirrored Double-Sided Regression Device"),
        required_features: adapter.features() & wgpu::Features::INDIRECT_FIRST_INSTANCE,
        required_limits: adapter.limits(),
        ..Default::default()
    })) else {
        return;
    };

    let guard = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let cam = Camera {
        position: cgmath::Point3::new(0.0, 0.0, 0.0),
        yaw: cgmath::Rad(-std::f32::consts::FRAC_PI_2),
        pitch: cgmath::Rad(0.0),
        aspect: 1.0,
        fovy: 60.0,
        znear: 0.2,
        zfar: 100.0,
        mode: ProjectionMode::Perspective,
        ortho_scale: 10.0,
        target: cgmath::Point3::new(0.0, 0.0, -10.0),
    };
    let mut uniforms = ae_pbr::SceneUniforms::new(&device, &queue, &cam);
    let shadow_cfg = crate::graphics_settings::GraphicsSettings::default().to_cascade_config();
    let shadow =
        ae_pbr::ShadowSystem::new(&device, &shadow_cfg, &uniforms.material_bind_group_layout);
    let pipelines = ae_pbr::PipelineManager::new(
        &device,
        &ae_pbr::PipelineConfigParams {
            camera_bgl: &uniforms.camera_bind_group_layout,
            light_bgl: &uniforms.light_bind_group_layout,
            shadow_bgl: &shadow.shadow_bind_group_layout,
            material_bgl: &uniforms.material_bind_group_layout,
            texture_bgl: &uniforms.texture_bind_group_layout,
            sky_bgl: &uniforms.sky_bind_group_layout,
            scene_format: wgpu::TextureFormat::Rgba16Float,
            msaa_samples: 1,
        },
    );
    let mut mat_cache = crate::render::resources::PbrMaterialCache::new(
        &device,
        &queue,
        &uniforms.material_bind_group_layout,
    );
    let assets = AssetManager::new();
    let geom = crate::render::primitives::GeometrySystem::new(&device);
    let mat_id = mat_cache.resolve_or_insert(
        &device,
        &uniforms.material_bind_group_layout,
        &assets.textures,
        &PbrMaterialUniform::from_component(
            &ae_plugin_api::PbrMaterial {
                double_sided: true,
                ..Default::default()
            },
            0,
        ),
        &[None; PBR_MATERIAL_TEXTURE_SLOTS],
    );

    let cfg = PbrGlobalConfigUniform {
        debug_view: PbrDebugView::Normals as u32,
        ..PbrGlobalConfigUniform::default()
    };
    uniforms.update_pbr_config(&queue, cfg);

    let tex_desc = |label, format| wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    };
    let forward_tex = device.create_texture(&tex_desc("FwdOut", wgpu::TextureFormat::Rgba16Float));
    let prepass_tex = device.create_texture(&tex_desc("PrepOut", ae_pbr::PREPASS_NORMAL_FORMAT));
    let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("DepthTex"),
        size: wgpu::Extent3d {
            width: 64,
            height: 64,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: ae_pbr::PBR_DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let fwd_view = forward_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let prep_view = prepass_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Readback"),
        size: 64 * 512,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let render_case = |scale: [f32; 3], z_pos: f32| -> ([f32; 3], [f32; 3]) {
        let model_matrix = [
            [scale[0], 0.0, 0.0, 0.0],
            [0.0, scale[1], 0.0, 0.0],
            [0.0, 0.0, scale[2], 0.0],
            [0.0, 0.0, z_pos, 1.0],
        ];
        let inst_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("InstBuf"),
            contents: bytemuck::bytes_of(&Instance {
                model_matrix,
                color: [1.0; 4],
                emissive: [0.0; 4],
            }),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let idx_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("MatIdxBuf"),
            contents: bytemuck::bytes_of(&InstanceMaterialIndex::FALLBACK),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        for is_prepass in [true, false] {
            let view = if is_prepass { &prep_view } else { &fwd_view };
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("RegressionPass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if is_prepass {
                pass.set_pipeline(&pipelines.prepass.opaque_double_sided);
                pass.set_bind_group(0, &uniforms.camera_bind_group, &[]);
                pass.set_bind_group(1, mat_cache.bind_group(mat_id), &[]);
            } else {
                pass.set_pipeline(&pipelines.render_pipeline_double_sided);
                pass.set_bind_group(0, &uniforms.camera_bind_group, &[]);
                pass.set_bind_group(1, &uniforms.light_bind_group, &[]);
                pass.set_bind_group(2, &shadow.shadow_bind_group, &[]);
                pass.set_bind_group(3, mat_cache.bind_group(mat_id), &[]);
            }
            pass.set_vertex_buffer(0, geom.cube_vertex_buffer.slice(..));
            pass.set_vertex_buffer(1, inst_buf.slice(..));
            pass.set_vertex_buffer(2, idx_buf.slice(..));
            pass.draw(0..36, 0..1);
        }
        queue.submit(std::iter::once(enc.finish()));

        let read_px = |tex: &wgpu::Texture| -> [f32; 3] {
            let mut e = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            e.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(512),
                        rows_per_image: Some(64),
                    },
                },
                wgpu::Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(std::iter::once(e.finish()));
            let slice = readback.slice(..);
            slice.map_async(wgpu::MapMode::Read, |_| {});
            let _ = device.poll(wgpu::PollType::wait_indefinitely());
            let data = slice.get_mapped_range().expect("mapped view");
            let off = 32 * 512 + 32 * 8;
            let px = [
                f16_to_f32(u16::from_le_bytes([data[off], data[off + 1]])),
                f16_to_f32(u16::from_le_bytes([data[off + 2], data[off + 3]])),
                f16_to_f32(u16::from_le_bytes([data[off + 4], data[off + 5]])),
            ];
            drop(data);
            readback.unmap();
            px
        };

        (read_px(&forward_tex), read_px(&prepass_tex))
    };

    // 1. Exterior of mirrored Scale(-1.5, 1.5, 1.5) cube at z=-5: front face normal MUST point +Z (blue ~ 1.0).
    let (fwd_ext, prep_ext) = render_case([-1.5, 1.5, 1.5], -5.0);
    assert!(
        fwd_ext[2] > 0.9,
        "Mirrored double_sided exterior Forward normal must point +Z (blue > 0.9), got {fwd_ext:?}"
    );
    let prep_n_ext = oct_decode(prep_ext[0], prep_ext[1]);
    assert!(
        prep_n_ext[2] > 0.9,
        "Mirrored double_sided exterior Prepass normal must point +Z, got {prep_n_ext:?}"
    );

    // 2. Interior of mirrored Scale(-1.5, 1.5, 1.5) cube (camera inside at origin, cube centered at -0.2):
    // inner back wall at z = -0.95 faces camera (+Z) with front_facing==true -> MUST also flip to +Z!
    let (fwd_int, prep_int) = render_case([-1.5, 1.5, 1.5], -0.2);
    assert!(
        fwd_int[2] > 0.9,
        "Mirrored double_sided interior Forward normal must point +Z toward viewer, got {fwd_int:?}"
    );
    let prep_n_int = oct_decode(prep_int[0], prep_int[1]);
    assert!(
        prep_n_int[2] > 0.9,
        "Mirrored double_sided interior Prepass normal must point +Z toward viewer, got {prep_n_int:?}"
    );

    // 3. Negative/boundary coverage: degenerate zero-scale determinant must execute without WGPU errors or NaNs.
    let (fwd_zero, _) = render_case([0.0, 1.5, 1.5], -5.0);
    assert!(fwd_zero.iter().all(|c| c.is_finite()));

    if let Some(err) = block_immediate(guard.pop()) {
        panic!("WGPU validation failed in mirrored double_sided regression test: {err}");
    }
}
