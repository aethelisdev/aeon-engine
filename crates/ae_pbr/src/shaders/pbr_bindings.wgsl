// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

const PI: f32 = 3.14159265359;

const TIER_ULTRA: u32 = 0u;
const TIER_HIGH: u32 = 1u;
const TIER_MEDIUM: u32 = 2u;
const TIER_LOW: u32 = 3u;
const TIER_STYLIZED: u32 = 4u;

const FEATURE_IBL: u32 = 1u;
const FEATURE_NORMAL_MAPPING: u32 = 2u;
const FEATURE_GTAO: u32 = 4u;
const FEATURE_SSR: u32 = 8u;
const FEATURE_ANISOTROPY: u32 = 16u;
const FEATURE_CLEAR_COAT: u32 = 32u;
const FEATURE_DETAIL_MAPS: u32 = 64u;
const FEATURE_PCSS_SHADOWS: u32 = 128u;
const FEATURE_MULTI_SCATTERING: u32 = 256u;
const FEATURE_SPECULAR_AA: u32 = 512u;
const FEATURE_ADVANCED_LOBES: u32 = 1024u;
const FEATURE_VOLUMETRIC_FOG: u32 = 2048u;

const SHADING_DEFAULT_LIT: u32 = 0u;
const SHADING_UNLIT: u32 = 1u;
const SHADING_CLEAR_COAT: u32 = 2u;
const SHADING_SUBSURFACE: u32 = 3u;
const SHADING_CLOTH: u32 = 4u;

const TEX_ALBEDO: u32 = 1u;
const TEX_NORMAL: u32 = 2u;
const TEX_METALLIC_ROUGHNESS: u32 = 4u;
const TEX_AO: u32 = 8u;
const TEX_EMISSIVE: u32 = 16u;
const TEX_DETAIL_ALBEDO: u32 = 32u;
const TEX_DETAIL_NORMAL: u32 = 64u;

const DEBUG_LIT: u32 = 0u;
const DEBUG_ALBEDO: u32 = 1u;
const DEBUG_NORMALS: u32 = 2u;
const DEBUG_ROUGHNESS: u32 = 3u;
const DEBUG_METALLIC: u32 = 4u;
const DEBUG_AO: u32 = 5u;
const DEBUG_IBL_ONLY: u32 = 6u;
const DEBUG_EMISSIVE: u32 = 7u;
const DEBUG_GTAO_ONLY: u32 = 8u;
const DEBUG_SSR_ONLY: u32 = 9u;
const DEBUG_SHADOW_CASCADES: u32 = 10u;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(6) normal: vec3<f32>,
    @location(8) uv: vec2<f32>,
    @location(10) tangent: vec4<f32>,
    @location(11) uv1: vec2<f32>,
}

struct InstanceInput {
    @location(2) model_matrix_0: vec4<f32>,
    @location(3) model_matrix_1: vec4<f32>,
    @location(4) model_matrix_2: vec4<f32>,
    @location(5) model_matrix_3: vec4<f32>,
    @location(7) color: vec4<f32>,
    @location(9) emissive: vec4<f32>,
}

struct InstanceMaterialInput {
    @location(12) material_idx: u32,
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

@group(1) @binding(0) var<uniform> light: Light;
@group(1) @binding(1) var ibl_irradiance: texture_cube<f32>;
@group(1) @binding(2) var ibl_prefiltered: texture_cube<f32>;
@group(1) @binding(3) var ibl_brdf_lut: texture_2d<f32>;
@group(1) @binding(4) var ibl_sampler: sampler;
@group(1) @binding(5) var gtao_texture: texture_2d<f32>;
@group(1) @binding(6) var ssr_texture: texture_2d<f32>;
@group(1) @binding(7) var screen_sampler: sampler;
@group(1) @binding(8) var<uniform> probe_box: ReflectionProbeUniform;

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

struct PbrMaterialUniform {
    base_color_factor: vec4<f32>,
    emissive_factor_intensity: vec4<f32>,
    pbr_params: vec4<f32>,      // x: metallic, y: roughness, z: reflectance, w: ao_strength
    surface_params: vec4<f32>,  // x: normal_scale, y: alpha_cutoff, z: clear_coat, w: clear_coat_roughness
    uv_tiling_offset: vec4<f32>,
    detail_params: vec4<f32>,   // x: anisotropy, y: detail_uv_scale, z: detail_normal_strength, w: reserved
    flags: vec4<u32>,           // x: shading_model, y: texture_mask, z: double_sided, w: uv1_channel_mask
}

struct PbrGpuInstance {
    model_matrix_0: vec4<f32>,
    model_matrix_1: vec4<f32>,
    model_matrix_2: vec4<f32>,
    model_matrix_3: vec4<f32>,
    color: vec4<f32>,
    emissive: vec4<f32>,
}

struct PbrGpuInstanceMeta {
    bounding_sphere: vec4<f32>,
    material_id: u32,
    probe_id: u32,
    mesh_id: u32,
    flags: u32,
}

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var<uniform> pbr_config: PbrGlobalConfig;
@group(0) @binding(2) var<storage, read> material_palette: array<PbrMaterialUniform>;
@group(0) @binding(3) var<storage, read> gpu_instances: array<PbrGpuInstance>;
@group(0) @binding(4) var<storage, read> gpu_metas: array<PbrGpuInstanceMeta>;
@group(0) @binding(5) var<storage, read> visible_ids: array<u32>;

struct LightSpaceUniform {
    matrices: array<mat4x4<f32>, 4>,
    cascade_splits: vec4<f32>,
    shadow_bias: f32,
    pcf_radius: i32,
    shadow_enabled: u32,
    cascade_count: u32,
    pcss_params: vec4<f32>, // x: light_size, y: max_penumbra_texels, z: softness_mode, w: reserved
}

@group(2) @binding(0) var shadow_map: texture_depth_2d_array;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;
@group(2) @binding(2) var<uniform> light_space: LightSpaceUniform;

@group(3) @binding(0) var<uniform> material: PbrMaterialUniform;
@group(3) @binding(1) var t_albedo: texture_2d<f32>;
@group(3) @binding(2) var t_normal: texture_2d<f32>;
@group(3) @binding(3) var t_metallic_roughness: texture_2d<f32>;
@group(3) @binding(4) var t_ao: texture_2d<f32>;
@group(3) @binding(5) var t_emissive: texture_2d<f32>;
@group(3) @binding(6) var t_detail_albedo: texture_2d<f32>;
@group(3) @binding(7) var t_detail_normal: texture_2d<f32>;
@group(3) @binding(8) var s_material: sampler;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) world_pos: vec3<f32>,
    @location(2) world_normal: vec3<f32>,
    @location(3) world_tangent: vec4<f32>,
    @location(4) uv: vec2<f32>,
    @location(5) emissive: vec3<f32>,
    @location(6) uv1: vec2<f32>,
    @location(7) @interpolate(flat) material_idx: u32,
    @location(8) @interpolate(flat) handedness_sign: f32,
}

struct SurfaceTextureSamples {
    uv: vec2<f32>,
    albedo_tex: vec4<f32>,
    normal_tex: vec3<f32>,
    mr_tex: vec4<f32>,
    ao_tex: f32,
    emissive_tex: vec3<f32>,
    detail_albedo_tex: vec3<f32>,
    detail_normal_tex: vec3<f32>,
    normal_variance: f32,
}

struct SurfaceBasis {
    n: vec3<f32>,
    t: vec3<f32>,
    b: vec3<f32>,
}

struct SurfaceProperties {
    albedo: vec3<f32>,
    emissive: vec3<f32>,
    metallic: f32,
    roughness: f32,
    f0: vec3<f32>,
    f90: f32,
    ao: f32,
    gtao: f32,
    clear_coat: f32,
    clear_coat_roughness: f32,
    anisotropy: f32,
    shading_model: u32,
    basis: SurfaceBasis,
}

fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if len_sq < 1e-10 {
        return fallback;
    }
    return v * inverseSqrt(len_sq);
}

fn fallback_tangent_from_normal(n: vec3<f32>) -> vec3<f32> {
    let axis = select(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0), abs(n.x) > 0.9);
    return safe_normalize(cross(axis, n), vec3<f32>(1.0, 0.0, 0.0));
}

fn has_feature(flag: u32) -> bool {
    return (pbr_config.feature_flags & flag) != 0u;
}

fn resolve_active_material(material_idx: u32) -> PbrMaterialUniform {
    if material_idx != 0u && material_idx < arrayLength(&material_palette) {
        return material_palette[material_idx];
    }
    return material;
}

fn build_pbr_vertex_output(
    model: VertexInput,
    m0: vec4<f32>,
    m1: vec4<f32>,
    m2: vec4<f32>,
    m3: vec4<f32>,
    inst_color: vec4<f32>,
    inst_emissive: vec3<f32>,
    material_idx: u32,
) -> VertexOutput {
    let model_matrix = mat4x4<f32>(m0, m1, m2, m3);
    var out: VertexOutput;
    let world_p = model_matrix * vec4<f32>(model.position, 1.0);
    out.clip_position = camera.view_proj * world_p;
    out.color = vec4<f32>(inst_color.rgb * model.color, inst_color.a);
    out.world_pos = world_p.xyz;

    // Co-factor matrix preserves true outward normals under non-uniform or negative scaling.
    let c0 = model_matrix[0].xyz;
    let c1 = model_matrix[1].xyz;
    let c2 = model_matrix[2].xyz;
    let cross0 = cross(c1, c2);
    let cross1 = cross(c2, c0);
    let cross2 = cross(c0, c1);
    let det = dot(c0, cross0);
    let inv_trans = mat3x3<f32>(cross0, cross1, cross2);
    let handedness_sign = select(1.0, -1.0, det < 0.0);
    let world_n = safe_normalize(handedness_sign * (inv_trans * model.normal), vec3<f32>(0.0, 1.0, 0.0));
    out.world_normal = world_n;

    let world_t_raw = mat3x3<f32>(c0, c1, c2) * model.tangent.xyz;
    let world_t = safe_normalize(world_t_raw, fallback_tangent_from_normal(world_n));
    let t_sign = select(-1.0, 1.0, model.tangent.w >= 0.0) * handedness_sign;
    out.world_tangent = vec4<f32>(world_t, t_sign);

    out.uv = model.uv;
    out.uv1 = model.uv1;
    out.emissive = max(inst_emissive, vec3<f32>(0.0));
    out.material_idx = material_idx;
    out.handedness_sign = handedness_sign;
    return out;
}

@vertex
fn vs_main(
    model: VertexInput,
    instance: InstanceInput,
    mat_in: InstanceMaterialInput,
) -> VertexOutput {
    return build_pbr_vertex_output(
        model,
        instance.model_matrix_0,
        instance.model_matrix_1,
        instance.model_matrix_2,
        instance.model_matrix_3,
        instance.color,
        instance.emissive.rgb,
        mat_in.material_idx,
    );
}

@vertex
fn vs_main_indirect(
    model: VertexInput,
    @builtin(instance_index) instance_idx: u32,
) -> VertexOutput {
    if instance_idx >= arrayLength(&visible_ids) {
        var degenerate: VertexOutput;
        degenerate.clip_position = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        degenerate.handedness_sign = 1.0;
        return degenerate;
    }
    let slot = visible_ids[instance_idx];
    if slot >= arrayLength(&gpu_instances) || slot >= arrayLength(&gpu_metas) {
        var degenerate: VertexOutput;
        degenerate.clip_position = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        degenerate.handedness_sign = 1.0;
        return degenerate;
    }
    let inst = gpu_instances[slot];
    let inst_meta = gpu_metas[slot];
    return build_pbr_vertex_output(
        model,
        inst.model_matrix_0,
        inst.model_matrix_1,
        inst.model_matrix_2,
        inst.model_matrix_3,
        inst.color,
        inst.emissive.rgb,
        inst_meta.material_id,
    );
}
