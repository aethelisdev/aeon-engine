// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Built-in Unlit and Lit ribbon vertex/fragment entry points.
// Requires line_common.wgsl plus either line_depth_single.wgsl or line_depth_msaa.wgsl.
//
// Vertex layout contract:
// - Stream 0 (LineVertex, 32 B): @location(0..=3)
// - Stream 1 (LineLightingVertex, 16 B, Lit only): @location(4..=5)
//   Basis convention: ae_line writes tangent.w = 1.0 where side = T x N = -bitangent,
//   so bitangent = cross(N, T) * tangent.w restores the exact right-handed TBN frame.

struct LineVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) sdf_edge_packed: vec2<f32>,
}

struct LineLightingInput {
    @location(4) normal: vec4<f32>,
    @location(5) tangent: vec4<f32>,
}

struct LineUnlitOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) sdf_edge: vec2<f32>,
}

struct LineLitOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) sdf_edge: vec2<f32>,
    @location(3) world_pos: vec3<f32>,
    @location(4) world_normal: vec3<f32>,
    @location(5) world_tangent: vec4<f32>,
}

@vertex
fn vs_unlit(v: LineVertexInput) -> LineUnlitOutput {
    var out: LineUnlitOutput;
    out.clip_position = camera.view_proj * vec4<f32>(v.position, 1.0);
    out.color = v.color;
    out.uv = v.uv;
    out.sdf_edge = v.sdf_edge_packed * LINE_SDF_PACK_SCALE;
    return out;
}

@fragment
fn fs_unlit(in: LineUnlitOutput) -> @location(0) vec4<f32> {
    let scrolled_uv = line_scrolled_uv(in.uv);
    let edge_alpha = line_sdf_edge_alpha(in.sdf_edge);
    let base_sample = textureSample(line_texture, line_sampler, scrolled_uv);

    if line_u.pass_flags.y > 0.5 && (base_sample.a * in.color.a * edge_alpha) < line_u.mode_flags.x {
        discard;
    }

    let depth_alpha = line_depth_fade_factor(in.clip_position);
    let base_rgb = base_sample.rgb * in.color.rgb;
    return line_compose_color(base_rgb, base_sample.a, in.color.a, edge_alpha, depth_alpha);
}

@vertex
fn vs_lit(v: LineVertexInput, l: LineLightingInput) -> LineLitOutput {
    var out: LineLitOutput;
    out.clip_position = camera.view_proj * vec4<f32>(v.position, 1.0);
    out.color = v.color;
    out.uv = v.uv;
    out.sdf_edge = v.sdf_edge_packed * LINE_SDF_PACK_SCALE;
    out.world_pos = v.position;
    out.world_normal = line_safe_normalize(l.normal.xyz, vec3<f32>(0.0, 0.0, 1.0));
    let t_dir = line_safe_normalize(l.tangent.xyz, vec3<f32>(1.0, 0.0, 0.0));
    out.world_tangent = vec4<f32>(t_dir, select(-1.0, 1.0, l.tangent.w >= 0.0));
    return out;
}

fn line_d_ggx(n_dot_h: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let f = (n_dot_h * a2 - n_dot_h) * n_dot_h + 1.0;
    return a2 / max(LINE_PI * f * f, 1e-7);
}

fn line_fresnel_schlick(cos_theta: f32, f0: vec3<f32>) -> vec3<f32> {
    return f0 + (vec3<f32>(1.0) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn line_eval_direct_light(
    n: vec3<f32>,
    v: vec3<f32>,
    l: vec3<f32>,
    radiance: vec3<f32>,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    f0: vec3<f32>,
) -> vec3<f32> {
    let n_dot_l = max(dot(n, l), 0.0);
    if n_dot_l <= 0.0 {
        return vec3<f32>(0.0);
    }
    let h = line_safe_normalize(v + l, n);
    let n_dot_h = max(dot(n, h), 0.0);
    let h_dot_v = max(dot(h, v), 0.0);
    let n_dot_v = max(dot(n, v), 1e-4);
    let alpha = roughness * roughness;
    let f = line_fresnel_schlick(h_dot_v, f0);
    let kd = (vec3<f32>(1.0) - f) * (1.0 - metallic);
    let diffuse = kd * (albedo / LINE_PI);
    let spec_vis = 0.25 / max(n_dot_l * n_dot_v + 0.05, 0.05);
    let specular = f * line_d_ggx(n_dot_h, alpha) * spec_vis;
    return (diffuse + specular) * n_dot_l * radiance;
}

fn line_sample_csm_shadow(world_pos: vec3<f32>, n: vec3<f32>) -> f32 {
    if line_u.mode_flags.w <= 0.5 || light_space.shadow_enabled == 0u || light_space.cascade_count == 0u {
        return 1.0;
    }
    let cam_dist = distance(world_pos, camera.camera_pos.xyz);
    let count = i32(light_space.cascade_count);
    var cascade_idx: i32 = count - 1;
    if count > 0 && cam_dist < light_space.cascade_splits.x {
        cascade_idx = 0;
    } else if count > 1 && cam_dist < light_space.cascade_splits.y {
        cascade_idx = 1;
    } else if count > 2 && cam_dist < light_space.cascade_splits.z {
        cascade_idx = 2;
    }
    let light_dir = line_safe_normalize(light.direction, vec3<f32>(0.0, 1.0, 0.0));
    let ndl = max(dot(n, light_dir), 0.0);
    let bias = max(light_space.shadow_bias * (1.0 - ndl), light_space.shadow_bias * 0.25);
    let clip = light_space.matrices[cascade_idx] * vec4<f32>(world_pos, 1.0);
    let ndc = clip.xyz / max(abs(clip.w), 1e-6);
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }
    return textureSampleCompareLevel(
        shadow_map,
        shadow_sampler,
        uv,
        cascade_idx,
        ndc.z - bias,
    );
}

@fragment
fn fs_lit(in: LineLitOutput, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let scrolled_uv = line_scrolled_uv(in.uv);
    let edge_alpha = line_sdf_edge_alpha(in.sdf_edge);
    let base_sample = textureSample(line_texture, line_sampler, scrolled_uv);
    let normal_sample = textureSample(t_normal, line_sampler, scrolled_uv).xyz * 2.0 - vec3<f32>(1.0);
    let mr_sample = textureSample(t_metallic_roughness, line_sampler, scrolled_uv);
    let emissive_sample = textureSample(t_emissive, line_sampler, scrolled_uv).rgb;
    let ao_sample = textureSample(t_ao, line_sampler, scrolled_uv).r;

    if line_u.pass_flags.y > 0.5 && (base_sample.a * in.color.a * edge_alpha) < line_u.mode_flags.x {
        discard;
    }

    let depth_alpha = line_depth_fade_factor(in.clip_position);
    let has_mat = line_u.pass_flags.z > 0.5;
    let mat_mask = material.flags.y;
    let flip = select(-1.0, 1.0, is_front);
    let geom_n = line_safe_normalize(in.world_normal * flip, vec3<f32>(0.0, 0.0, 1.0));
    let geom_t = line_safe_normalize(in.world_tangent.xyz, vec3<f32>(1.0, 0.0, 0.0));
    let geom_b = cross(geom_n, geom_t) * (in.world_tangent.w * flip);

    var n = geom_n;
    if has_mat && (mat_mask & LINE_TEX_NORMAL) != 0u {
        let n_scale = max(material.surface_params.x, 0.0);
        let n_ts = line_safe_normalize(
            vec3<f32>(normal_sample.xy * n_scale, max(normal_sample.z, 1e-4)),
            vec3<f32>(0.0, 0.0, 1.0),
        );
        n = line_safe_normalize(geom_t * n_ts.x + geom_b * n_ts.y + geom_n * n_ts.z, geom_n);
    }

    let albedo_factor = select(vec3<f32>(1.0), material.base_color_factor.rgb, has_mat);
    let albedo = max(base_sample.rgb * in.color.rgb * albedo_factor, vec3<f32>(0.0));
    let metallic_base = select(0.0, material.pbr_params.x, has_mat);
    let roughness_base = select(0.55, material.pbr_params.y, has_mat);
    let metallic = clamp(
        select(metallic_base, metallic_base * mr_sample.b, has_mat && (mat_mask & LINE_TEX_METALLIC_ROUGHNESS) != 0u),
        0.0,
        1.0,
    );
    let roughness = clamp(
        select(roughness_base, roughness_base * mr_sample.g, has_mat && (mat_mask & LINE_TEX_METALLIC_ROUGHNESS) != 0u),
        0.04,
        1.0,
    );
    let ao_strength = select(0.0, clamp(material.pbr_params.w, 0.0, 1.0), has_mat);
    let ao_tex = select(1.0, ao_sample, has_mat && (mat_mask & LINE_TEX_AO) != 0u);
    let ao = mix(1.0, ao_tex, ao_strength);
    let reflectance = select(0.5, clamp(material.pbr_params.z, 0.0, 1.0), has_mat);
    let f0 = mix(vec3<f32>(0.16 * reflectance * reflectance), albedo, metallic);

    let v = line_safe_normalize(camera.camera_pos.xyz - in.world_pos, vec3<f32>(0.0, 0.0, 1.0));
    let sun_dir = line_safe_normalize(light.direction, vec3<f32>(0.0, 1.0, 0.0));
    let shadow = line_sample_csm_shadow(in.world_pos, n);
    var lit_rgb = line_eval_direct_light(n, v, sun_dir, light.color * shadow, albedo, metallic, roughness, f0);

    let active_points = min(light.point_light_count, 8u);
    for (var idx: u32 = 0u; idx < active_points; idx = idx + 1u) {
        let pl = light.point_lights[idx];
        let to_l = pl.position_range.xyz - in.world_pos;
        let dist_sq = dot(to_l, to_l);
        let range = max(pl.position_range.w, 1e-4);
        let atten = clamp(1.0 - dist_sq / (range * range), 0.0, 1.0);
        let rad = pl.color_intensity.rgb * (pl.color_intensity.w * atten * atten / max(dist_sq, 0.05));
        let l_dir = line_safe_normalize(to_l, n);
        lit_rgb += line_eval_direct_light(n, v, l_dir, rad, albedo, metallic, roughness, f0);
    }

    let irr = textureSampleLevel(ibl_irradiance, ibl_sampler, n, 0.0).rgb;
    let ambient_src = max(irr * pbr_config.ibl_intensity, light.ambient_color);
    let diffuse_ambient = (1.0 - metallic) * albedo * ambient_src * ao;
    let em_tex = select(vec3<f32>(1.0), emissive_sample, has_mat && (mat_mask & LINE_TEX_EMISSIVE) != 0u);
    let mat_emissive = select(
        vec3<f32>(0.0),
        em_tex * material.emissive_factor_intensity.rgb * material.emissive_factor_intensity.w,
        has_mat,
    );
    let shaded_rgb = lit_rgb + diffuse_ambient + mat_emissive;
    return line_compose_color(shaded_rgb, base_sample.a, in.color.a, edge_alpha, depth_alpha);
}
