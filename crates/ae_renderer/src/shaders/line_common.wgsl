// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Shared ABI layouts, SDF AA, UV scrolling, depth linearization, and compositing helpers
// for LineRenderer ribbon pipelines. Keep struct layouts byte-identical to Rust definitions.

const LINE_PI: f32 = 3.14159265359;
const LINE_INV_SQRT2: f32 = 0.70710678;

const LINE_FEATURE_IBL: u32 = 1u;
const LINE_FEATURE_GTAO: u32 = 4u;
const LINE_FEATURE_SSR: u32 = 8u;
const LINE_FEATURE_VOLUMETRIC_FOG: u32 = 2048u;
const LINE_TIER_HIGH: u32 = 1u;

const LINE_TEX_NORMAL: u32 = 2u;
const LINE_TEX_METALLIC_ROUGHNESS: u32 = 4u;
const LINE_TEX_AO: u32 = 8u;
const LINE_TEX_EMISSIVE: u32 = 16u;

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view_inv: mat4x4<f32>,
    proj_inv: mat4x4<f32>,
    camera_pos: vec4<f32>,
}

struct PbrGlobalConfig {
    quality_tier: u32,
    feature_flags: u32,
    debug_view: u32,
    ibl_intensity: f32,
    max_reflection_mip: f32,
    gtao_strength: f32,
    ssr_strength: f32,
    _padding: u32,
}

struct PointLight {
    position_range: vec4<f32>,
    color_intensity: vec4<f32>,
}

struct Light {
    direction: vec3<f32>,
    grid_scale: f32,
    color: vec3<f32>,
    point_light_count: u32,
    ambient_color: vec3<f32>,
    _padding3: u32,
    fog_params: vec4<f32>,
    point_lights: array<PointLight, 8>,
    height_fog_params: vec4<f32>,
}

struct ReflectionProbeUniform {
    center_radius: vec4<f32>,
    box_min_enabled: vec4<f32>,
    box_max_intensity: vec4<f32>,
    params: vec4<f32>,
}

struct LightSpaceUniform {
    matrices: array<mat4x4<f32>, 4>,
    cascade_splits: vec4<f32>,
    shadow_bias: f32,
    pcf_radius: i32,
    shadow_enabled: u32,
    cascade_count: u32,
    pcss_params: vec4<f32>,
}

struct PbrMaterialUniform {
    base_color_factor: vec4<f32>,
    emissive_factor_intensity: vec4<f32>,
    pbr_params: vec4<f32>,      // x: metallic, y: roughness, z: reflectance, w: ao_strength
    surface_params: vec4<f32>,  // x: normal_scale, y: alpha_cutoff, z: clear_coat, w: clear_coat_roughness
    uv_tiling_offset: vec4<f32>,
    detail_params: vec4<f32>,   // x: anisotropy, y: detail_uv_scale, z: detail_normal_strength, w: reserved
    flags: vec4<u32>,           // x: shading_model, y: texture_mask, z: double_sided, w: uv1_channel_mask
}

struct LineDrawUniform {
    // x: texture_scale_u, y: texture_scale_v, z: uv_scroll_u, w: uv_scroll_v
    uv_transform: vec4<f32>,
    // x: uv1_scale_u, y: uv1_scale_v, z: uv1_scroll_u, w: uv1_scroll_v
    uv1_transform: vec4<f32>,
    // x: elapsed_time, y: edge_softness_px, z: depth_fade_distance, w: emissive_intensity
    render_params: vec4<f32>,
    // x: alpha_cutoff, y: is_premultiplied, z: tex_is_premul, w: receive_shadows
    mode_flags: vec4<f32>,
    // x: is_opaque_or_cutout, y: is_cutout, z: has_pbr_material, w: prepass_roughness
    pass_flags: vec4<f32>,
    // x: probe_enabled (0|1), y: probe_intensity_override (-1 = global, >=0 = explicit)
    probe_params: vec4<f32>,
    // Object-to-world transform for GPU-side static LineSpace::Local ribbons.
    model_matrix: mat4x4<f32>,
    // Inverse-transpose upper 3x3 padded to mat4x4 for lit normals under uniform/affine transforms.
    normal_matrix: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var<uniform> pbr_config: PbrGlobalConfig;

@group(1) @binding(0) var<uniform> light: Light;
@group(1) @binding(1) var ibl_irradiance: texture_cube<f32>;
@group(1) @binding(2) var ibl_prefiltered: texture_cube<f32>;
@group(1) @binding(3) var ibl_brdf_lut: texture_2d<f32>;
@group(1) @binding(4) var ibl_sampler: sampler;
@group(1) @binding(5) var gtao_texture: texture_2d<f32>;
@group(1) @binding(6) var ssr_texture: texture_2d<f32>;
@group(1) @binding(7) var screen_sampler: sampler;
@group(1) @binding(8) var<uniform> probe_box: ReflectionProbeUniform;

@group(2) @binding(0) var shadow_map: texture_depth_2d_array;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;
@group(2) @binding(2) var<uniform> light_space: LightSpaceUniform;

@group(3) @binding(0) var<uniform> line_u: LineDrawUniform;
@group(3) @binding(1) var line_texture: texture_2d<f32>;
@group(3) @binding(2) var line_sampler: sampler;
// @group(3) @binding(3) is supplied by line_depth_single.wgsl or line_depth_msaa.wgsl.
@group(3) @binding(4) var<uniform> material: PbrMaterialUniform;
@group(3) @binding(5) var t_normal: texture_2d<f32>;
@group(3) @binding(6) var t_metallic_roughness: texture_2d<f32>;
@group(3) @binding(7) var t_emissive: texture_2d<f32>;
@group(3) @binding(8) var t_ao: texture_2d<f32>;
@group(3) @binding(9) var line_uv1_texture: texture_2d<f32>;
@group(3) @binding(10) var line_uv1_sampler: sampler;
@group(3) @binding(11) var material_sampler: sampler;

fn line_safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if len_sq < 1e-10 {
        return fallback;
    }
    return v * inverseSqrt(len_sq);
}

fn line_scrolled_uv(uv: vec2<f32>) -> vec2<f32> {
    return uv * line_u.uv_transform.xy + line_u.uv_transform.zw * line_u.render_params.x;
}

fn line_scrolled_uv1(uv1: vec2<f32>) -> vec2<f32> {
    return uv1 * line_u.uv1_transform.xy + line_u.uv1_transform.zw * line_u.render_params.x;
}

// Vector-gradient SDF anti-aliasing preserving center brightness on 1-2 px thin ribbons.
fn line_sdf_edge_alpha(sdf_edge: vec2<f32>) -> f32 {
    let dist = length(sdf_edge);
    let fw = vec2<f32>(fwidth(sdf_edge.x), fwidth(sdf_edge.y));
    let softness = max(line_u.render_params.y, 0.0);
    let aa = max(length(fw) * LINE_INV_SQRT2 * softness, 1e-4);
    return 1.0 - smoothstep(max(1.0 - 2.0 * aa, 0.0), 1.0, dist);
}

fn line_linearize_view_z(uv: vec2<f32>, depth: f32) -> f32 {
    let ndc = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    let view_h = camera.proj_inv * ndc;
    let w = select(view_h.w, 1e-5, abs(view_h.w) < 1e-5);
    return -(view_h.z / w);
}

fn line_depth_fade_factor(frag_pos: vec4<f32>) -> f32 {
    if line_u.pass_flags.x > 0.5 {
        return 1.0;
    }
    let fade_dist = line_u.render_params.z;
    if fade_dist <= 1e-5 {
        return 1.0;
    }
    let dims = line_scene_depth_dimensions();
    if dims.x <= 0 || dims.y <= 0 {
        return 1.0;
    }
    let max_coord = vec2<i32>(dims.x - 1, dims.y - 1);
    let px = clamp(vec2<i32>(frag_pos.xy), vec2<i32>(0, 0), max_coord);
    let scene_depth = line_load_scene_depth(px);
    // Skip fading against far-plane background pixels.
    if scene_depth >= 0.99999 {
        return 1.0;
    }
    let screen_uv = (vec2<f32>(px) + vec2<f32>(0.5)) / vec2<f32>(dims);
    let scene_z = line_linearize_view_z(screen_uv, scene_depth);
    let frag_z = line_linearize_view_z(screen_uv, frag_pos.z);
    return clamp((scene_z - frag_z) / fade_dist, 0.0, 1.0);
}

// Lit composition keeps direct/IBL radiance unscaled by line.emissive_intensity so emission
// gain boosts only emissive output without dimming sunlight or blowing out diffuse surfaces.
fn line_compose_lit_color(
    lit_rgb: vec3<f32>,
    mat_emissive_rgb: vec3<f32>,
    tex_alpha: f32,
    vertex_alpha: f32,
    edge_alpha: f32,
    depth_alpha: f32,
) -> vec4<f32> {
    let emissive_gain = max(line_u.render_params.w, 0.0);
    let combined_rgb = lit_rgb + mat_emissive_rgb * emissive_gain;
    if line_u.pass_flags.x > 0.5 {
        return vec4<f32>(combined_rgb, 1.0);
    }
    let tex_is_premul = line_u.mode_flags.z > 0.5;
    let tex_a_mask = select(tex_alpha, 1.0, tex_is_premul);
    let geom_mask = clamp(edge_alpha * depth_alpha, 0.0, 1.0);
    let coverage = clamp(tex_alpha * geom_mask, 0.0, 1.0);
    let out_alpha = clamp(vertex_alpha * coverage, 0.0, 1.0);
    let rgb_factor = select(
        vertex_alpha * tex_a_mask * geom_mask,
        select(coverage, geom_mask, tex_is_premul),
        line_u.mode_flags.y > 0.5,
    );
    return vec4<f32>(combined_rgb * rgb_factor, out_alpha);
}

// Unified double-premultiplication-safe unlit color/emissive composition across all 5 render modes:
// - Opaque / Cutout: returns un-premultiplied RGB scaled by emissive_intensity with alpha = 1.0.
// - Alpha / Additive: vertex alpha fades emissive cleanly down to zero at ribbon tails.
// - Premultiplied: a = 0 preserves pure additive glow while honoring pre-multiplied textures.
fn line_compose_color(
    base_rgb: vec3<f32>,
    tex_alpha: f32,
    vertex_alpha: f32,
    edge_alpha: f32,
    depth_alpha: f32,
) -> vec4<f32> {
    let emissive = max(line_u.render_params.w, 0.0);
    return line_compose_lit_color(
        base_rgb * emissive,
        vec3<f32>(0.0),
        tex_alpha,
        vertex_alpha,
        edge_alpha,
        depth_alpha,
    );
}
