// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Built-in Unlit and Lit ribbon vertex/fragment entry points.
// Requires line_common.wgsl plus either line_depth_single.wgsl or line_depth_msaa.wgsl.
//
// Vertex layout contract:
// - Stream 0 (LineVertex, 32 B): @location(0..=3)
// - Stream 1 (LineLightingVertex, 16 B, Lit only): @location(4..=5)
// - UV1 Stream (LineUv1Vertex, 8 B, slot 1 Unlit / slot 2 Lit): @location(6)
//   Basis convention: ae_line writes tangent.w = 1.0 where side = T x N = -bitangent,
//   so bitangent = cross(N, T) * tangent.w restores the exact right-handed TBN frame.

struct LineVertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) sdf_edge: vec2<f32>,
}

struct LineLightingInput {
    @location(4) normal: vec4<f32>,
    @location(5) tangent: vec4<f32>,
}

struct LineUv1Input {
    @location(6) uv1: vec2<f32>,
}

struct LineUnlitOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) sdf_edge: vec2<f32>,
    @location(3) uv1: vec2<f32>,
}

struct LineLitOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) sdf_edge: vec2<f32>,
    @location(3) world_pos: vec3<f32>,
    @location(4) world_normal: vec3<f32>,
    @location(5) world_tangent: vec4<f32>,
    @location(6) uv1: vec2<f32>,
}

@vertex
fn vs_unlit(v: LineVertexInput, u1: LineUv1Input) -> LineUnlitOutput {
    var out: LineUnlitOutput;
    let world_pos = line_u.model_matrix * vec4<f32>(v.position, 1.0);
    out.clip_position = camera.view_proj * world_pos;
    out.color = v.color;
    out.uv = v.uv;
    out.uv1 = u1.uv1;
    out.sdf_edge = v.sdf_edge;
    return out;
}

@fragment
fn fs_unlit(in: LineUnlitOutput) -> @location(0) vec4<f32> {
    let scrolled_uv = line_scrolled_uv(in.uv);
    let sdf_edge_alpha = line_sdf_edge_alpha(in.sdf_edge);
    let edge_alpha = select(
        sdf_edge_alpha,
        1.0,
        line_u.pass_flags.x > 0.5 && line_u.pass_flags.y <= 0.5,
    );
    let t0 = textureSample(line_texture, line_sampler, scrolled_uv);
    let t1 = textureSample(line_uv1_texture, line_uv1_sampler, line_scrolled_uv1(in.uv1));
    // Apply tex_is_premul strictly to line_texture so straight-alpha uv1.texture scales RGB properly.
    let base_rgb_premul = select(t0.rgb * t1.rgb * t1.a, t0.rgb * t1.rgb, line_u.mode_flags.z <= 0.5);
    let base_sample = vec4<f32>(base_rgb_premul, t0.a * t1.a);

    if line_u.pass_flags.y > 0.5
        && (base_sample.a * in.color.a * sdf_edge_alpha) < max(line_u.mode_flags.x, 0.01)
    {
        discard;
    }

    let depth_alpha = line_depth_fade_factor(in.clip_position);
    let base_rgb = base_sample.rgb * in.color.rgb;
    return line_compose_color(base_rgb, base_sample.a, in.color.a, edge_alpha, depth_alpha);
}

@vertex
fn vs_lit(v: LineVertexInput, l: LineLightingInput, u1: LineUv1Input) -> LineLitOutput {
    var out: LineLitOutput;
    let world_pos = (line_u.model_matrix * vec4<f32>(v.position, 1.0)).xyz;
    out.clip_position = camera.view_proj * vec4<f32>(world_pos, 1.0);
    out.color = v.color;
    out.uv = v.uv;
    out.uv1 = u1.uv1;
    out.sdf_edge = v.sdf_edge;
    out.world_pos = world_pos;
    let n_ws = (line_u.normal_matrix * vec4<f32>(l.normal.xyz, 0.0)).xyz;
    let t_ws = (line_u.model_matrix * vec4<f32>(l.tangent.xyz, 0.0)).xyz;
    out.world_normal = line_safe_normalize(n_ws, vec3<f32>(0.0, 0.0, 1.0));
    let t_dir = line_safe_normalize(t_ws, vec3<f32>(1.0, 0.0, 0.0));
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

fn line_v_smith_ggx_correlated(n_dot_v: f32, n_dot_l: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let lambda_v = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
    let lambda_l = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
    return 0.5 / max(lambda_v + lambda_l, 1e-6);
}

fn line_fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    let one_minus_r = max(vec3<f32>(1.0 - roughness), f0);
    return f0 + (one_minus_r - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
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
    let specular = f * line_d_ggx(n_dot_h, alpha) * line_v_smith_ggx_correlated(n_dot_v, n_dot_l, alpha);
    return (diffuse + specular) * n_dot_l * radiance;
}

fn line_sample_csm_shadow(world_pos: vec3<f32>) -> f32 {
    if line_u.mode_flags.w <= 0.5 || light_space.shadow_enabled == 0u || light_space.cascade_count == 0u {
        return 1.0;
    }
    let cam_dist = distance(world_pos, camera.camera_pos.xyz);
    let count = clamp(i32(light_space.cascade_count), 1, 4);
    var cascade_idx: i32 = count - 1;
    if count > 0 && cam_dist < light_space.cascade_splits.x {
        cascade_idx = 0;
    } else if count > 1 && cam_dist < light_space.cascade_splits.y {
        cascade_idx = 1;
    } else if count > 2 && cam_dist < light_space.cascade_splits.z {
        cascade_idx = 2;
    }
    if cascade_idx >= 3 && cam_dist > light_space.cascade_splits.w {
        return 1.0;
    }
    let clip = light_space.matrices[cascade_idx] * vec4<f32>(world_pos, 1.0);
    let ndc = clip.xyz / max(abs(clip.w), 1e-6);
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    if uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0 || ndc.z < 0.0 || ndc.z > 1.0 {
        return 1.0;
    }
    let cascade_bias_mult = array<f32, 4>(1.0, 1.5, 2.2, 3.0);
    let compare_depth = ndc.z - light_space.shadow_bias * cascade_bias_mult[cascade_idx];
    let dim = vec2<f32>(textureDimensions(shadow_map));
    let texel_size = 1.0 / max(dim, vec2<f32>(1.0));
    let radius = clamp(light_space.pcf_radius, 0, 2);
    var sum = 0.0;
    var samples = 0.0;
    for (var x: i32 = -radius; x <= radius; x = x + 1) {
        for (var y: i32 = -radius; y <= radius; y = y + 1) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel_size;
            sum += textureSampleCompareLevel(
                shadow_map,
                shadow_sampler,
                uv + offset,
                cascade_idx,
                compare_depth,
            );
            samples += 1.0;
        }
    }
    return sum / max(samples, 1.0);
}

fn line_evaluate_exponential_height_fog(
    base_color: vec3<f32>,
    world_pos: vec3<f32>,
    cam_pos: vec3<f32>,
) -> vec3<f32> {
    let fog_distance = light.fog_params.w;
    let density = light.height_fog_params.z;
    if fog_distance <= 1.0 || density <= 1e-6 {
        return base_color;
    }
    let ray = world_pos - cam_pos;
    let dist = length(ray);
    let falloff = max(light.height_fog_params.x, 0.0005);
    let h0 = max(cam_pos.y - light.height_fog_params.y, -200.0);
    let optical_h0 = density * exp(-clamp(falloff * h0, -10.0, 40.0));
    let kd = falloff * ray.y;
    let height_integral = select(
        (1.0 - exp(-clamp(kd, -40.0, 40.0))) / kd,
        1.0 - 0.5 * kd,
        abs(kd) < 1e-4,
    );
    let optical_depth = max(optical_h0 * dist * height_integral, 0.0);
    let max_opacity = clamp(light.height_fog_params.w, 0.0, 1.0);
    let transmittance = max(exp(-optical_depth), 1.0 - max_opacity);
    return mix(light.fog_params.rgb, base_color, transmittance);
}

@fragment
fn fs_lit(in: LineLitOutput, @builtin(front_facing) is_front: bool) -> @location(0) vec4<f32> {
    let scrolled_uv = line_scrolled_uv(in.uv);
    let has_mat = line_u.pass_flags.z > 0.5;
    let pbr_uv = select(
        scrolled_uv,
        scrolled_uv * material.uv_tiling_offset.xy + material.uv_tiling_offset.zw,
        has_mat,
    );
    let sdf_edge_alpha = line_sdf_edge_alpha(in.sdf_edge);
    let edge_alpha = select(sdf_edge_alpha, 1.0, line_u.pass_flags.x > 0.5 && line_u.pass_flags.y <= 0.5);
    let t0 = textureSample(line_texture, line_sampler, scrolled_uv);
    let t1 = textureSample(line_uv1_texture, line_uv1_sampler, line_scrolled_uv1(in.uv1));
    let base_rgb_premul = select(t0.rgb * t1.rgb * t1.a, t0.rgb * t1.rgb, line_u.mode_flags.z <= 0.5);
    let base_sample = vec4<f32>(base_rgb_premul, t0.a * t1.a);
    let normal_sample = textureSample(t_normal, material_sampler, pbr_uv).xyz * 2.0 - vec3<f32>(1.0);
    let mr_sample = textureSample(t_metallic_roughness, material_sampler, pbr_uv);
    let emissive_sample = textureSample(t_emissive, material_sampler, pbr_uv).rgb;
    let ao_sample = textureSample(t_ao, material_sampler, pbr_uv).r;

    if line_u.pass_flags.y > 0.5
        && (base_sample.a * in.color.a * sdf_edge_alpha) < max(line_u.mode_flags.x, 0.01)
    {
        discard;
    }

    let depth_alpha = line_depth_fade_factor(in.clip_position);
    let mat_mask = material.flags.y;
    let flip = select(-1.0, 1.0, is_front);
    let geom_n = line_safe_normalize(in.world_normal * flip, vec3<f32>(0.0, 0.0, 1.0));
    let raw_t = line_safe_normalize(in.world_tangent.xyz, vec3<f32>(1.0, 0.0, 0.0));
    // Gram-Schmidt re-orthogonalization prevents tangent drift on curved ribbons.
    let geom_t = line_safe_normalize(raw_t - geom_n * dot(geom_n, raw_t), raw_t);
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
    let static_ao = mix(1.0, ao_tex, ao_strength);
    let screen_dim = max(vec2<f32>(textureDimensions(gtao_texture)), vec2<f32>(1.0));
    let screen_uv = clamp(in.clip_position.xy / screen_dim, vec2<f32>(0.0), vec2<f32>(1.0));
    var gtao = 1.0;
    if (pbr_config.feature_flags & LINE_FEATURE_GTAO) != 0u
        && pbr_config.gtao_strength > 0.001
        && pbr_config.quality_tier <= LINE_TIER_HIGH
    {
        let gtao_raw = textureSampleLevel(gtao_texture, screen_sampler, screen_uv, 0.0).r;
        gtao = clamp(mix(1.0, gtao_raw, pbr_config.gtao_strength), 0.0, 1.0);
    }
    let ao = min(static_ao, gtao);
    let reflectance = select(0.5, clamp(material.pbr_params.z, 0.0, 1.0), has_mat);
    let f0 = mix(vec3<f32>(0.16 * reflectance * reflectance), albedo, metallic);

    let v = line_safe_normalize(camera.camera_pos.xyz - in.world_pos, vec3<f32>(0.0, 0.0, 1.0));
    let sun_dir = line_safe_normalize(light.direction, vec3<f32>(0.0, 1.0, 0.0));
    let shadow = line_sample_csm_shadow(in.world_pos);
    var lit_rgb = line_eval_direct_light(n, v, sun_dir, light.color * shadow, albedo, metallic, roughness, f0);

    // Match ae_pbr point-light attenuation: PI * (1 - (d^2/R^2)^2)^2 / (1 + d^2).
    let active_points = min(light.point_light_count, 8u);
    for (var idx: u32 = 0u; idx < active_points; idx = idx + 1u) {
        let pl = light.point_lights[idx];
        let to_l = pl.position_range.xyz - in.world_pos;
        let dist_sq = dot(to_l, to_l);
        let range = max(pl.position_range.w, 0.001);
        let range_sq = range * range;
        if dist_sq < range_sq {
            let ratio_sq = dist_sq / range_sq;
            let smooth_window = max(1.0 - ratio_sq * ratio_sq, 0.0);
            let atten = (smooth_window * smooth_window) / (1.0 + dist_sq);
            let rad = pl.color_intensity.rgb * (pl.color_intensity.w * LINE_PI * atten);
            let l_dir = to_l / sqrt(max(dist_sq, 1e-6));
            lit_rgb += line_eval_direct_light(n, v, l_dir, rad, albedo, metallic, roughness, f0);
        }
    }

    var ambient_ibl = (1.0 - metallic) * albedo * light.ambient_color * ao;
    if line_u.probe_params.x > 0.5 && (pbr_config.feature_flags & LINE_FEATURE_IBL) != 0u {
        let base_gain = select(1.0, probe_box.box_max_intensity.w, probe_box.box_min_enabled.w > 0.5);
        let probe_gain = select(base_gain, line_u.probe_params.y, line_u.probe_params.y >= 0.0);
        let ibl_scale = pbr_config.ibl_intensity * max(probe_gain, 0.0);
        let n_dot_v = max(dot(n, v), 1e-4);
        let f_ibl = line_fresnel_schlick_roughness(n_dot_v, f0, roughness);
        let kd_ibl = (vec3<f32>(1.0) - f_ibl) * (1.0 - metallic);
        let irr = textureSampleLevel(ibl_irradiance, ibl_sampler, n, 0.0).rgb * ibl_scale;
        let refl_dir = reflect(-v, n);
        let mip = roughness * max(pbr_config.max_reflection_mip, 0.0);
        let prefiltered = textureSampleLevel(ibl_prefiltered, ibl_sampler, refl_dir, mip).rgb * ibl_scale;
        let brdf = textureSampleLevel(ibl_brdf_lut, ibl_sampler, vec2<f32>(n_dot_v, roughness), 0.0).rg;
        var ibl_spec = prefiltered * (f_ibl * brdf.x + vec3<f32>(brdf.y));
        if line_u.pass_flags.x > 0.5
            && (pbr_config.feature_flags & LINE_FEATURE_SSR) != 0u
            && pbr_config.ssr_strength > 0.001
            && pbr_config.quality_tier <= LINE_TIER_HIGH
        {
            let ssr_dim = max(vec2<f32>(textureDimensions(ssr_texture)), vec2<f32>(1.0));
            let ssr_uv = clamp(in.clip_position.xy / ssr_dim, vec2<f32>(0.0), vec2<f32>(1.0));
            let ssr_sample = textureSampleLevel(ssr_texture, screen_sampler, ssr_uv, 0.0);
            let ssr_fade = clamp(ssr_sample.a * pbr_config.ssr_strength * (1.0 - roughness), 0.0, 1.0);
            ibl_spec = mix(ibl_spec, ssr_sample.rgb * (f_ibl * brdf.x + vec3<f32>(brdf.y)), ssr_fade);
        }
        ambient_ibl = (kd_ibl * albedo * irr + ibl_spec) * ao;
    }

    var shaded_lit = lit_rgb + ambient_ibl;
    let volumetric_handles_fog = (pbr_config.feature_flags & LINE_FEATURE_VOLUMETRIC_FOG) != 0u
        && pbr_config.quality_tier <= LINE_TIER_HIGH;
    if !volumetric_handles_fog {
        shaded_lit = line_evaluate_exponential_height_fog(shaded_lit, in.world_pos, camera.camera_pos.xyz);
    }

    let em_tex = select(vec3<f32>(1.0), emissive_sample, has_mat && (mat_mask & LINE_TEX_EMISSIVE) != 0u);
    let mat_emissive = select(
        vec3<f32>(0.0),
        em_tex * material.emissive_factor_intensity.rgb * material.emissive_factor_intensity.w,
        has_mat,
    );
    return line_compose_lit_color(
        shaded_lit,
        mat_emissive,
        base_sample.a,
        in.color.a,
        edge_alpha,
        depth_alpha,
    );
}
