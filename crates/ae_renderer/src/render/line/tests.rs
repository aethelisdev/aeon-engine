// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit and headless GPU tests verifying WGSL compilation/validation (`naga`), ABI alignment
//! against `ae_line`/`ae_pbr`/`ae_camera`/`ae_light`, blend/depth/shadow pipeline matrices,
//! sampler wrap rules, custom shader fallback safety, and real GPU pixel readback for
//! `Alpha`, `Premultiplied`, and `texture_is_premultiplied` contracts.

use super::*;
use crate::asset::{AssetStorage, ShaderAsset};
use crate::render::resources::PbrMaterialCache;
use ae_camera::{Camera, CameraUniform, ProjectionMode};
use ae_light::{LightSpaceUniform, LightUniform};
use ae_line::{
    LineLightingVertex, LineVertex, SDF_EDGE_PACK_SCALE, f16_to_f32, half::pack_hdr_rgba_f16,
};
use ae_pbr::{PBR_DEPTH_FORMAT, PbrGlobalConfigUniform, PbrMaterialUniform};
use ae_plugin_api::{
    LineLightingMode, LineRenderMode, LineRenderer, LineShadowMode, LineTextureMode,
};
use wgpu::util::DeviceExt;

fn validate_wgsl_module(source: &str, label: &str) -> naga::Module {
    let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|err| {
        panic!(
            "WGSL parse failed for {label}:\n{}",
            err.emit_to_string(source)
        )
    });
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    );
    if let Err(err) = validator.validate(&module) {
        panic!("WGSL validation failed for {label}: {err}");
    }
    module
}

fn wgsl_struct_size(module: &naga::Module, name: &str) -> u32 {
    for (_, ty) in module.types.iter() {
        if ty.name.as_deref() == Some(name)
            && let naga::TypeInner::Struct { span, .. } = ty.inner
        {
            return span;
        }
    }
    panic!("WGSL struct '{name}' not found in module");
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

fn try_create_test_device() -> Option<(wgpu::Device, wgpu::Queue)> {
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

#[test]
fn test_all_builtin_line_wgsl_variants_validate_with_naga_and_match_abi() {
    for depth_mode in [LineDepthMode::SingleSample, LineDepthMode::Multisampled] {
        let src = build_line_shader_source(depth_mode);
        let module = validate_wgsl_module(src, &format!("{depth_mode:?}"));
        for (stage, name) in [
            (naga::ShaderStage::Vertex, "vs_unlit"),
            (naga::ShaderStage::Fragment, "fs_unlit"),
            (naga::ShaderStage::Vertex, "vs_lit"),
            (naga::ShaderStage::Fragment, "fs_lit"),
        ] {
            assert!(
                module
                    .entry_points
                    .iter()
                    .any(|ep| ep.stage == stage && ep.name == name),
                "missing entry point {name} in {depth_mode:?}"
            );
        }
        assert_eq!(
            wgsl_struct_size(&module, "CameraUniform") as usize,
            core::mem::size_of::<CameraUniform>()
        );
        assert_eq!(
            wgsl_struct_size(&module, "PbrGlobalConfig") as usize,
            core::mem::size_of::<PbrGlobalConfigUniform>()
        );
        assert_eq!(
            wgsl_struct_size(&module, "Light") as usize,
            core::mem::size_of::<LightUniform>()
        );
        assert_eq!(
            wgsl_struct_size(&module, "LightSpaceUniform") as usize,
            core::mem::size_of::<LightSpaceUniform>()
        );
        assert_eq!(
            wgsl_struct_size(&module, "PbrMaterialUniform") as usize,
            core::mem::size_of::<PbrMaterialUniform>()
        );
        assert_eq!(
            wgsl_struct_size(&module, "LineDrawUniform") as usize,
            core::mem::size_of::<LineDrawUniform>()
        );
    }

    let shadow_mod = validate_wgsl_module(LINE_SHADOW_SHADER_SOURCE, "ShadowDepth");
    assert_eq!(
        wgsl_struct_size(&shadow_mod, "LineShadowUniform") as usize,
        core::mem::size_of::<LineDrawUniform>()
    );
    for name in [
        "vs_line_shadow",
        "vs_line_shadow_cutout",
        "fs_line_shadow_cutout",
    ] {
        assert!(shadow_mod.entry_points.iter().any(|ep| ep.name == name));
    }
}

#[test]
fn test_wgsl_sdf_scale_constant_matches_ae_line() {
    let expected = format!("const LINE_SDF_PACK_SCALE: f32 = {SDF_EDGE_PACK_SCALE:.1};");
    let expected_shadow =
        format!("const LINE_SHADOW_SDF_PACK_SCALE: f32 = {SDF_EDGE_PACK_SCALE:.1};");
    assert!(build_line_shader_source(LineDepthMode::SingleSample).contains(&expected));
    assert!(LINE_SHADOW_SHADER_SOURCE.contains(&expected_shadow));
}

#[test]
fn test_uniform_abi_and_vertex_layouts_match_cpu_structs() {
    assert_eq!(core::mem::size_of::<LineDrawUniform>(), 64);
    assert_eq!(core::mem::size_of::<LineDrawUniform>() % 16, 0);

    let v_layout = line_vertex_layout();
    assert_eq!(
        v_layout.array_stride,
        core::mem::size_of::<LineVertex>() as u64
    );
    assert_eq!(v_layout.attributes[1].format, wgpu::VertexFormat::Float16x4);
    assert_eq!(v_layout.attributes[3].format, wgpu::VertexFormat::Snorm16x2);

    let l_layout = line_lighting_vertex_layout();
    assert_eq!(
        l_layout.array_stride,
        core::mem::size_of::<LineLightingVertex>() as u64
    );
    assert_eq!(l_layout.attributes[0].shader_location, 4);
    assert_eq!(l_layout.attributes[1].shader_location, 5);
}

#[test]
fn test_uniform_sanitizes_non_finite_inputs_and_flags_modes() {
    let line = LineRenderer {
        texture_scale: [f32::NAN, 2.0],
        uv_scroll: [f32::INFINITY, -0.5],
        edge_softness_px: -3.0,
        depth_fade_distance: f32::NAN,
        emissive_intensity: -1.5,
        render_mode: LineRenderMode::Cutout { alpha_cutoff: 1.8 },
        texture_is_premultiplied: true,
        receive_shadows: true,
        ..LineRenderer::default()
    };
    let u = LineDrawUniform::from_component(&line, f32::NAN, true);
    assert_eq!(u.uv_transform, [1.0, 2.0, 0.0, -0.5]);
    assert_eq!(u.render_params, [0.0, 0.0, 0.0, 0.0]);
    assert_eq!(u.mode_flags, [1.0, 0.0, 1.0, 1.0]);
    assert_eq!(u.pass_flags, [1.0, 1.0, 1.0, 0.0]);

    let premul_line = LineRenderer {
        render_mode: LineRenderMode::Premultiplied,
        ..LineRenderer::default()
    };
    let up = LineDrawUniform::from_component(&premul_line, 2.5, false);
    assert_eq!(up.render_params[0], 2.5);
    assert_eq!(up.mode_flags[1], 1.0);
    assert_eq!(up.pass_flags, [0.0, 0.0, 0.0, 0.0]);
}

#[test]
fn test_pipeline_key_blend_depth_and_shadow_matrix() {
    let format = wgpu::TextureFormat::Rgba16Float;
    let opaque = LineRenderer {
        render_mode: LineRenderMode::Opaque,
        shadow_mode: LineShadowMode::TwoSided,
        shadow_bias: 0.005,
        ..LineRenderer::default()
    };
    let ck_opaque = LinePipelineKey::for_color(&opaque, format, 1, false);
    assert_eq!(ck_opaque.depth_mode, LineDepthMode::SingleSample);
    assert_eq!(line_blend_state(ck_opaque.render_mode), None);
    assert_eq!(
        line_depth_stencil_state(ck_opaque).depth_write_enabled,
        Some(true)
    );
    let sk_opaque = LinePipelineKey::for_shadow(&opaque).expect("TwoSided casts shadows");
    assert_eq!(sk_opaque.pass_kind, LinePassKind::ShadowDepth);
    assert!(sk_opaque.two_sided);
    assert_eq!(sk_opaque.scene_format, PBR_DEPTH_FORMAT);
    assert!(line_shadow_depth_bias(sk_opaque.shadow_bias_steps).constant > 0);

    let alpha = LineRenderer {
        render_mode: LineRenderMode::Alpha,
        shadow_mode: LineShadowMode::Off,
        ..LineRenderer::default()
    };
    let ck_alpha = LinePipelineKey::for_color(&alpha, format, 4, false);
    assert_eq!(ck_alpha.depth_mode, LineDepthMode::Multisampled);
    assert_eq!(
        line_blend_state(ck_alpha.render_mode),
        Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING)
    );
    assert_eq!(
        line_depth_stencil_state(ck_alpha).depth_write_enabled,
        Some(false)
    );
    assert!(LinePipelineKey::for_shadow(&alpha).is_none());

    let additive_blend = line_blend_state(LineRenderModeKey::Additive).expect("additive blend");
    assert_eq!(additive_blend.color.src_factor, wgpu::BlendFactor::One);
    assert_eq!(additive_blend.color.dst_factor, wgpu::BlendFactor::One);
    assert_eq!(additive_blend.alpha.src_factor, wgpu::BlendFactor::Zero);
    assert_eq!(additive_blend.alpha.dst_factor, wgpu::BlendFactor::One);
}

#[test]
fn test_sampler_mode_selects_repeat_u_only_when_required() {
    let stretch = LineRenderer {
        texture_mode: LineTextureMode::Stretch,
        uv_scroll: [0.0, 0.0],
        ..LineRenderer::default()
    };
    assert_eq!(
        LineSamplerMode::from_component(&stretch),
        LineSamplerMode::ClampUV
    );

    let scroll_u = LineRenderer {
        texture_mode: LineTextureMode::Stretch,
        uv_scroll: [0.25, 0.0],
        ..LineRenderer::default()
    };
    assert_eq!(
        LineSamplerMode::from_component(&scroll_u),
        LineSamplerMode::RepeatUClampV
    );

    let tile = LineRenderer {
        texture_mode: LineTextureMode::Tile {
            units_per_repeat: 1.0,
        },
        uv_scroll: [0.0, 0.0],
        ..LineRenderer::default()
    };
    assert_eq!(
        LineSamplerMode::from_component(&tile),
        LineSamplerMode::RepeatUClampV
    );
}

#[test]
fn test_custom_shader_validation_accepts_valid_and_rejects_malformed() {
    let valid_src = build_line_shader_source(LineDepthMode::SingleSample);
    assert!(validate_custom_line_shader(valid_src, LineLightingMode::Unlit).is_ok());
    assert!(validate_custom_line_shader(valid_src, LineLightingMode::Lit).is_ok());
    assert!(validate_custom_line_shader("   ", LineLightingMode::Unlit).is_err());
    assert!(validate_custom_line_shader("@vertex fn broken( {", LineLightingMode::Unlit).is_err());

    let wrong_ep =
        "@vertex fn other_vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }";
    let err = validate_custom_line_shader(wrong_ep, LineLightingMode::Unlit)
        .expect_err("missing entry points must fail");
    assert!(err.message.contains("missing required entry points"));
    assert_ne!(
        pipeline_cache::test_hash_shader_source("a"),
        pipeline_cache::test_hash_shader_source("b")
    );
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

fn render_single_quad_and_read_pixel(
    ctx: &mut ReadbackContext<'_>,
    line: &LineRenderer,
    tex_rgba: [u8; 4],
    vert_color: [f32; 4],
) -> [f32; 4] {
    let format = wgpu::TextureFormat::Rgba16Float;
    let color_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("line_test_color"),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let color_view = color_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let depth_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("line_test_depth"),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: PBR_DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());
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
    let bg = create_line_draw_bind_group(
        ctx.device,
        LineDrawBindGroupDesc {
            layout: ctx.cache.layouts.draw_layout(LineDepthMode::SingleSample),
            line_uniform_buffer: &line_u_buf,
            textures: LineMaterialTextures {
                albedo: &tex_view,
                normal: &ctx.mat_cache.fallbacks().flat_normal,
                metallic_roughness: &ctx.mat_cache.fallbacks().metallic_roughness,
                emissive: &ctx.mat_cache.fallbacks().emissive,
                ao: &ctx.mat_cache.fallbacks().ao,
            },
            sampler: ctx.cache.samplers.get(LineSamplerMode::ClampUV),
            scene_depth_view: &depth_view,
            material_uniform_buffer: &mat_u_buf,
        },
    );

    let c = pack_hdr_rgba_f16(vert_color);
    let verts = [
        LineVertex {
            position: [-2.0, -2.0, -2.0],
            color_hdr_f16: c,
            uv: [0.0, 0.0],
            sdf_edge: [0, 0],
        },
        LineVertex {
            position: [2.0, -2.0, -2.0],
            color_hdr_f16: c,
            uv: [1.0, 0.0],
            sdf_edge: [0, 0],
        },
        LineVertex {
            position: [2.0, 2.0, -2.0],
            color_hdr_f16: c,
            uv: [1.0, 1.0],
            sdf_edge: [0, 0],
        },
        LineVertex {
            position: [-2.0, 2.0, -2.0],
            color_hdr_f16: c,
            uv: [0.0, 1.0],
            sdf_edge: [0, 0],
        },
    ];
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
    let readback = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("line_rb"),
        size: 256 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let key = LinePipelineKey::for_color(line, format, 1, false);
    let pipeline = ctx.cache.get_or_create(ctx.device, key, None, ctx.shaders);

    let mut encoder = ctx
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut init = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("clear_depth"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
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
        init.set_viewport(0.0, 0.0, 4.0, 4.0, 0.0, 1.0);
    }
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("line_read_only_depth_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &color_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth_view,
                depth_ops: None,
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &ctx.uniforms.camera_bind_group, &[]);
        pass.set_bind_group(1, &ctx.uniforms.light_bind_group, &[]);
        pass.set_bind_group(2, &ctx.shadow.shadow_bind_group, &[]);
        pass.set_bind_group(3, &bg, &[]);
        pass.set_vertex_buffer(0, vbuf.slice(..));
        pass.set_index_buffer(ibuf.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..6, 0, 0..1);
    }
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
    ctx.queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = ctx.device.poll(wgpu::PollType::wait_indefinitely());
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

    // Compile all color (1x + MSAA=4, Unlit + Lit, all 5 modes) and ShadowDepth variants.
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
    let alpha_line = LineRenderer {
        render_mode: LineRenderMode::Alpha,
        emissive_intensity: 3.5,
        ..LineRenderer::default()
    };
    let px_alpha = render_single_quad_and_read_pixel(
        &mut ctx,
        &alpha_line,
        [255, 128, 64, 255],
        [1.0, 1.0, 1.0, 0.0],
    );
    assert!(px_alpha.iter().all(|c| c.abs() < 1e-3), "got {px_alpha:?}");

    // 2. Premultiplied straight texture: vertex_alpha = 0 still yields pure additive bloom.
    let premul_line = LineRenderer {
        render_mode: LineRenderMode::Premultiplied,
        emissive_intensity: 2.0,
        texture_is_premultiplied: false,
        ..LineRenderer::default()
    };
    let px_premul = render_single_quad_and_read_pixel(
        &mut ctx,
        &premul_line,
        [255, 0, 0, 128],
        [1.0, 1.0, 1.0, 0.0],
    );
    assert!((px_premul[0] - 1.0).abs() < 0.05, "got {px_premul:?}");
    assert!(px_premul[3].abs() < 1e-3, "got {px_premul:?}");

    // 3. Premultiplied texture already premultiplied (rgb = 0.5, a = 0.5): NO double multiply.
    let premul_tex_line = LineRenderer {
        render_mode: LineRenderMode::Premultiplied,
        emissive_intensity: 1.0,
        texture_is_premultiplied: true,
        ..LineRenderer::default()
    };
    let px_no_double = render_single_quad_and_read_pixel(
        &mut ctx,
        &premul_tex_line,
        [128, 0, 0, 128],
        [1.0, 1.0, 1.0, 1.0],
    );
    assert!((px_no_double[0] - 0.5).abs() < 0.05, "got {px_no_double:?}");
    assert!((px_no_double[3] - 0.5).abs() < 0.05, "got {px_no_double:?}");

    assert!(
        block_immediate(guard.pop()).is_none(),
        "unexpected WGPU validation error in LineRenderer Phase 3"
    );
}
