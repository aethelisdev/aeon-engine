// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

fn eval_surface_uv(uv: vec2<f32>) -> vec2<f32> {
    return uv * material.uv_tiling_offset.xy + material.uv_tiling_offset.zw;
}

// Samples all 7 PBR material maps and computes derivative normal variance inside uniform flow.
fn sample_surface_textures(base_uv: vec2<f32>, world_normal: vec3<f32>) -> SurfaceTextureSamples {
    let uv = eval_surface_uv(base_uv);
    let detail_uv = uv * max(material.detail_params.y, 0.01);

    let dndu = dpdx(world_normal);
    let dndv = dpdy(world_normal);

    var s: SurfaceTextureSamples;
    s.uv = uv;
    s.albedo_tex = textureSample(t_albedo, s_material, uv);
    s.normal_tex = textureSample(t_normal, s_material, uv).xyz * 2.0 - vec3<f32>(1.0);
    s.mr_tex = textureSample(t_metallic_roughness, s_material, uv);
    s.ao_tex = textureSample(t_ao, s_material, uv).r;
    s.emissive_tex = textureSample(t_emissive, s_material, uv).rgb;
    s.detail_albedo_tex = textureSample(t_detail_albedo, s_material, detail_uv).rgb;
    s.detail_normal_tex = textureSample(t_detail_normal, s_material, detail_uv).xyz * 2.0 - vec3<f32>(1.0);
    s.normal_variance = 0.25 * (dot(dndu, dndu) + dot(dndv, dndv));
    return s;
}

fn resolve_shadow_cascade(world_pos: vec3<f32>) -> i32 {
    let cam_dist = distance(world_pos, camera.camera_pos.xyz);
    let count = i32(light_space.cascade_count);
    var cascade_idx: i32 = 3;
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
    return cascade_idx;
}

fn sample_shadow_pcf(world_pos: vec3<f32>) -> f32 {
    if light_space.shadow_enabled == 0u {
        return 1.0;
    }

    let cam_dist = distance(world_pos, camera.camera_pos.xyz);
    let cascade_idx = resolve_shadow_cascade(world_pos);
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

fn build_surface_properties(
    in: VertexOutput,
    samples: SurfaceTextureSamples,
    front_facing: bool,
) -> SurfaceProperties {
    var p: SurfaceProperties;

    let flip = select(1.0, -1.0, !front_facing && material.flags.z != 0u);
    let geom_n = safe_normalize(in.world_normal * flip, vec3<f32>(0.0, 1.0, 0.0));
    let t_raw = in.world_tangent.xyz - geom_n * dot(geom_n, in.world_tangent.xyz);
    let geom_t = safe_normalize(t_raw, fallback_tangent_from_normal(geom_n));
    let geom_b = cross(geom_n, geom_t) * (in.world_tangent.w * flip);

    var shading_n = geom_n;
    let use_normal_map = has_feature(FEATURE_NORMAL_MAPPING) && pbr_config.quality_tier <= TIER_MEDIUM;
    let has_base_normal = (material.flags.y & TEX_NORMAL) != 0u;
    let use_detail = has_feature(FEATURE_DETAIL_MAPS) && pbr_config.quality_tier <= TIER_HIGH;
    let has_detail_normal = (material.flags.y & TEX_DETAIL_NORMAL) != 0u && material.detail_params.z > 0.001;

    if use_normal_map && (has_base_normal || (use_detail && has_detail_normal)) {
        var n_ts = vec3<f32>(0.0, 0.0, 1.0);
        if has_base_normal {
            let n_scale = clamp(material.surface_params.x, 0.0, 4.0);
            n_ts = safe_normalize(
                vec3<f32>(samples.normal_tex.xy * n_scale, max(samples.normal_tex.z, 1e-4)),
                vec3<f32>(0.0, 0.0, 1.0),
            );
        }
        if use_detail && has_detail_normal {
            let d_scale = clamp(material.detail_params.z, 0.0, 2.0);
            let d_ts = safe_normalize(
                vec3<f32>(samples.detail_normal_tex.xy * d_scale, max(samples.detail_normal_tex.z, 1e-4)),
                vec3<f32>(0.0, 0.0, 1.0),
            );
            n_ts = blend_rnm_normals(n_ts, d_ts);
        }
        shading_n = safe_normalize(geom_t * n_ts.x + geom_b * n_ts.y + geom_n * n_ts.z, geom_n);
    }

    let ortho_t = safe_normalize(geom_t - shading_n * dot(shading_n, geom_t), geom_t);
    let ortho_b = cross(shading_n, ortho_t) * (in.world_tangent.w * flip);
    p.basis = SurfaceBasis(shading_n, ortho_t, ortho_b);

    var albedo = in.color.rgb * material.base_color_factor.rgb * samples.albedo_tex.rgb;
    if use_detail && (material.flags.y & TEX_DETAIL_ALBEDO) != 0u {
        albedo *= samples.detail_albedo_tex;
    }
    p.albedo = max(albedo, vec3<f32>(0.0));

    let has_emissive_tex = (material.flags.y & TEX_EMISSIVE) != 0u;
    let em_tex = select(vec3<f32>(1.0), samples.emissive_tex, has_emissive_tex);
    let mat_em = em_tex * material.emissive_factor_intensity.rgb * material.emissive_factor_intensity.w;
    p.emissive = in.emissive + mat_em;

    let has_mr_tex = (material.flags.y & TEX_METALLIC_ROUGHNESS) != 0u;
    p.metallic = clamp(select(material.pbr_params.x, material.pbr_params.x * samples.mr_tex.b, has_mr_tex), 0.0, 1.0);
    var roughness = clamp(select(material.pbr_params.y, material.pbr_params.y * samples.mr_tex.g, has_mr_tex), 0.04, 1.0);

    if has_feature(FEATURE_SPECULAR_AA) && pbr_config.quality_tier <= TIER_MEDIUM {
        let kernel_r2 = min(2.0 * samples.normal_variance, 0.18);
        let alpha = roughness * roughness;
        let filtered_alpha = sqrt(clamp(alpha * alpha + kernel_r2, 2.56e-6, 1.0));
        roughness = clamp(sqrt(filtered_alpha), 0.04, 1.0);
    }
    p.roughness = roughness;

    let reflectance = clamp(material.pbr_params.z, 0.0, 1.0);
    let dielectric_f0 = vec3<f32>(0.16 * reflectance * reflectance);
    p.f0 = mix(dielectric_f0, p.albedo, p.metallic);
    p.f90 = clamp(dot(p.f0, vec3<f32>(16.5)), 0.0, 1.0);

    let ao_strength = clamp(material.pbr_params.w, 0.0, 1.0);
    let ao_tex = select(1.0, samples.ao_tex, (material.flags.y & TEX_AO) != 0u);
    let static_ao = mix(1.0, ao_tex, ao_strength);

    var gtao = 1.0;
    if has_feature(FEATURE_GTAO) && pbr_config.gtao_strength > 0.001 && pbr_config.quality_tier <= TIER_HIGH {
        let screen_dim = max(vec2<f32>(textureDimensions(gtao_texture)), vec2<f32>(1.0));
        let screen_uv = clamp(in.clip_position.xy / screen_dim, vec2<f32>(0.0), vec2<f32>(1.0));
        let gtao_raw = textureSampleLevel(gtao_texture, screen_sampler, screen_uv, 0.0).r;
        gtao = clamp(mix(1.0, gtao_raw, pbr_config.gtao_strength), 0.0, 1.0);
    }
    p.gtao = gtao;
    p.ao = min(static_ao, gtao);

    p.clear_coat = clamp(material.surface_params.z, 0.0, 1.0);
    p.clear_coat_roughness = clamp(material.surface_params.w, 0.04, 1.0);
    p.anisotropy = clamp(material.detail_params.x, -0.99, 0.99);
    p.shading_model = material.flags.x;
    return p;
}

fn evaluate_point_lights(
    surf: SurfaceProperties,
    world_pos: vec3<f32>,
    v: vec3<f32>,
    energy_comp: vec3<f32>,
) -> vec3<f32> {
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
            let ratio_sq = dist_sq / range_sq;
            let smooth_window = max(1.0 - ratio_sq * ratio_sq, 0.0);
            let atten = (smooth_window * smooth_window) / (1.0 + dist_sq);
            let radiance = pl.color_intensity.rgb * (pl.color_intensity.w * PI * atten);
            total += evaluate_direct_bsdf(surf, v, l_dir, radiance, energy_comp);
        }
    }
    return total;
}

fn evaluate_debug_view(
    surf: SurfaceProperties,
    world_pos: vec3<f32>,
    clip_pos: vec4<f32>,
    indirect: vec3<f32>,
) -> vec3<f32> {
    switch pbr_config.debug_view {
        case DEBUG_ALBEDO: { return surf.albedo; }
        case DEBUG_NORMALS: { return surf.basis.n * 0.5 + vec3<f32>(0.5); }
        case DEBUG_ROUGHNESS: { return vec3<f32>(surf.roughness); }
        case DEBUG_METALLIC: { return vec3<f32>(surf.metallic); }
        case DEBUG_AO: { return vec3<f32>(surf.ao); }
        case DEBUG_IBL_ONLY: { return indirect; }
        case DEBUG_EMISSIVE: { return surf.emissive; }
        case DEBUG_GTAO_ONLY: { return vec3<f32>(surf.gtao); }
        case DEBUG_SSR_ONLY: {
            let screen_dim = max(vec2<f32>(textureDimensions(ssr_texture)), vec2<f32>(1.0));
            let suv = clamp(clip_pos.xy / screen_dim, vec2<f32>(0.0), vec2<f32>(1.0));
            return textureSampleLevel(ssr_texture, screen_sampler, suv, 0.0).rgb;
        }
        case DEBUG_SHADOW_CASCADES: {
            let c_idx = resolve_shadow_cascade(world_pos);
            let colors = array<vec3<f32>, 4>(
                vec3<f32>(0.25, 0.85, 0.35),
                vec3<f32>(0.90, 0.80, 0.20),
                vec3<f32>(0.95, 0.45, 0.15),
                vec3<f32>(0.85, 0.20, 0.25),
            );
            return surf.albedo * 0.35 + colors[c_idx] * 0.65;
        }
        default: { return vec3<f32>(0.0); }
    }
}

fn shade_pbr_surface(
    in: VertexOutput,
    samples: SurfaceTextureSamples,
    front_facing: bool,
) -> vec3<f32> {
    let surf = build_surface_properties(in, samples, front_facing);

    if surf.shading_model == SHADING_UNLIT && pbr_config.debug_view == DEBUG_LIT {
        return surf.albedo + surf.emissive;
    }

    let v = safe_normalize(camera.camera_pos.xyz - in.world_pos, vec3<f32>(0.0, 0.0, 1.0));
    let n_dot_v = max(dot(surf.basis.n, v), 1e-4);
    let brdf = textureSampleLevel(ibl_brdf_lut, ibl_sampler, vec2<f32>(n_dot_v, surf.roughness), 0.0).rg;
    let screen_dim = max(vec2<f32>(textureDimensions(ssr_texture)), vec2<f32>(1.0));
    let screen_uv = clamp(in.clip_position.xy / screen_dim, vec2<f32>(0.0), vec2<f32>(1.0));

    if pbr_config.debug_view != DEBUG_LIT {
        let indirect_dbg = evaluate_ibl_lighting(surf, in.world_pos, screen_uv, v, brdf);
        return evaluate_debug_view(surf, in.world_pos, in.clip_position, indirect_dbg);
    }

    let shadow = sample_shadow_pcf(in.world_pos);
    if pbr_config.quality_tier == TIER_STYLIZED {
        return shade_stylized(surf, v, shadow);
    }

    var energy_comp = vec3<f32>(1.0);
    if has_feature(FEATURE_MULTI_SCATTERING) && pbr_config.quality_tier <= TIER_HIGH {
        let ess = clamp(brdf.x + brdf.y, 0.05, 1.0);
        energy_comp = vec3<f32>(1.0) + surf.f0 * ((1.0 / ess) - 1.0);
    }

    let l_sun = safe_normalize(light.direction, vec3<f32>(0.0, 1.0, 0.0));
    let direct_sun = evaluate_direct_bsdf(surf, v, l_sun, light.color, energy_comp) * shadow;
    let direct_points = evaluate_point_lights(surf, in.world_pos, v, energy_comp);
    let indirect = evaluate_ibl_lighting(surf, in.world_pos, screen_uv, v, brdf);

    var color_out = indirect + direct_sun + direct_points + surf.emissive;

    let fog_distance = light.fog_params.w;
    if fog_distance > 50.0 {
        let dist = distance(in.world_pos, camera.camera_pos.xyz);
        let fog_factor = clamp((dist - 50.0) / (fog_distance - 50.0), 0.0, 1.0);
        color_out = mix(color_out, light.fog_params.xyz, fog_factor);
    }

    return max(color_out, vec3<f32>(0.0));
}

@fragment
fn fs_main(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let samples = sample_surface_textures(in.uv, in.world_normal);
    let alpha = clamp(in.color.a * material.base_color_factor.a * samples.albedo_tex.a, 0.0, 1.0);
    return vec4<f32>(shade_pbr_surface(in, samples, front_facing), alpha);
}

@fragment
fn fs_cutout(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let samples = sample_surface_textures(in.uv, in.world_normal);
    let alpha = in.color.a * material.base_color_factor.a * samples.albedo_tex.a;
    let cutoff = max(material.surface_params.y, 0.01);
    if alpha < cutoff {
        discard;
    }
    return vec4<f32>(shade_pbr_surface(in, samples, front_facing), 1.0);
}

@fragment
fn fs_transparent(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let samples = sample_surface_textures(in.uv, in.world_normal);
    let alpha = in.color.a * material.base_color_factor.a * samples.albedo_tex.a;
    if alpha < 0.05 {
        discard;
    }
    return vec4<f32>(shade_pbr_surface(in, samples, front_facing), alpha);
}

@fragment
fn fs_wireframe(in: VertexOutput) -> @location(0) vec4<f32> {
    // Unshaded high-contrast edge tint preserving entity color without bloom overflow
    let wire_accent = vec3<f32>(0.22, 0.84, 0.98);
    let base = mix(in.color.rgb, wire_accent, 0.40);
    let wire_rgb = clamp(max(base, vec3<f32>(0.18, 0.24, 0.28)), vec3<f32>(0.0), vec3<f32>(0.96));
    return vec4<f32>(wire_rgb, 1.0);
}
