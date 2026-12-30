// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! CPU unit tests verifying WGSL compilation/validation (`naga`), ABI alignment against
//! `ae_line`/`ae_pbr`/`ae_camera`/`ae_light`, blend/depth/shadow pipeline matrices,
//! sampler wrap rules, and custom shader ABI rejection safety.

use super::*;
use ae_camera::CameraUniform;
use ae_light::{LightSpaceUniform, LightUniform};
use ae_line::{LineLightingVertex, LineVertex};
use ae_pbr::{
    PBR_DEPTH_FORMAT, PbrGlobalConfigUniform, PbrMaterialUniform, ReflectionProbeUniform,
};
use ae_plugin_api::{
    LineLightingMode, LineRenderMode, LineRenderer, LineShadowMode, LineTextureMode,
};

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

#[test]
fn test_all_builtin_line_wgsl_variants_validate_with_naga_and_match_abi() {
    for depth_mode in [
        LineDepthMode::Disabled,
        LineDepthMode::SingleSample,
        LineDepthMode::Multisampled,
    ] {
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
            wgsl_struct_size(&module, "ReflectionProbeUniform") as usize,
            core::mem::size_of::<ReflectionProbeUniform>()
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

    let prepass_mod = validate_wgsl_module(LINE_PREPASS_SHADER_SOURCE, "ZPrepass");
    assert_eq!(
        wgsl_struct_size(&prepass_mod, "LinePrepassUniform") as usize,
        core::mem::size_of::<LineDrawUniform>()
    );
    for name in [
        "vs_line_prepass_unlit",
        "vs_line_prepass_lit",
        "fs_line_prepass_opaque_unlit",
        "fs_line_prepass_opaque_lit",
        "fs_line_prepass_cutout_unlit",
        "fs_line_prepass_cutout_lit",
    ] {
        assert!(prepass_mod.entry_points.iter().any(|ep| ep.name == name));
    }
}

#[test]
fn test_msaa_depth_shader_takes_min_across_all_samples() {
    let msaa_src = build_line_shader_source(LineDepthMode::Multisampled);
    assert!(msaa_src.contains("textureNumSamples(scene_depth_ms)"));
    assert!(msaa_src.contains("min(closest, textureLoad(scene_depth_ms, px, i32(s)))"));
    assert!(!msaa_src.contains("LINE_SDF_PACK_SCALE"));
    assert!(!LINE_SHADOW_SHADER_SOURCE.contains("LINE_SHADOW_SDF_PACK_SCALE"));
}

#[test]
fn test_uniform_abi_and_vertex_layouts_match_cpu_structs() {
    assert_eq!(core::mem::size_of::<LineDrawUniform>(), 208);
    assert_eq!(core::mem::size_of::<LineDrawUniform>() % 16, 0);

    let u = LineDrawUniform::default()
        .with_transform(glam::Mat4::from_scale(glam::Vec3::new(2.0, 4.0, 1.0)));
    assert_eq!(u.normal_matrix[0][0], 0.5);
    assert_eq!(u.normal_matrix[1][1], 0.25);
    assert_eq!(u.normal_matrix[2][2], 1.0);
    // Singular transform falls back cleanly to identity normal matrix.
    let bad = LineDrawUniform::default().with_transform(glam::Mat4::from_scale(glam::Vec3::ZERO));
    assert_eq!(bad.normal_matrix[0][0], 1.0);
    assert_eq!(bad.normal_matrix[1][1], 1.0);

    let v_layout = line_vertex_layout();
    assert_eq!(
        v_layout.array_stride,
        core::mem::size_of::<LineVertex>() as u64
    );
    assert_eq!(v_layout.attributes[1].format, wgpu::VertexFormat::Float16x4);
    assert_eq!(v_layout.attributes[3].format, wgpu::VertexFormat::Float16x2);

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
    assert_eq!(ck_opaque.depth_mode, LineDepthMode::Disabled);
    assert!(ck_opaque.two_sided);
    assert_eq!(line_blend_state(ck_opaque.render_mode), None);
    assert_eq!(
        line_depth_stencil_state(ck_opaque).depth_write_enabled,
        Some(true)
    );
    let sk_opaque = LinePipelineKey::for_shadow(&opaque).expect("TwoSided casts shadows");
    assert_eq!(sk_opaque.pass_kind, LinePassKind::ShadowDepth);
    assert_eq!(sk_opaque.depth_mode, LineDepthMode::Disabled);
    assert!(sk_opaque.two_sided);
    assert_eq!(sk_opaque.scene_format, PBR_DEPTH_FORMAT);
    assert!(line_shadow_depth_bias(sk_opaque.shadow_bias_steps).constant > 0);

    // Non-Cutout shadow modes deduplicate to Opaque and saturate shadow_bias at 0.032.
    let additive_shadow = LineRenderer {
        render_mode: LineRenderMode::Additive,
        shadow_mode: LineShadowMode::TwoSided,
        shadow_bias: 0.9,
        ..LineRenderer::default()
    };
    let premul_shadow = LineRenderer {
        render_mode: LineRenderMode::Premultiplied,
        shadow_mode: LineShadowMode::TwoSided,
        shadow_bias: 0.032,
        ..LineRenderer::default()
    };
    assert_eq!(
        LinePipelineKey::for_shadow(&additive_shadow),
        LinePipelineKey::for_shadow(&premul_shadow)
    );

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
    let valid_no_depth = build_line_shader_source(LineDepthMode::Disabled);
    let valid_single = build_line_shader_source(LineDepthMode::SingleSample);
    let valid_msaa = build_line_shader_source(LineDepthMode::Multisampled);
    assert!(
        validate_custom_line_shader(
            valid_no_depth,
            LineLightingMode::Unlit,
            LineDepthMode::Disabled
        )
        .is_ok()
    );
    assert!(
        validate_custom_line_shader(
            valid_single,
            LineLightingMode::Lit,
            LineDepthMode::SingleSample
        )
        .is_ok()
    );
    assert!(
        validate_custom_line_shader(
            valid_msaa,
            LineLightingMode::Unlit,
            LineDepthMode::Multisampled
        )
        .is_ok()
    );
    assert!(
        validate_custom_line_shader(
            valid_single,
            LineLightingMode::Unlit,
            LineDepthMode::Disabled
        )
        .is_err()
    );
    assert!(
        validate_custom_line_shader(
            valid_single,
            LineLightingMode::Unlit,
            LineDepthMode::Multisampled
        )
        .is_err()
    );
    assert!(
        validate_custom_line_shader("   ", LineLightingMode::Unlit, LineDepthMode::SingleSample)
            .is_err()
    );
    assert!(
        validate_custom_line_shader(
            "@vertex fn broken( {",
            LineLightingMode::Unlit,
            LineDepthMode::SingleSample
        )
        .is_err()
    );
    // Reject missing @location(0) fragment output.
    let no_fs_out = "@vertex fn vs_unlit(@location(0) p: vec3<f32>) -> @builtin(position) vec4<f32> { return vec4<f32>(p, 1.0); } @fragment fn fs_unlit() {}";
    assert!(
        validate_custom_line_shader(no_fs_out, LineLightingMode::Unlit, LineDepthMode::Disabled)
            .is_err()
    );
    // Reject wrong vertex attribute vector width (@location(0) expects vec3<f32>).
    let bad_vs_ty = "@vertex fn vs_unlit(@location(0) p: vec2<f32>) -> @builtin(position) vec4<f32> { return vec4<f32>(p, 0.0, 1.0); } @fragment fn fs_unlit() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }";
    assert!(
        validate_custom_line_shader(bad_vs_ty, LineLightingMode::Unlit, LineDepthMode::Disabled)
            .is_err()
    );
    // Verify cascade_ortho_heights_from_splits matches ae_light::compute_cascade_light_space margin.
    let heights = ae_light::cascade_ortho_heights_from_splits([4.0, 15.0, 45.0, 150.0]);
    assert!((heights[0] - 12.0).abs() < 1e-4);
    assert!((heights[1] - 16.5).abs() < 1e-4);
    assert!((heights[2] - 45.0).abs() < 1e-4);
    assert!((heights[3] - 157.5).abs() < 1e-4);
    let bad_loc = "@vertex fn vs_unlit(@location(4) extra: vec4<f32>) -> @builtin(position) vec4<f32> { return extra; } @fragment fn fs_unlit() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }";
    assert!(
        validate_custom_line_shader(bad_loc, LineLightingMode::Unlit, LineDepthMode::Disabled)
            .is_err()
    );
    // Reject mismatched resource type on @group(1) @binding(0) (texture instead of uniform).
    let bad_bind = "@group(1) @binding(0) var wrong_tex: texture_2d<f32>; @vertex fn vs_unlit() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); } @fragment fn fs_unlit() -> @location(0) vec4<f32> { let _ = textureDimensions(wrong_tex); return vec4<f32>(1.0); }";
    assert!(
        validate_custom_line_shader(bad_bind, LineLightingMode::Unlit, LineDepthMode::Disabled)
            .is_err()
    );
    // Reject unknown binding slot on @group(3) @binding(9).
    let bad_slot = "@group(3) @binding(9) var<uniform> extra_u: vec4<f32>; @vertex fn vs_unlit() -> @builtin(position) vec4<f32> { return extra_u; } @fragment fn fs_unlit() -> @location(0) vec4<f32> { return vec4<f32>(1.0); }";
    assert!(
        validate_custom_line_shader(bad_slot, LineLightingMode::Unlit, LineDepthMode::Disabled)
            .is_err()
    );

    let wrong_ep =
        "@vertex fn other_vs() -> @builtin(position) vec4<f32> { return vec4<f32>(0.0); }";
    let err = validate_custom_line_shader(
        wrong_ep,
        LineLightingMode::Unlit,
        LineDepthMode::SingleSample,
    )
    .expect_err("missing entry points must fail");
    assert!(err.message.contains("missing required entry points"));
    assert_ne!(
        pipeline_cache::test_hash_shader_source("a"),
        pipeline_cache::test_hash_shader_source("b")
    );
}
