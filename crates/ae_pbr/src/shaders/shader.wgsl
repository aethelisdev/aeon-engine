// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(6) normal: vec3<f32>,
    @location(8) uv: vec2<f32>,
    @location(10) tangent: vec4<f32>,
}

struct InstanceInput {
    @location(2) model_matrix_0: vec4<f32>,
    @location(3) model_matrix_1: vec4<f32>,
    @location(4) model_matrix_2: vec4<f32>,
    @location(5) model_matrix_3: vec4<f32>,
    @location(7) color: vec4<f32>,
    @location(9) emissive: vec4<f32>,
}

struct PointLight {
    position_range: vec4<f32>,
    color_intensity: vec4<f32>,
}

struct Light {
    direction: vec3<f32>, // A normalized vector pointing TOWARDS the sun source
    grid_scale: f32,
    color: vec3<f32>,
    point_light_count: u32,
    ambient_color: vec3<f32>,
    _padding3: u32,
    fog_params: vec4<f32>,
    point_lights: array<PointLight, 8>,
}

struct ReflectionProbeUniform {
    center_radius: vec4<f32>,
    box_min_enabled: vec4<f32>,
    box_max_intensity: vec4<f32>,
    params: vec4<f32>,
}

@group(1) @binding(0)
var<uniform> light: Light;
@group(1) @binding(1) var ibl_irradiance: texture_cube<f32>;
@group(1) @binding(2) var ibl_prefiltered: texture_cube<f32>;
@group(1) @binding(3) var ibl_brdf_lut: texture_2d<f32>;
@group(1) @binding(4) var ibl_sampler: sampler;
@group(1) @binding(5) var gtao_texture: texture_2d<f32>;
@group(1) @binding(6) var ssr_texture: texture_2d<f32>;
@group(1) @binding(7) var screen_sampler: sampler;
@group(1) @binding(8)
var<uniform> probe_box: ReflectionProbeUniform;

struct CameraUniform {
    view_proj: mat4x4<f32>,
    view_inv: mat4x4<f32>,   // Must declare to keep correct memory layout
    proj_inv: mat4x4<f32>,   // Must declare to keep correct memory layout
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

@group(0) @binding(0)
var<uniform> camera: CameraUniform;
@group(0) @binding(1)
var<uniform> pbr_config: PbrGlobalConfig;

// --- Shadow Map ---
struct LightSpaceUniform {
    matrices: array<mat4x4<f32>, 4>,
    cascade_splits: vec4<f32>,
    shadow_bias: f32,
    pcf_radius: i32,
    shadow_enabled: u32,
    cascade_count: u32,
}

@group(2) @binding(0) var shadow_map: texture_depth_2d_array;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;
@group(2) @binding(2) var<uniform> light_space: LightSpaceUniform;

// --- 3D PBR Material (@group(3)) ---
struct PbrMaterialUniform {
    base_color_factor: vec4<f32>,
    emissive_factor_intensity: vec4<f32>,
    pbr_params: vec4<f32>,      // x: metallic, y: roughness, z: reflectance, w: ao_strength
    surface_params: vec4<f32>,  // x: normal_scale, y: alpha_cutoff, z: clear_coat, w: clear_coat_roughness
    uv_tiling_offset: vec4<f32>,
    detail_params: vec4<f32>,   // x: anisotropy, y: detail_uv_scale, z: detail_normal_strength, w: reserved
    flags: vec4<u32>,           // x: shading_model, y: texture_mask, z: double_sided, w: reserved
}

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
    @location(3) frag_pos_light_space: vec4<f32>,
    @location(4) uv: vec2<f32>,
    @location(5) emissive: vec3<f32>,
}

@vertex
fn vs_main(model: VertexInput, instance: InstanceInput) -> VertexOutput {
    let model_matrix = mat4x4<f32>(
        instance.model_matrix_0,
        instance.model_matrix_1,
        instance.model_matrix_2,
        instance.model_matrix_3,
    );
    var out: VertexOutput;
    let world_p = model_matrix * vec4<f32>(model.position, 1.0);
    out.clip_position = camera.view_proj * world_p;
    out.color = instance.color;
    out.world_pos = world_p.xyz;
    // Normal transform via adjugate matrix with sign(det) correction for true outward normals
    let c0 = model_matrix[0].xyz;
    let c1 = model_matrix[1].xyz;
    let c2 = model_matrix[2].xyz;
    let cross0 = cross(c1, c2);
    let cross1 = cross(c2, c0);
    let cross2 = cross(c0, c1);
    let det = dot(c0, cross0);
    let inv_trans = mat3x3<f32>(cross0, cross1, cross2);
    out.world_normal = normalize(sign(det) * (inv_trans * model.normal));
    out.uv = model.uv;
    out.emissive = max(instance.emissive.rgb, vec3<f32>(0.0));
    return out;
}

// PCF shadow sampling
fn sample_shadow_pcf(world_pos: vec3<f32>) -> f32 {
    if light_space.shadow_enabled == 0u {
        return 1.0;
    }

    let cam_dist = distance(world_pos, camera.camera_pos.xyz);
    var cascade_idx: i32 = 3;
    let count = i32(light_space.cascade_count);
    if count > 0 && cam_dist < light_space.cascade_splits.x {
        cascade_idx = 0;
    } else if count > 1 && cam_dist < light_space.cascade_splits.y {
        cascade_idx = 1;
    } else if count > 2 && cam_dist < light_space.cascade_splits.z {
        cascade_idx = 2;
    } else if count <= 1 {
        cascade_idx = 0;
    } else if count == 2 {
        cascade_idx = 1;
    } else if count == 3 {
        cascade_idx = 2;
    }

    if cascade_idx >= 3 && cam_dist > light_space.cascade_splits.w {
        return 1.0;
    }

    let light_space_pos = light_space.matrices[cascade_idx] * vec4<f32>(world_pos, 1.0);
    let proj_coords = light_space_pos.xyz / light_space_pos.w;

    let uv_x = proj_coords.x * 0.5 + 0.5;
    let uv_y = proj_coords.y * -0.5 + 0.5;
    let current_depth = proj_coords.z;

    if uv_x < 0.0 || uv_x > 1.0 || uv_y < 0.0 || uv_y > 1.0 || current_depth > 1.0 || current_depth < 0.0 {
        return 1.0;
    }

    let cascade_bias_mult = array<f32, 4>(1.0, 2.0, 4.0, 8.0);
    let bias = light_space.shadow_bias * cascade_bias_mult[cascade_idx];
    let dim = vec2<f32>(textureDimensions(shadow_map));
    let texel_size = 1.0 / dim;
    let r = light_space.pcf_radius;
    var shadow_sum = 0.0;
    var sample_count = 0.0;

    for (var x: i32 = -r; x <= r; x = x + 1) {
        for (var y: i32 = -r; y <= r; y = y + 1) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel_size;
            shadow_sum += textureSampleCompare(
                shadow_map,
                shadow_sampler,
                vec2<f32>(uv_x, uv_y) + offset,
                cascade_idx,
                current_depth - bias
            );
            sample_count += 1.0;
        }
    }

    return shadow_sum / sample_count;
}

fn evaluate_point_lights(world_pos: vec3<f32>, normal: vec3<f32>) -> vec3<f32> {
    var total = vec3<f32>(0.0);
    let active_count = min(light.point_light_count, 8u);
    for (var idx: u32 = 0u; idx < active_count; idx = idx + 1u) {
        let pl = light.point_lights[idx];
        let to_light = pl.position_range.xyz - world_pos;
        let dist_sq = dot(to_light, to_light);
        let range = max(pl.position_range.w, 0.001);
        let range_sq = range * range;
        if dist_sq < range_sq {
            let dist = sqrt(max(dist_sq, 1e-6));
            let l_dir = to_light / dist;
            let n_dot_l = max(dot(normal, l_dir), 0.0);
            let ratio_sq = dist_sq / range_sq;
            let smooth_window = max(1.0 - ratio_sq * ratio_sq, 0.0);
            let atten = (smooth_window * smooth_window) / (1.0 + dist_sq);
            total += pl.color_intensity.rgb * (pl.color_intensity.w * n_dot_l * atten);
        }
    }
    return total;
}

fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    let one_minus_r = max(vec3<f32>(1.0 - roughness), f0);
    return f0 + (one_minus_r - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn parallax_correct_reflection(world_pos: vec3<f32>, refl: vec3<f32>) -> vec3<f32> {
    if probe_box.box_min_enabled.w < 0.5 || probe_box.params.x < 0.5 {
        return refl;
    }
    let sx = select(refl.x, select(1e-5, -1e-5, refl.x < 0.0), abs(refl.x) < 1e-5);
    let sy = select(refl.y, select(1e-5, -1e-5, refl.y < 0.0), abs(refl.y) < 1e-5);
    let sz = select(refl.z, select(1e-5, -1e-5, refl.z < 0.0), abs(refl.z) < 1e-5);
    let inv_r = 1.0 / vec3<f32>(sx, sy, sz);
    let t1 = (probe_box.box_max_intensity.xyz - world_pos) * inv_r;
    let t2 = (probe_box.box_min_enabled.xyz - world_pos) * inv_r;
    let tmax = max(t1, t2);
    let t_hit = min(min(tmax.x, tmax.y), tmax.z);
    let hit_pos = world_pos + refl * t_hit;
    let delta = hit_pos - probe_box.center_radius.xyz;
    let len_sq = dot(delta, delta);
    if len_sq < 1e-8 {
        return refl;
    }
    return delta * inverseSqrt(len_sq);
}

fn shade_pbr_surface(in: VertexOutput, uv: vec2<f32>, albedo: vec3<f32>, surface_emissive: vec3<f32>) -> vec3<f32> {
    if material.flags.x == 1u {
        return albedo + surface_emissive;
    }

    let normal = normalize(in.world_normal);
    let view_dir = normalize(camera.camera_pos.xyz - in.world_pos);
    let n_dot_v = max(dot(normal, view_dir), 1e-4);
    let light_dir = normalize(light.direction);
    let diff = max(dot(normal, light_dir), 0.0);
    let shadow = sample_shadow_pcf(in.world_pos);

    let metallic = clamp(material.pbr_params.x, 0.0, 1.0);
    let roughness = clamp(material.pbr_params.y, 0.04, 1.0);
    let reflectance = clamp(material.pbr_params.z, 0.0, 1.0);
    let ao_strength = clamp(material.pbr_params.w, 0.0, 1.0);
    let dielectric_f0 = vec3<f32>(0.16 * reflectance * reflectance);
    let f0 = mix(dielectric_f0, albedo, metallic);

    var indirect_fill: vec3<f32>;
    if (pbr_config.feature_flags & 1u) != 0u && pbr_config.ibl_intensity > 0.0 {
        let f_ibl = fresnel_schlick_roughness(n_dot_v, f0, roughness);
        let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
        let irradiance = max(textureSampleLevel(ibl_irradiance, ibl_sampler, normal, 0.0).rgb, vec3<f32>(0.0));

        let r_dir = parallax_correct_reflection(in.world_pos, reflect(-view_dir, normal));
        let mip_lod = roughness * pbr_config.max_reflection_mip;
        let prefiltered = max(textureSampleLevel(ibl_prefiltered, ibl_sampler, r_dir, mip_lod).rgb, vec3<f32>(0.0));
        let brdf = textureSampleLevel(ibl_brdf_lut, ibl_sampler, vec2<f32>(n_dot_v, roughness), 0.0).rg;

        let indirect_diffuse = kd_ibl * irradiance * albedo;
        let indirect_specular = prefiltered * (f0 * brdf.x + brdf.y);
        let ao_sample = textureSample(t_ao, s_material, uv).r;
        let ao = mix(1.0, ao_sample, ao_strength);
        let probe_gain = probe_box.box_max_intensity.w * pbr_config.ibl_intensity;
        indirect_fill = (indirect_diffuse + indirect_specular) * (ao * probe_gain);
    } else {
        indirect_fill = light.ambient_color * albedo * (1.0 - metallic);
    }

    let direct_sun = light.color * (diff * shadow);
    let point_fill = evaluate_point_lights(in.world_pos, normal);
    let direct_diffuse_scale = 1.0 - metallic * 0.5;
    var color_out = indirect_fill + (direct_sun + point_fill) * albedo * direct_diffuse_scale + surface_emissive;

    let fog_distance = light.fog_params.w;
    if fog_distance > 50.0 {
        let dist = distance(in.world_pos, camera.camera_pos.xyz);
        let fog_factor = clamp((dist - 50.0) / (fog_distance - 50.0), 0.0, 1.0);
        color_out = mix(color_out, light.fog_params.xyz, fog_factor);
    }

    return color_out;
}

fn eval_surface_uv(uv: vec2<f32>) -> vec2<f32> {
    return uv * material.uv_tiling_offset.xy + material.uv_tiling_offset.zw;
}

fn sample_surface_emissive(uv: vec2<f32>, instance_emissive: vec3<f32>) -> vec3<f32> {
    let sampled = textureSample(t_emissive, s_material, uv).rgb;
    let has_emissive_tex = (material.flags.y & 16u) != 0u;
    let tex_term = select(vec3<f32>(1.0), sampled, has_emissive_tex);
    let mat_emissive = tex_term * material.emissive_factor_intensity.rgb * material.emissive_factor_intensity.w;
    return instance_emissive + mat_emissive;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = eval_surface_uv(in.uv);
    let tex_color = textureSample(t_albedo, s_material, uv);
    let albedo = in.color.rgb * material.base_color_factor.rgb * tex_color.rgb;
    let emissive = sample_surface_emissive(uv, in.emissive);
    let alpha = in.color.a * material.base_color_factor.a;
    return vec4<f32>(shade_pbr_surface(in, uv, albedo, emissive), alpha);
}

@fragment
fn fs_cutout(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = eval_surface_uv(in.uv);
    let tex_color = textureSample(t_albedo, s_material, uv);
    let alpha = in.color.a * material.base_color_factor.a * tex_color.a;
    let cutoff = max(material.surface_params.y, 0.01);
    if alpha < cutoff {
        discard;
    }
    let albedo = in.color.rgb * material.base_color_factor.rgb * tex_color.rgb;
    let emissive = sample_surface_emissive(uv, in.emissive);
    return vec4<f32>(shade_pbr_surface(in, uv, albedo, emissive), 1.0);
}

@fragment
fn fs_transparent(in: VertexOutput) -> @location(0) vec4<f32> {
    let uv = eval_surface_uv(in.uv);
    let tex_color = textureSample(t_albedo, s_material, uv);
    let alpha = in.color.a * material.base_color_factor.a * tex_color.a;
    if alpha < 0.05 {
        discard;
    }
    let albedo = in.color.rgb * material.base_color_factor.rgb * tex_color.rgb;
    let emissive = sample_surface_emissive(uv, in.emissive);
    return vec4<f32>(shade_pbr_surface(in, uv, albedo, emissive), alpha);
}

@fragment
fn fs_wireframe(in: VertexOutput) -> @location(0) vec4<f32> {
    // Unshaded high-contrast edge tint preserving entity color without bloom overflow
    let wire_accent = vec3<f32>(0.22, 0.84, 0.98);
    let base = mix(in.color.rgb, wire_accent, 0.40);
    let wire_rgb = clamp(max(base, vec3<f32>(0.18, 0.24, 0.28)), vec3<f32>(0.0), vec3<f32>(0.96));
    return vec4<f32>(wire_rgb, 1.0);
}
