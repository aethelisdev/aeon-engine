// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Stage 5 single-sample Z-Prepass shader: writes 1x Depth32Float + Rgba16Float (Octahedral Normal.xy, Roughness.z, 1.0)
// strictly for Opaque and Mask (cutout) geometry so AlphaMode::Blend surfaces do not occlude GTAO/SSR.

const TIER_HIGH: u32 = 1u;
const TIER_MEDIUM: u32 = 2u;

const FEATURE_NORMAL_MAPPING: u32 = 2u;
const FEATURE_DETAIL_MAPS: u32 = 64u;
const FEATURE_SPECULAR_AA: u32 = 512u;

const TEX_ALBEDO: u32 = 1u;
const TEX_NORMAL: u32 = 2u;
const TEX_METALLIC_ROUGHNESS: u32 = 4u;
const TEX_DETAIL_NORMAL: u32 = 64u;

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
    pbr_params: vec4<f32>,
    surface_params: vec4<f32>,
    uv_tiling_offset: vec4<f32>,
    detail_params: vec4<f32>,
    flags: vec4<u32>,
}

struct PrepassGpuInstance {
    model_matrix_0: vec4<f32>,
    model_matrix_1: vec4<f32>,
    model_matrix_2: vec4<f32>,
    model_matrix_3: vec4<f32>,
    color: vec4<f32>,
    emissive: vec4<f32>,
}

struct PrepassGpuInstanceMeta {
    bounding_sphere: vec4<f32>,
    material_id: u32,
    probe_id: u32,
    mesh_id: u32,
    flags: u32,
}

@group(0) @binding(0) var<uniform> camera: CameraUniform;
@group(0) @binding(1) var<uniform> pbr_config: PbrGlobalConfig;
@group(0) @binding(2) var<storage, read> material_palette: array<PbrMaterialUniform>;
@group(0) @binding(3) var<storage, read> gpu_instances: array<PrepassGpuInstance>;
@group(0) @binding(4) var<storage, read> gpu_metas: array<PrepassGpuInstanceMeta>;
@group(0) @binding(5) var<storage, read> visible_ids: array<u32>;

@group(1) @binding(0) var<uniform> material: PbrMaterialUniform;
@group(1) @binding(1) var t_albedo: texture_2d<f32>;
@group(1) @binding(2) var t_normal: texture_2d<f32>;
@group(1) @binding(3) var t_metallic_roughness: texture_2d<f32>;
@group(1) @binding(7) var t_detail_normal: texture_2d<f32>;
@group(1) @binding(8) var s_material: sampler;

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) instance_alpha: f32,
    @location(1) world_normal: vec3<f32>,
    @location(2) world_tangent: vec4<f32>,
    @location(3) uv: vec2<f32>,
    @location(4) uv1: vec2<f32>,
    @location(5) @interpolate(flat) material_idx: u32,
    @location(6) @interpolate(flat) handedness_sign: f32,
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

fn blend_rnm_normals(n_base: vec3<f32>, n_detail: vec3<f32>) -> vec3<f32> {
    let t = safe_normalize(n_base, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(0.0, 0.0, 1.0);
    let u = safe_normalize(n_detail, vec3<f32>(0.0, 0.0, 1.0)) * vec3<f32>(-1.0, -1.0, 1.0);
    return safe_normalize(t * dot(t, u) - u * t.z, vec3<f32>(0.0, 0.0, 1.0));
}

fn oct_sign_not_zero(v: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(select(-1.0, 1.0, v.x >= 0.0), select(-1.0, 1.0, v.y >= 0.0));
}

fn oct_encode(n: vec3<f32>) -> vec2<f32> {
    let l1 = abs(n.x) + abs(n.y) + abs(n.z);
    var p = n.xy / max(l1, 1e-6);
    if n.z < 0.0 {
        p = (1.0 - abs(p.yx)) * oct_sign_not_zero(p);
    }
    return p;
}

fn resolve_prepass_material(material_idx: u32) -> PbrMaterialUniform {
    if material_idx != 0u && material_idx < arrayLength(&material_palette) {
        return material_palette[material_idx];
    }
    return material;
}

fn build_prepass_vertex_output(
    model: VertexInput,
    m0: vec4<f32>,
    m1: vec4<f32>,
    m2: vec4<f32>,
    m3: vec4<f32>,
    inst_alpha: f32,
    material_idx: u32,
) -> VertexOutput {
    let model_matrix = mat4x4<f32>(m0, m1, m2, m3);
    var out: VertexOutput;
    let world_p = model_matrix * vec4<f32>(model.position, 1.0);
    out.clip_position = camera.view_proj * world_p;
    out.instance_alpha = inst_alpha;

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
    out.material_idx = material_idx;
    out.handedness_sign = handedness_sign;
    return out;
}

@vertex
fn vs_prepass(
    model: VertexInput,
    instance: InstanceInput,
    mat_in: InstanceMaterialInput,
) -> VertexOutput {
    return build_prepass_vertex_output(
        model,
        instance.model_matrix_0,
        instance.model_matrix_1,
        instance.model_matrix_2,
        instance.model_matrix_3,
        instance.color.a,
        mat_in.material_idx,
    );
}

@vertex
fn vs_prepass_indirect(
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
    return build_prepass_vertex_output(
        model,
        inst.model_matrix_0,
        inst.model_matrix_1,
        inst.model_matrix_2,
        inst.model_matrix_3,
        inst.color.a,
        inst_meta.material_id,
    );
}

struct PrepassSamples {
    alpha: f32,
    normal_ts: vec3<f32>,
    detail_normal_ts: vec3<f32>,
    roughness_tex: f32,
    normal_variance: f32,
}

fn eval_prepass_uv(
    uv0: vec2<f32>,
    uv1: vec2<f32>,
    channel_bit: u32,
    mat: PbrMaterialUniform,
) -> vec2<f32> {
    let raw_uv = select(uv0, uv1, (mat.flags.w & channel_bit) != 0u);
    return raw_uv * mat.uv_tiling_offset.xy + mat.uv_tiling_offset.zw;
}

fn sample_prepass_maps(
    uv0: vec2<f32>,
    uv1: vec2<f32>,
    world_normal: vec3<f32>,
    inst_alpha: f32,
    mat: PbrMaterialUniform,
) -> PrepassSamples {
    let uv_albedo = eval_prepass_uv(uv0, uv1, TEX_ALBEDO, mat);
    let uv_normal = eval_prepass_uv(uv0, uv1, TEX_NORMAL, mat);
    let uv_mr = eval_prepass_uv(uv0, uv1, TEX_METALLIC_ROUGHNESS, mat);
    let detail_uv = uv_albedo * max(mat.detail_params.y, 0.01);
    let dndu = dpdx(world_normal);
    let dndv = dpdy(world_normal);

    var s: PrepassSamples;
    s.alpha = inst_alpha * mat.base_color_factor.a * textureSample(t_albedo, s_material, uv_albedo).a;
    s.normal_ts = textureSample(t_normal, s_material, uv_normal).xyz * 2.0 - vec3<f32>(1.0);
    s.detail_normal_ts = textureSample(t_detail_normal, s_material, detail_uv).xyz * 2.0 - vec3<f32>(1.0);
    s.roughness_tex = textureSample(t_metallic_roughness, s_material, uv_mr).g;
    s.normal_variance = 0.25 * (dot(dndu, dndu) + dot(dndv, dndv));
    return s;
}

fn encode_prepass_output(
    in: VertexOutput,
    s: PrepassSamples,
    mat: PbrMaterialUniform,
    front_facing: bool,
) -> vec4<f32> {
    let is_geometric_front = select(!front_facing, front_facing, in.handedness_sign >= 0.0);
    let flip = select(1.0, -1.0, !is_geometric_front && mat.flags.z != 0u);
    let geom_n = safe_normalize(in.world_normal * flip, vec3<f32>(0.0, 1.0, 0.0));
    let t_raw = in.world_tangent.xyz - geom_n * dot(geom_n, in.world_tangent.xyz);
    let geom_t = safe_normalize(t_raw, fallback_tangent_from_normal(geom_n));
    let geom_b = cross(geom_n, geom_t) * (in.world_tangent.w * flip);

    var shading_n = geom_n;
    let use_normal_map = has_feature(FEATURE_NORMAL_MAPPING) && pbr_config.quality_tier <= TIER_MEDIUM;
    let has_base_normal = (mat.flags.y & TEX_NORMAL) != 0u;
    let use_detail = has_feature(FEATURE_DETAIL_MAPS) && pbr_config.quality_tier <= TIER_HIGH;
    let has_detail_normal = (mat.flags.y & TEX_DETAIL_NORMAL) != 0u && mat.detail_params.z > 0.001;

    if use_normal_map && (has_base_normal || (use_detail && has_detail_normal)) {
        var n_ts = vec3<f32>(0.0, 0.0, 1.0);
        if has_base_normal {
            let n_scale = clamp(mat.surface_params.x, 0.0, 4.0);
            n_ts = safe_normalize(
                vec3<f32>(s.normal_ts.xy * n_scale, max(s.normal_ts.z, 1e-4)),
                vec3<f32>(0.0, 0.0, 1.0),
            );
        }
        if use_detail && has_detail_normal {
            let d_scale = clamp(mat.detail_params.z, 0.0, 2.0);
            let d_ts = safe_normalize(
                vec3<f32>(s.detail_normal_ts.xy * d_scale, max(s.detail_normal_ts.z, 1e-4)),
                vec3<f32>(0.0, 0.0, 1.0),
            );
            n_ts = blend_rnm_normals(n_ts, d_ts);
        }
        shading_n = safe_normalize(geom_t * n_ts.x + geom_b * n_ts.y + geom_n * n_ts.z, geom_n);
    }

    let has_mr_tex = (mat.flags.y & TEX_METALLIC_ROUGHNESS) != 0u;
    var roughness = clamp(select(mat.pbr_params.y, mat.pbr_params.y * s.roughness_tex, has_mr_tex), 0.04, 1.0);
    if has_feature(FEATURE_SPECULAR_AA) && pbr_config.quality_tier <= TIER_MEDIUM {
        let kernel_r2 = min(2.0 * s.normal_variance, 0.18);
        let alpha = roughness * roughness;
        let filtered_alpha = sqrt(clamp(alpha * alpha + kernel_r2, 2.56e-6, 1.0));
        roughness = clamp(sqrt(filtered_alpha), 0.04, 1.0);
    }

    return vec4<f32>(oct_encode(shading_n), roughness, 1.0);
}

@fragment
fn fs_prepass_opaque(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let mat = resolve_prepass_material(in.material_idx);
    let s = sample_prepass_maps(in.uv, in.uv1, in.world_normal, in.instance_alpha, mat);
    return encode_prepass_output(in, s, mat, front_facing);
}

@fragment
fn fs_prepass_cutout(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let mat = resolve_prepass_material(in.material_idx);
    let s = sample_prepass_maps(in.uv, in.uv1, in.world_normal, in.instance_alpha, mat);
    let cutoff = max(mat.surface_params.y, 0.01);
    if s.alpha < cutoff {
        discard;
    }
    return encode_prepass_output(in, s, mat, front_facing);
}
