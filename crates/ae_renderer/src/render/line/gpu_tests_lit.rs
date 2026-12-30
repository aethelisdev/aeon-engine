// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless WGPU integration tests covering Lit ribbon shading, `ShadowDepth` opaque/cutout
//! pipelines, and `MSAA=4` multisampled read-only depth fade execution.
//!
//! Extracted from `gpu_tests.rs` to keep every source module strictly under 800 lines (Rule 4.3).

use super::gpu_tests::{
    begin_test_pass, block_immediate, make_target_2d, read_center_pixel_f16, try_create_test_device,
};
use super::*;
use crate::asset::AssetStorage;
use crate::render::resources::PbrMaterialCache;
use ae_camera::{Camera, ProjectionMode};
use ae_line::{LineLightingVertex, LineVertex, f32_to_f16, half::pack_hdr_rgba_f16};
use ae_pbr::{PBR_DEPTH_FORMAT, PbrMaterialUniform};
use ae_plugin_api::{LineLightingMode, LineRenderMode, LineRenderer, LineShadowMode};
use wgpu::util::DeviceExt;

#[test]
fn test_gpu_lit_shadow_depth_and_msaa4_depth_fade_execute_cleanly() {
    let Some((device, queue)) = try_create_test_device() else {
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
    uniforms.update_environment(
        &queue,
        &crate::graphics_settings::GraphicsSettings::default().to_environment_light_config(),
        &ae_light::LightUniform {
            direction: [0.0, 0.0, 1.0],
            color: [2.0, 2.0, 2.0],
            ambient_color: [0.2, 0.2, 0.2],
            ..ae_light::LightUniform::default()
        },
    );
    let shadow_cfg = crate::graphics_settings::GraphicsSettings::default().to_cascade_config();
    let shadow =
        ae_pbr::ShadowSystem::new(&device, &shadow_cfg, &uniforms.material_bind_group_layout);
    let mat_cache = PbrMaterialCache::new(&device, &queue, &uniforms.material_bind_group_layout);
    let mut cache = LinePipelineCache::new(
        &device,
        LinePipelineLayouts {
            camera_bgl: &uniforms.camera_bind_group_layout,
            light_bgl: &uniforms.light_bind_group_layout,
            shadow_bgl: &shadow.shadow_bind_group_layout,
            light_space_vs_bgl: &shadow.light_space_bgl_vs,
        },
    );
    let shaders = AssetStorage::new();
    let format = wgpu::TextureFormat::Rgba16Float;

    let (lit_color, lit_view) = make_target_2d(
        &device,
        "lit_color",
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        1,
    );
    let (_lit_depth, lit_depth_view) = make_target_2d(
        &device,
        "lit_depth",
        PBR_DEPTH_FORMAT,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
        1,
    );
    let lit_line = LineRenderer {
        render_mode: LineRenderMode::Opaque,
        lighting_mode: LineLightingMode::Lit,
        emissive_intensity: 0.0,
        shadow_mode: LineShadowMode::TwoSided,
        ..LineRenderer::default()
    };
    let line_u_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_line_u"),
        contents: bytemuck::bytes_of(&LineDrawUniform::from_component(&lit_line, 0.0, false)),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let mat_u_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_mat_u"),
        contents: bytemuck::bytes_of(&PbrMaterialUniform::default()),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let lit_bg = create_line_draw_bind_group(
        &device,
        LineDrawBindGroupDesc {
            layout: cache.layouts.draw_layout(LineDepthMode::Disabled),
            line_uniform_buffer: &line_u_buf,
            textures: LineMaterialTextures {
                albedo: &mat_cache.fallbacks().white_albedo,
                normal: &mat_cache.fallbacks().flat_normal,
                metallic_roughness: &mat_cache.fallbacks().metallic_roughness,
                emissive: &mat_cache.fallbacks().emissive,
                ao: &mat_cache.fallbacks().ao,
                uv1: &mat_cache.fallbacks().white_albedo,
            },
            sampler: cache.samplers.get(LineSamplerMode::ClampUV),
            uv1_sampler: cache.samplers.get(LineSamplerMode::ClampUV),
            material_sampler: &cache.samplers.repeat_uv,
            scene_depth_view: None,
            material_uniform_buffer: &mat_u_buf,
        },
    );
    let white = pack_hdr_rgba_f16([1.0, 1.0, 1.0, 1.0]);
    let verts = [
        [-2.0, -2.0, -2.0],
        [2.0, -2.0, -2.0],
        [2.0, 2.0, -2.0],
        [-2.0, 2.0, -2.0],
    ]
    .map(|position| LineVertex {
        position,
        color_hdr_f16: white,
        uv: [0.5, 0.5],
        sdf_edge: [0, 0],
    });
    let lv = LineLightingVertex {
        normal_f16: [0, 0, f32_to_f16(1.0), 0],
        tangent_f16: [f32_to_f16(1.0), 0, 0, f32_to_f16(1.0)],
    };
    let lverts = [lv; 4];
    let indices: [u32; 6] = [0, 1, 2, 0, 2, 3];
    let vbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_vb"),
        contents: bytemuck::cast_slice(&verts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let lbuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_lb"),
        contents: bytemuck::cast_slice(&lverts),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let ibuf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("lit_ib"),
        contents: bytemuck::cast_slice(&indices),
        usage: wgpu::BufferUsages::INDEX,
    });

    let lit_key = LinePipelineKey::for_color(&lit_line, format, 1, false);
    let shadow_key = LinePipelineKey::for_shadow(&lit_line).expect("casts shadow");
    let lit_cutout_shadow_key = LinePipelineKey::for_shadow(&LineRenderer {
        render_mode: LineRenderMode::Cutout { alpha_cutoff: 0.5 },
        shadow_mode: LineShadowMode::TwoSided,
        ..LineRenderer::default()
    })
    .expect("cutout casts shadow");
    let msaa_line = LineRenderer {
        render_mode: LineRenderMode::Alpha,
        depth_fade_distance: 1.0,
        ..LineRenderer::default()
    };
    let msaa_key = LinePipelineKey::for_color(&msaa_line, format, 4, false);

    let _ = cache.get_or_create(&device, lit_key, None, &shaders);
    let _ = cache.get_or_create(&device, shadow_key, None, &shaders);
    let _ = cache.get_or_create(&device, lit_cutout_shadow_key, None, &shaders);
    let _ = cache.get_or_create(&device, msaa_key, None, &shaders);

    let (_msaa_c_tex, msaa_color_view) = make_target_2d(
        &device,
        "msaa_c",
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT,
        4,
    );
    let (_msaa_d_tex, msaa_depth_view) = make_target_2d(
        &device,
        "msaa_d",
        PBR_DEPTH_FORMAT,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        4,
    );
    let msaa_bg = create_line_draw_bind_group(
        &device,
        LineDrawBindGroupDesc {
            layout: cache.layouts.draw_layout(LineDepthMode::Multisampled),
            line_uniform_buffer: &line_u_buf,
            textures: LineMaterialTextures {
                albedo: &mat_cache.fallbacks().white_albedo,
                normal: &mat_cache.fallbacks().flat_normal,
                metallic_roughness: &mat_cache.fallbacks().metallic_roughness,
                emissive: &mat_cache.fallbacks().emissive,
                ao: &mat_cache.fallbacks().ao,
                uv1: &mat_cache.fallbacks().white_albedo,
            },
            sampler: cache.samplers.get(LineSamplerMode::ClampUV),
            uv1_sampler: cache.samplers.get(LineSamplerMode::ClampUV),
            material_sampler: &cache.samplers.repeat_uv,
            scene_depth_view: Some(&msaa_depth_view),
            material_uniform_buffer: &mat_u_buf,
        },
    );
    let opaque_shadow_bg = create_line_shadow_uniform_bind_group(
        &device,
        &cache.layouts.shadow_uniform_bgl,
        &line_u_buf,
    );
    let cutout_shadow_bg = create_line_shadow_cutout_bind_group(
        &device,
        LineShadowCutoutBindGroupDesc {
            layout: &cache.layouts.shadow_cutout_bgl,
            line_uniform_buffer: &line_u_buf,
            albedo_view: &mat_cache.fallbacks().white_albedo,
            sampler: cache.samplers.get(LineSamplerMode::ClampUV),
            uv1_view: &mat_cache.fallbacks().white_albedo,
            uv1_sampler: cache.samplers.get(LineSamplerMode::ClampUV),
        },
    );

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = begin_test_pass(
            &mut encoder,
            &lit_view,
            &lit_depth_view,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(1.0),
                store: wgpu::StoreOp::Store,
            }),
        );
        pass.set_pipeline(cache.get_builtin(lit_key).expect("lit cached"));
        pass.set_bind_group(0, &uniforms.camera_bind_group, &[]);
        pass.set_bind_group(1, &uniforms.light_bind_group, &[]);
        pass.set_bind_group(2, &shadow.shadow_bind_group, &[]);
        pass.set_bind_group(3, &lit_bg, &[]);
        let uv1_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Line Test Lit UV1"),
            contents: bytemuck::cast_slice(&[[0.0_f32, 0.0_f32]; 4]),
            usage: wgpu::BufferUsages::VERTEX,
        });
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_vertex_buffer(1, lbuf.slice(..));
        pass.set_vertex_buffer(2, uv1_buf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..6, 0, 0..1);
    }
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("line_shadow_test"),
            color_attachments: &[],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &shadow.shadow_cascade_views[0],
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &shadow.shadow_pass_bind_groups[0], &[]);
        pass.set_pipeline(cache.get_builtin(shadow_key).expect("shadow cached"));
        pass.set_bind_group(1, &opaque_shadow_bg, &[]);
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..6, 0, 0..1);

        let uv1_shadow_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Line Test Shadow UV1"),
            contents: bytemuck::cast_slice(&[[0.0_f32, 0.0_f32]; 4]),
            usage: wgpu::BufferUsages::VERTEX,
        });
        pass.set_pipeline(
            cache
                .get_builtin(lit_cutout_shadow_key)
                .expect("cutout shadow cached"),
        );
        pass.set_bind_group(1, &cutout_shadow_bg, &[]);
        pass.set_vertex_buffer(1, uv1_shadow_buf.slice(..));
        pass.draw_indexed(0..6, 0, 0..1);
    }
    begin_test_pass(
        &mut encoder,
        &msaa_color_view,
        &msaa_depth_view,
        wgpu::LoadOp::Clear(wgpu::Color::BLACK),
        Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(1.0),
            store: wgpu::StoreOp::Store,
        }),
    )
    .set_viewport(0.0, 0.0, 4.0, 4.0, 0.0, 1.0);
    {
        let mut pass = begin_test_pass(
            &mut encoder,
            &msaa_color_view,
            &msaa_depth_view,
            wgpu::LoadOp::Load,
            None,
        );
        pass.set_pipeline(cache.get_builtin(msaa_key).expect("msaa cached"));
        pass.set_bind_group(0, &uniforms.camera_bind_group, &[]);
        pass.set_bind_group(1, &uniforms.light_bind_group, &[]);
        pass.set_bind_group(2, &shadow.shadow_bind_group, &[]);
        pass.set_bind_group(3, &msaa_bg, &[]);
        let uv1_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Line Test MSAA UV1"),
            contents: bytemuck::cast_slice(&[[0.0_f32, 0.0_f32]; 4]),
            usage: wgpu::BufferUsages::VERTEX,
        });
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_vertex_buffer(1, uv1_buf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..6, 0, 0..1);
    }
    let lit_px = read_center_pixel_f16(&device, &queue, encoder, &lit_color);

    assert!(
        lit_px[0] > 0.05 && lit_px[1] > 0.05 && lit_px[2] > 0.05,
        "lit ribbon must not be blacked out when emissive_intensity == 0: {lit_px:?}"
    );
    assert!(
        block_immediate(guard.pop()).is_none(),
        "unexpected WGPU validation error in Lit / ShadowDepth / MSAA=4 test"
    );
}
