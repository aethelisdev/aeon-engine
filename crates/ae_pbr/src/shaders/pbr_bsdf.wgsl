// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Reoriented Normal Mapping (Barré-Brisebois & Hill) blending base and micro-detail normals.
fn blend_rnm_normals(n_base: vec3<f32>, n_detail: vec3<f32>) -> vec3<f32> {
    let t = safe_normalize(n_base, vec3<f32>(0.0, 0.0, 1.0)) + vec3<f32>(0.0, 0.0, 1.0);
    let u = safe_normalize(n_detail, vec3<f32>(0.0, 0.0, 1.0)) * vec3<f32>(-1.0, -1.0, 1.0);
    return safe_normalize(t * dot(t, u) - u * t.z, vec3<f32>(0.0, 0.0, 1.0));
}

fn d_ggx(n_dot_h: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let f = (n_dot_h * a2 - n_dot_h) * n_dot_h + 1.0;
    return a2 / max(PI * f * f, 1e-7);
}

fn d_ggx_aniso(n_dot_h: f32, t_dot_h: f32, b_dot_h: f32, ax: f32, ay: f32) -> f32 {
    let a2 = ax * ay;
    let v = vec3<f32>(ay * t_dot_h, ax * b_dot_h, a2 * n_dot_h);
    let v2 = dot(v, v);
    let w2 = a2 / max(v2, 1e-7);
    return a2 * w2 * w2 / PI;
}

fn v_smith_ggx_correlated(n_dot_v: f32, n_dot_l: f32, alpha: f32) -> f32 {
    let a2 = alpha * alpha;
    let lambda_v = n_dot_l * sqrt(n_dot_v * n_dot_v * (1.0 - a2) + a2);
    let lambda_l = n_dot_v * sqrt(n_dot_l * n_dot_l * (1.0 - a2) + a2);
    return 0.5 / max(lambda_v + lambda_l, 1e-6);
}

fn v_smith_ggx_correlated_aniso(
    ax: f32,
    ay: f32,
    t_dot_v: f32,
    b_dot_v: f32,
    n_dot_v: f32,
    t_dot_l: f32,
    b_dot_l: f32,
    n_dot_l: f32,
) -> f32 {
    let lambda_v = n_dot_l * length(vec3<f32>(ax * t_dot_v, ay * b_dot_v, n_dot_v));
    let lambda_l = n_dot_v * length(vec3<f32>(ax * t_dot_l, ay * b_dot_l, n_dot_l));
    return clamp(0.5 / max(lambda_v + lambda_l, 1e-6), 0.0, 1e4);
}

// Estevez & Kulla Charlie sheen NDF + Ashikhmin visibility for woven fabric micro-fibers.
fn d_charlie(n_dot_h: f32, alpha: f32) -> f32 {
    let inv_a = 1.0 / max(alpha, 0.02);
    let sin2h = max(1.0 - n_dot_h * n_dot_h, 1e-4);
    return (2.0 + inv_a) * pow(sin2h, inv_a * 0.5) / (2.0 * PI);
}

fn v_ashikhmin(n_dot_v: f32, n_dot_l: f32) -> f32 {
    return 1.0 / max(4.0 * (n_dot_l + n_dot_v - n_dot_l * n_dot_v), 1e-4);
}

fn fresnel_schlick(cos_theta: f32, f0: vec3<f32>, f90: f32) -> vec3<f32> {
    return f0 + (vec3<f32>(f90) - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn fresnel_schlick_roughness(cos_theta: f32, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    let one_minus_r = max(vec3<f32>(1.0 - roughness), f0);
    return f0 + (one_minus_r - f0) * pow(clamp(1.0 - cos_theta, 0.0, 1.0), 5.0);
}

fn compute_specular_occlusion(n_dot_v: f32, ao: f32, roughness: f32) -> f32 {
    return clamp(pow(n_dot_v + ao, exp2(-16.0 * roughness - 1.0)) - 1.0 + ao, 0.0, 1.0);
}

// Jimenez et al. (2016) polynomial colored multi-bounce approximation for indirect diffuse AO.
fn gtao_multi_bounce(visibility: f32, albedo: vec3<f32>) -> vec3<f32> {
    let a = 2.0404 * albedo - vec3<f32>(0.3324);
    let b = -4.7951 * albedo + vec3<f32>(0.6417);
    let c = 2.7552 * albedo + vec3<f32>(0.6903);
    return max(vec3<f32>(visibility), ((visibility * a + b) * visibility + c) * visibility);
}

fn evaluate_direct_bsdf(
    surf: SurfaceProperties,
    v: vec3<f32>,
    l: vec3<f32>,
    radiance: vec3<f32>,
    energy_comp: vec3<f32>,
) -> vec3<f32> {
    let raw_ndotl = dot(surf.basis.n, l);
    let n_dot_l = max(raw_ndotl, 0.0);
    let allow_adv = has_feature(FEATURE_ADVANCED_LOBES) && pbr_config.quality_tier <= TIER_HIGH;
    let is_subsurface = surf.shading_model == SHADING_SUBSURFACE && allow_adv;

    if n_dot_l <= 0.0 && !is_subsurface {
        return vec3<f32>(0.0);
    }

    let n_dot_v = max(dot(surf.basis.n, v), 1e-4);
    let alpha = surf.roughness * surf.roughness;

    if pbr_config.quality_tier == TIER_LOW {
        let kd = (1.0 - surf.metallic) * (surf.albedo / PI);
        let h_low = safe_normalize(v + l, surf.basis.n);
        let ndh_low = max(dot(surf.basis.n, h_low), 0.0);
        let fast_spec = surf.f0 * d_ggx(ndh_low, alpha) * 0.25;
        return (kd + fast_spec) * n_dot_l * radiance;
    }

    let h = safe_normalize(v + l, surf.basis.n);
    let n_dot_h = max(dot(surf.basis.n, h), 0.0);
    let h_dot_v = max(dot(h, v), 0.0);

    let f = fresnel_schlick(h_dot_v, surf.f0, surf.f90);
    let kd = (vec3<f32>(1.0) - f) * (1.0 - surf.metallic);

    var diffuse_term = kd * (surf.albedo / PI) * n_dot_l;
    if is_subsurface {
        let wrap = 0.5;
        let wrap_ndotl = clamp((raw_ndotl + wrap) / ((1.0 + wrap) * (1.0 + wrap)), 0.0, 1.0);
        let scatter_dir = safe_normalize(l + surf.basis.n * 0.35, l);
        let back_scatter = pow(clamp(dot(v, -scatter_dir), 0.0, 1.0), 3.0) * 0.45;
        let sss_tint = pow(max(surf.albedo, vec3<f32>(0.01)), vec3<f32>(0.65));
        diffuse_term = kd * (surf.albedo / PI) * wrap_ndotl + sss_tint * (back_scatter * (1.0 - surf.metallic));
    } else if surf.shading_model == SHADING_CLOTH && allow_adv {
        let wrap_cloth = clamp((raw_ndotl + 0.25) / 1.5625, 0.0, 1.0);
        diffuse_term = (1.0 - surf.metallic) * (surf.albedo / PI) * wrap_cloth;
    }

    var spec_term = vec3<f32>(0.0);
    if n_dot_l > 0.0 {
        let use_aniso = has_feature(FEATURE_ANISOTROPY) && pbr_config.quality_tier <= TIER_HIGH && abs(surf.anisotropy) > 1e-4;
        var d_val = 0.0;
        var vis_val = 0.0;
        if use_aniso {
            let ax = max(alpha * (1.0 + surf.anisotropy), 0.001);
            let ay = max(alpha * (1.0 - surf.anisotropy), 0.001);
            d_val = d_ggx_aniso(n_dot_h, dot(surf.basis.t, h), dot(surf.basis.b, h), ax, ay);
            vis_val = v_smith_ggx_correlated_aniso(
                ax, ay, dot(surf.basis.t, v), dot(surf.basis.b, v), n_dot_v,
                dot(surf.basis.t, l), dot(surf.basis.b, l), n_dot_l,
            );
        } else {
            d_val = d_ggx(n_dot_h, alpha);
            vis_val = v_smith_ggx_correlated(n_dot_v, n_dot_l, alpha);
        }
        spec_term = (d_val * vis_val) * f * energy_comp * n_dot_l;

        if surf.shading_model == SHADING_CLOTH && allow_adv {
            let sheen_color = mix(surf.albedo, vec3<f32>(1.0), 0.35);
            let d_sheen = d_charlie(n_dot_h, alpha);
            let v_sheen = v_ashikhmin(n_dot_v, n_dot_l);
            spec_term = mix(spec_term, (d_sheen * v_sheen * 0.45) * sheen_color * n_dot_l, 1.0 - surf.metallic);
        }
    }

    var total = (diffuse_term + spec_term) * radiance;

    let use_coat = has_feature(FEATURE_CLEAR_COAT)
        && pbr_config.quality_tier <= TIER_HIGH
        && surf.shading_model == SHADING_CLEAR_COAT
        && surf.clear_coat > 0.001
        && n_dot_l > 0.0;
    if use_coat {
        let fc = fresnel_schlick(h_dot_v, vec3<f32>(0.04), 1.0).r * surf.clear_coat;
        let cc_alpha = surf.clear_coat_roughness * surf.clear_coat_roughness;
        let dc = d_ggx(n_dot_h, cc_alpha);
        let vc = 0.25 / max(h_dot_v * h_dot_v, 1e-4);
        total = total * (1.0 - fc) + vec3<f32>(fc * dc * vc * n_dot_l) * radiance;
    }

    return total;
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
    return safe_normalize(hit_pos - probe_box.center_radius.xyz, refl);
}

fn evaluate_ibl_lighting(
    surf: SurfaceProperties,
    world_pos: vec3<f32>,
    screen_uv: vec2<f32>,
    v: vec3<f32>,
    brdf: vec2<f32>,
) -> vec3<f32> {
    let use_gtao_bounce = has_feature(FEATURE_GTAO)
        && pbr_config.gtao_strength > 0.001
        && pbr_config.quality_tier <= TIER_HIGH;
    let diffuse_ao = select(
        vec3<f32>(surf.ao),
        gtao_multi_bounce(surf.ao, surf.albedo),
        use_gtao_bounce,
    );

    if !has_feature(FEATURE_IBL) || pbr_config.ibl_intensity <= 0.0 || pbr_config.quality_tier == TIER_STYLIZED {
        return light.ambient_color * (surf.albedo * (1.0 - surf.metallic) * diffuse_ao);
    }

    let n_dot_v = max(dot(surf.basis.n, v), 1e-4);
    let irradiance = max(textureSampleLevel(ibl_irradiance, ibl_sampler, surf.basis.n, 0.0).rgb, vec3<f32>(0.0));

    var refl_n = surf.basis.n;
    if has_feature(FEATURE_ANISOTROPY) && pbr_config.quality_tier <= TIER_HIGH && abs(surf.anisotropy) > 1e-4 {
        let grain_dir = select(surf.basis.t, surf.basis.b, surf.anisotropy >= 0.0);
        let bent_t = safe_normalize(cross(grain_dir, v), surf.basis.t);
        let bent_n = safe_normalize(cross(bent_t, grain_dir), surf.basis.n);
        let bend_weight = abs(surf.anisotropy) * clamp(1.0 - surf.roughness, 0.0, 1.0) * 0.5;
        refl_n = safe_normalize(mix(surf.basis.n, bent_n, bend_weight), surf.basis.n);
    }

    let r_dir = parallax_correct_reflection(world_pos, reflect(-v, refl_n));
    let mip_lod = surf.roughness * pbr_config.max_reflection_mip;
    var prefiltered = max(textureSampleLevel(ibl_prefiltered, ibl_sampler, r_dir, mip_lod).rgb, vec3<f32>(0.0));

    let use_ssr = has_feature(FEATURE_SSR)
        && pbr_config.ssr_strength > 0.001
        && pbr_config.quality_tier <= TIER_HIGH;
    var ssr_sample = vec4<f32>(0.0);
    if use_ssr {
        ssr_sample = textureSampleLevel(ssr_texture, screen_sampler, screen_uv, 0.0);
        let ssr_weight = clamp(ssr_sample.a * pbr_config.ssr_strength, 0.0, 1.0);
        prefiltered = mix(prefiltered, max(ssr_sample.rgb, vec3<f32>(0.0)), ssr_weight);
    }

    var fss_ess: vec3<f32>;
    var fms_ems: vec3<f32>;
    var kd_ibl: vec3<f32>;
    if has_feature(FEATURE_MULTI_SCATTERING) && pbr_config.quality_tier <= TIER_HIGH {
        fss_ess = surf.f0 * brdf.x + vec3<f32>(brdf.y);
        let ems = clamp(1.0 - (brdf.x + brdf.y), 0.0, 1.0);
        let f_avg = surf.f0 + (vec3<f32>(1.0) - surf.f0) / 21.0;
        fms_ems = ems * fss_ess * f_avg / max(vec3<f32>(1.0) - f_avg * ems, vec3<f32>(1e-4));
        kd_ibl = (1.0 - surf.metallic) * max(vec3<f32>(1.0) - (fss_ess + fms_ems), vec3<f32>(0.0));
    } else {
        fss_ess = fresnel_schlick_roughness(n_dot_v, surf.f0, surf.roughness);
        fms_ems = vec3<f32>(0.0);
        kd_ibl = (vec3<f32>(1.0) - fss_ess) * (1.0 - surf.metallic);
    }

    let spec_ao = compute_specular_occlusion(n_dot_v, surf.ao, surf.roughness);
    let indirect_diffuse = kd_ibl * irradiance * surf.albedo * diffuse_ao;
    var indirect_specular = (prefiltered * fss_ess + irradiance * fms_ems) * spec_ao;

    let allow_adv = has_feature(FEATURE_ADVANCED_LOBES) && pbr_config.quality_tier <= TIER_HIGH;
    if surf.shading_model == SHADING_CLOTH && allow_adv {
        let rim = pow(clamp(1.0 - n_dot_v, 0.0, 1.0), 2.5) * 0.40;
        let sheen_color = mix(surf.albedo, vec3<f32>(1.0), 0.35);
        indirect_specular = (irradiance * sheen_color * rim + prefiltered * (surf.albedo * 0.08)) * diffuse_ao;
    }

    var indirect = indirect_diffuse + indirect_specular;
    if surf.shading_model == SHADING_CLEAR_COAT
        && has_feature(FEATURE_CLEAR_COAT)
        && pbr_config.quality_tier <= TIER_HIGH
        && surf.clear_coat > 0.001
    {
        let fc_ibl = fresnel_schlick_roughness(n_dot_v, vec3<f32>(0.04), surf.clear_coat_roughness).r * surf.clear_coat;
        let cc_dir = parallax_correct_reflection(world_pos, reflect(-v, surf.basis.n));
        let cc_mip = surf.clear_coat_roughness * pbr_config.max_reflection_mip;
        var cc_env = max(textureSampleLevel(ibl_prefiltered, ibl_sampler, cc_dir, cc_mip).rgb, vec3<f32>(0.0));
        if use_ssr {
            let cc_smooth_mask = 1.0 - smoothstep(0.20, 0.45, surf.clear_coat_roughness);
            let cc_ssr_w = clamp(ssr_sample.a * pbr_config.ssr_strength * cc_smooth_mask, 0.0, 1.0);
            cc_env = mix(cc_env, max(ssr_sample.rgb, vec3<f32>(0.0)), cc_ssr_w);
        }
        let cc_ao = compute_specular_occlusion(n_dot_v, surf.ao, surf.clear_coat_roughness);
        indirect = indirect * (1.0 - fc_ibl) + cc_env * (fc_ibl * cc_ao);
    }

    let probe_gain = probe_box.box_max_intensity.w * pbr_config.ibl_intensity;
    return indirect * probe_gain;
}

fn shade_stylized(surf: SurfaceProperties, v: vec3<f32>, shadow: f32) -> vec3<f32> {
    let l_dir = safe_normalize(light.direction, vec3<f32>(0.0, 1.0, 0.0));
    let n_dot_l = dot(surf.basis.n, l_dir);
    let band = smoothstep(-0.08, 0.14, n_dot_l * shadow);
    let direct = light.color * (band / PI);
    let hemi = mix(light.ambient_color * 0.55, light.ambient_color * 1.15, surf.basis.n.y * 0.5 + 0.5);
    let rim = pow(clamp(1.0 - max(dot(surf.basis.n, v), 0.0), 0.0, 1.0), 4.0) * 0.18;
    return (direct + hemi) * surf.albedo * surf.ao + light.ambient_color * rim + surf.emissive;
}
