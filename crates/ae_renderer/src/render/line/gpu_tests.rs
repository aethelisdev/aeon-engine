// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless WGPU integration and pixel-readback tests for [`super::LinePipelineCache`].
//!
//! Validates pipeline compilation across all depth modes (`Disabled`, `SingleSample`,
//! `Multisampled`), lighting modes, blend modes, `ShadowDepth`, writable-depth `Opaque` draws,
//! `Additive`/`Alpha`/`Premultiplied` tail & premultiplication rules, and custom shader eviction.

use super::*;
use crate::asset::{AssetStorage, ShaderAsset};
use crate::render::resources::PbrMaterialCache;
use ae_camera::{Camera, ProjectionMode};
use ae_line::{LineVertex, f16_to_f32, half::pack_hdr_rgba_f16};
use ae_pbr::{PBR_DEPTH_FORMAT, PbrMaterialUniform};
use ae_plugin_api::{LineLightingMode, LineRenderMode, LineRenderer, LineShadowMode};
use wgpu::util::DeviceExt;

pub(super) fn block_immediate<F: std::future::Future>(fut: F) -> F::Output {
    let mut fut = std::pin::pin!(fut);
    let waker = std::task::Waker::noop();
    let mut cx = std::task::Context::from_waker(waker);
    match fut.as_mut().poll(&mut cx) {
        std::task::Poll::Ready(out) => out,
        std::task::Poll::Pending => panic!("wgpu synchronous future stayed pending"),
    }
}

pub(crate) fn try_create_test_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = block_immediate(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        ..Default::default()
    }))
    .ok()?;
    block_immediate(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("LineRenderer Phase 3 Test Device"),
        required_features: wgpu::Features::empty(),
        required_limits: adapter.limits(),
        ..Default::default()
    }))
    .ok()
}

struct ReadbackContext<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    cache: &'a mut LinePipelineCache,
    uniforms: &'a ae_pbr::SceneUniforms,
    shadow: &'a ae_pbr::ShadowSystem,
    mat_cache: &'a PbrMaterialCache,
    shaders: &'a AssetStorage<ShaderAsset>,
}

pub(super) fn make_target_2d(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
    sample_count: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    (tex, view)
}

pub(super) fn read_center_pixel_f16(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    mut encoder: wgpu::CommandEncoder,
    color_tex: &wgpu::Texture,
) -> [f32; 4] {
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("line_rb"),
        size: 256 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        color_tex.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(4),
            },
        },
        wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().expect("mapped readback buffer");
    let offset = 256 * 2 + 2 * 8;
    let lanes: &[u16] = bytemuck::cast_slice(&data[offset..offset + 8]);
    let px = [
        f16_to_f32(lanes[0]),
        f16_to_f32(lanes[1]),
        f16_to_f32(lanes[2]),
        f16_to_f32(lanes[3]),
    ];
    drop(data);
    readback.unmap();
    px
}

pub(super) fn begin_test_pass<'e>(
    enc: &'e mut wgpu::CommandEncoder,
    color_view: &'e wgpu::TextureView,
    depth_view: &'e wgpu::TextureView,
    load_c: wgpu::LoadOp<wgpu::Color>,
    depth_ops: Option<wgpu::Operations<f32>>,
) -> wgpu::RenderPass<'e> {
    enc.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("line_test_pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: color_view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: load_c,
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: depth_view,
            depth_ops,
            stencil_ops: None,
        }),
        ..Default::default()
    })
}

fn render_single_quad_and_read_pixel(
    ctx: &mut ReadbackContext<'_>,
    line: &LineRenderer,
    tex_rgba: [u8; 4],
    vert_color: [f32; 4],
) -> [f32; 4] {
    let format = wgpu::TextureFormat::Rgba16Float;
    let (color_tex, color_view) = make_target_2d(
        ctx.device,
        "line_test_color",
        format,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        1,
    );
    let (_depth_tex, depth_view) = make_target_2d(
        ctx.device,
        "line_test_depth",
        PBR_DEPTH_FORMAT,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        1,
    );
    let tex = ctx.device.create_texture_with_data(
        ctx.queue,
        &wgpu::TextureDescriptor {
            label: Some("line_test_tex"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &tex_rgba,
    );
    let tex_view = tex.create_view(&wgpu::TextureViewDescriptor::default());

    let line_u = LineDrawUniform::from_component(line, 0.0, false);
    let line_u_buf = ctx
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("line_u"),
            contents: bytemuck::bytes_of(&line_u),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let mat_u = PbrMaterialUniform::default();
    let mat_u_buf = ctx
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mat_u"),
            contents: bytemuck::bytes_of(&mat_u),
            usage: wgpu::BufferUsages::UNIFORM,
        });
    let key = LinePipelineKey::for_color(line, format, 1, false);
    let bg = create_line_draw_bind_group(
        ctx.device,
        LineDrawBindGroupDesc {
            layout: ctx.cache.layouts.draw_layout(key.depth_mode),
            line_uniform_buffer: &line_u_buf,
            textures: LineMaterialTextures {
                albedo: &tex_view,
                normal: &ctx.mat_cache.fallbacks().flat_normal,
                metallic_roughness: &ctx.mat_cache.fallbacks().metallic_roughness,
                emissive: &ctx.mat_cache.fallbacks().emissive,
                ao: &ctx.mat_cache.fallbacks().ao,
                uv1: &ctx.mat_cache.fallbacks().white_albedo,
            },
            sampler: ctx.cache.samplers.get(LineSamplerMode::ClampUV),
            uv1_sampler: ctx.cache.samplers.get(LineSamplerMode::ClampUV),
            material_sampler: &ctx.cache.samplers.repeat_uv,
            scene_depth_view: if matches!(key.depth_mode, LineDepthMode::Disabled) {
                None
            } else {
                Some(&depth_view)
            },
            material_uniform_buffer: &mat_u_buf,
        },
    );

    let c = pack_hdr_rgba_f16(vert_color);
    let verts = [
        [-2.0, -2.0, -2.0, 0.0, 0.0],
        [2.0, -2.0, -2.0, 1.0, 0.0],
        [2.0, 2.0, -2.0, 1.0, 1.0],
        [-2.0, 2.0, -2.0, 0.0, 1.0],
    ]
    .map(|[x, y, z, u, v]| LineVertex {
        position: [x, y, z],
        color_hdr_f16: c,
        uv: [u, v],
        sdf_edge: [0, 0],
    });
    let indices: [u32; 6] = [0, 1, 2, 0, 2, 3];
    let vbuf = ctx
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("line_vb"),
            contents: bytemuck::cast_slice(&verts),
            usage: wgpu::BufferUsages::VERTEX,
        });
    let ibuf = ctx
        .device
        .create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("line_ib"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });

    let pipeline = ctx.cache.get_or_create(ctx.device, key, None, ctx.shaders);
    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let writes_depth = key.render_mode.writes_depth();
    begin_test_pass(
        &mut encoder,
        &color_view,
        &depth_view,
        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
        Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(1.0),
            store: wgpu::StoreOp::Store,
        }),
    )
    .set_viewport(0.0, 0.0, 4.0, 4.0, 0.0, 1.0);
    {
        let mut pass = begin_test_pass(
            &mut encoder,
            &color_view,
            &depth_view,
            wgpu::LoadOp::Load,
            writes_depth.then_some(wgpu::Operations {
                load: wgpu::LoadOp::Load,
                store: wgpu::StoreOp::Store,
            }),
        );
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &ctx.uniforms.camera_bind_group, &[]);
        pass.set_bind_group(1, &ctx.uniforms.light_bind_group, &[]);
        pass.set_bind_group(2, &ctx.shadow.shadow_bind_group, &[]);
        pass.set_bind_group(3, &bg, &[]);
        let uv1_buf = ctx
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Line Test UV1"),
                contents: bytemuck::cast_slice(&[[0.0_f32, 0.0_f32]; 4]),
                usage: wgpu::BufferUsages::VERTEX,
            });
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_vertex_buffer(1, uv1_buf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..6, 0, 0..1);
    }
    read_center_pixel_f16(ctx.device, ctx.queue, encoder, &color_tex)
}

#[test]
fn test_gpu_line_pipelines_compile_and_honor_blend_premul_rules() {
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
    let uniforms = ae_pbr::SceneUniforms::new(&device, &queue, &cam);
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
    let mut shaders = AssetStorage::new();
    let bad_handle = shaders.insert(ShaderAsset {
        module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("bad_custom"),
            source: wgpu::ShaderSource::Wgsl(
                "@vertex fn wrong() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }"
                    .into(),
            ),
        }),
        source_code:
            "@vertex fn wrong() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }"
                .to_string(),
        name: "bad_custom".to_string(),
        source_path: String::new(),
    });
    let valid_src = build_line_shader_source(LineDepthMode::Disabled).to_string();
    let valid_handle = shaders.insert(ShaderAsset {
        module: device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("valid_custom"),
            source: wgpu::ShaderSource::Wgsl(valid_src.clone().into()),
        }),
        source_code: valid_src,
        name: "valid_custom".to_string(),
        source_path: String::new(),
    });

    let format = wgpu::TextureFormat::Rgba16Float;
    for msaa in [1u32, 4u32] {
        for lighting_mode in [LineLightingMode::Unlit, LineLightingMode::Lit] {
            for render_mode in [
                LineRenderMode::Opaque,
                LineRenderMode::Cutout { alpha_cutoff: 0.5 },
                LineRenderMode::Alpha,
                LineRenderMode::Premultiplied,
                LineRenderMode::Additive,
            ] {
                let line = LineRenderer {
                    render_mode,
                    lighting_mode,
                    shadow_mode: LineShadowMode::TwoSided,
                    ..LineRenderer::default()
                };
                let ck = LinePipelineKey::for_color(&line, format, msaa, false);
                let _ = cache.get_or_create(&device, ck, Some(bad_handle), &shaders);
                if msaa == 1
                    && lighting_mode == LineLightingMode::Unlit
                    && let Some(sk) = LinePipelineKey::for_shadow(&line)
                {
                    let _ = cache.get_or_create(&device, sk, None, &shaders);
                }
            }
        }
    }

    let mut ctx = ReadbackContext {
        device: &device,
        queue: &queue,
        cache: &mut cache,
        uniforms: &uniforms,
        shadow: &shadow,
        mat_cache: &mat_cache,
        shaders: &shaders,
    };

    // 1. Alpha tail fade: vertex_alpha = 0 fades emissive = 3.5 completely to zero.
    let px_alpha = render_single_quad_and_read_pixel(
        &mut ctx,
        &LineRenderer {
            render_mode: LineRenderMode::Alpha,
            emissive_intensity: 3.5,
            ..LineRenderer::default()
        },
        [255, 128, 64, 255],
        [1.0, 1.0, 1.0, 0.0],
    );
    assert!(px_alpha.iter().all(|c| c.abs() < 1e-3), "got {px_alpha:?}");

    // 2. Premultiplied straight texture: vertex_alpha = 0 still yields pure additive bloom.
    let px_premul = render_single_quad_and_read_pixel(
        &mut ctx,
        &LineRenderer {
            render_mode: LineRenderMode::Premultiplied,
            emissive_intensity: 2.0,
            texture_is_premultiplied: false,
            ..LineRenderer::default()
        },
        [255, 0, 0, 128],
        [1.0, 1.0, 1.0, 0.0],
    );
    assert!((px_premul[0] - 1.0).abs() < 0.05, "got {px_premul:?}");
    assert!(px_premul[3].abs() < 1e-3, "got {px_premul:?}");

    // 3. Premultiplied texture already premultiplied (rgb = 0.5, a = 0.5): NO double multiply.
    let px_no_double = render_single_quad_and_read_pixel(
        &mut ctx,
        &LineRenderer {
            render_mode: LineRenderMode::Premultiplied,
            emissive_intensity: 1.0,
            texture_is_premultiplied: true,
            ..LineRenderer::default()
        },
        [128, 0, 0, 128],
        [1.0, 1.0, 1.0, 1.0],
    );
    assert!((px_no_double[0] - 0.5).abs() < 0.05, "got {px_no_double:?}");
    assert!((px_no_double[3] - 0.5).abs() < 0.05, "got {px_no_double:?}");

    // 4. Writable-depth Opaque draw executes cleanly with zero depth binding hazard.
    let px_opaque = render_single_quad_and_read_pixel(
        &mut ctx,
        &LineRenderer {
            render_mode: LineRenderMode::Opaque,
            emissive_intensity: 1.0,
            depth_fade_distance: 2.0,
            ..LineRenderer::default()
        },
        [0, 255, 0, 255],
        [1.0, 1.0, 1.0, 1.0],
    );
    assert!((px_opaque[1] - 1.0).abs() < 0.05, "got {px_opaque:?}");
    assert!((px_opaque[3] - 1.0).abs() < 0.05, "got {px_opaque:?}");

    // 5. Additive tail fade: vertex_alpha = 0 fades emissive = 4.0 to zero.
    let px_add = render_single_quad_and_read_pixel(
        &mut ctx,
        &LineRenderer {
            render_mode: LineRenderMode::Additive,
            emissive_intensity: 4.0,
            ..LineRenderer::default()
        },
        [255, 255, 255, 255],
        [1.0, 1.0, 1.0, 0.0],
    );
    assert!(px_add.iter().all(|c| c.abs() < 1e-3), "got {px_add:?}");

    // 6. Custom shader eviction clears both pipeline & validation cache records.
    assert!(ctx.cache.custom_validation_cache_len() > 0);
    ctx.cache.evict_custom_shader(bad_handle);
    assert_eq!(ctx.cache.custom_validation_cache_len(), 0);

    // 7. Valid custom shader memoizes once and reuses validation entry on repeat lookup.
    let opaque_ck = LinePipelineKey::for_color(
        &LineRenderer {
            render_mode: LineRenderMode::Opaque,
            ..LineRenderer::default()
        },
        format,
        1,
        false,
    );
    let _ = ctx
        .cache
        .get_or_create(&device, opaque_ck, Some(valid_handle), &shaders);
    let _ = ctx
        .cache
        .get_or_create(&device, opaque_ck, Some(valid_handle), &shaders);
    assert_eq!(ctx.cache.custom_validation_cache_len(), 1);
    let mut empty_shaders: AssetStorage<ShaderAsset> = AssetStorage::new();
    ctx.cache.prune_missing_custom_shaders(&empty_shaders);
    assert_eq!(ctx.cache.custom_validation_cache_len(), 0);

    // 7b. Real ShaderAsset retain/release/sweep lifecycle via AssetManager.
    let mut mgr = crate::asset::AssetManager::new();
    let real_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("real_gc_shader"),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(build_line_shader_source(
            LineDepthMode::Disabled,
        ))),
    });
    let sh_handle = mgr.shaders.insert(ShaderAsset {
        name: "gc_test".to_string(),
        source_path: String::from("gc_test.wgsl"),
        source_code: String::new(),
        module: real_module,
    });
    mgr.retain_shader(sh_handle);
    mgr.retain_shader(sh_handle);
    assert_eq!(mgr.shader_ref_count(sh_handle), 2);
    assert!(!mgr.release_shader(sh_handle));
    assert!(mgr.shaders.get(sh_handle).is_some());
    assert!(mgr.release_shader(sh_handle));
    assert!(mgr.shaders.get(sh_handle).is_none());
    assert_eq!(empty_shaders.len(), 0);
    let _ = &mut empty_shaders;

    // 8. Cutout with alpha_cutoff = 0.0 still discards exterior low-alpha texels via max(..., 0.01).
    let px_cutout_discard = render_single_quad_and_read_pixel(
        &mut ctx,
        &LineRenderer {
            render_mode: LineRenderMode::Cutout { alpha_cutoff: 0.0 },
            ..LineRenderer::default()
        },
        [255, 0, 255, 0],
        [1.0, 1.0, 1.0, 1.0],
    );
    assert!(
        px_cutout_discard.iter().all(|c| c.abs() < 1e-3),
        "cutout must discard alpha 0 even when cutoff == 0.0: {px_cutout_discard:?}"
    );

    assert!(
        block_immediate(guard.pop()).is_none(),
        "unexpected WGPU validation error in LineRenderer Phase 3"
    );
}
