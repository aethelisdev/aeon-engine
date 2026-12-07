// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

fn eval_channel_uv(
    uv0: vec2<f32>,
    uv1: vec2<f32>,
    channel_bit: u32,
    mat: PbrMaterialUniform,
) -> vec2<f32> {
    let raw_uv = select(uv0, uv1, (mat.flags.w & channel_bit) != 0u);
    return raw_uv * mat.uv_tiling_offset.xy + mat.uv_tiling_offset.zw;
}

// Samples all 7 PBR material maps (with per-slot TEXCOORD_0/TEXCOORD_1 routing) and derivative variance.
fn sample_surface_textures(
    uv0: vec2<f32>,
    uv1: vec2<f32>,
    world_normal: vec3<f32>,
    mat: PbrMaterialUniform,
) -> SurfaceTextureSamples {
    let uv_albedo = eval_channel_uv(uv0, uv1, TEX_ALBEDO, mat);
    let uv_normal = eval_channel_uv(uv0, uv1, TEX_NORMAL, mat);
    let uv_mr = eval_channel_uv(uv0, uv1, TEX_METALLIC_ROUGHNESS, mat);
    let uv_ao = eval_channel_uv(uv0, uv1, TEX_AO, mat);
    let uv_emissive = eval_channel_uv(uv0, uv1, TEX_EMISSIVE, mat);
    let detail_uv = uv_albedo * max(mat.detail_params.y, 0.01);

    let dndu = dpdx(world_normal);
    let dndv = dpdy(world_normal);

    var s: SurfaceTextureSamples;
    s.uv = uv_albedo;
    s.albedo_tex = textureSample(t_albedo, s_material, uv_albedo);
    s.normal_tex = textureSample(t_normal, s_material, uv_normal).xyz * 2.0 - vec3<f32>(1.0);
    s.mr_tex = textureSample(t_metallic_roughness, s_material, uv_mr);
    s.ao_tex = textureSample(t_ao, s_material, uv_ao).r;
    s.emissive_tex = textureSample(t_emissive, s_material, uv_emissive).rgb;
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

fn pbr_interleaved_gradient_noise(px: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(px, vec2<f32>(0.06711056, 0.00583715))));
}

fn vogel_disk_sample(sample_idx: u32, sample_count: u32, phi: f32) -> vec2<f32> {
    let golden_angle = 2.39996323;
    let r = sqrt((f32(sample_idx) + 0.5) / f32(sample_count));
    let theta = f32(sample_idx) * golden_angle + phi;
    return vec2<f32>(cos(theta), sin(theta)) * r;
}

fn sample_shadow_fixed_pcf(
    uv: vec2<f32>,
    cascade_idx: i32,
    compare_depth: f32,
    texel_size: vec2<f32>,
) -> f32 {
    let r = light_space.pcf_radius;
    var shadow_sum = 0.0;
    var sample_count = 0.0;

    for (var x: i32 = -r; x <= r; x = x + 1) {
        for (var y: i32 = -r; y <= r; y = y + 1) {
            let offset = vec2<f32>(f32(x), f32(y)) * texel_size;
            shadow_sum += textureSampleCompareLevel(
                shadow_map,
                shadow_sampler,
                uv + offset,
                cascade_idx,
                compare_depth,
            );
            sample_count += 1.0;
        }
    }

    return shadow_sum / max(sample_count, 1.0);
}

fn sample_shadow_pcss_vogel(
    uv: vec2<f32>,
    cascade_idx: i32,
    compare_depth: f32,
    dim: vec2<f32>,
    texel_size: vec2<f32>,
    clip_xy: vec2<f32>,
) -> f32 {
    let light_size = clamp(light_space.pcss_params.x, 0.001, 0.15);
    let max_penumbra_texels = clamp(light_space.pcss_params.y, 4.0, 32.0);
    let phi = 2.0 * PI * pbr_interleaved_gradient_noise(clip_xy);
    let search_radius_uv = texel_size * (max_penumbra_texels * 0.75);
    let max_texel = vec2<i32>(dim) - 1;

    var blocker_sum = 0.0;
    var blocker_count = 0u;
    for (var i: u32 = 0u; i < 12u; i = i + 1u) {
        let tap_uv = clamp(uv + vogel_disk_sample(i, 12u, phi) * search_radius_uv, vec2<f32>(0.0), vec2<f32>(1.0));
        let tap_px = clamp(vec2<i32>(tap_uv * dim), vec2<i32>(0), max_texel);
        let blocker_depth = textureLoad(shadow_map, tap_px, cascade_idx, 0);
        if blocker_depth < compare_depth {
            blocker_sum += blocker_depth;
            blocker_count += 1u;
        }
    }

    if blocker_count == 0u {
        return 1.0;
    }

    let avg_blocker_depth = blocker_sum / f32(blocker_count);
    let depth_delta = max(compare_depth - avg_blocker_depth, 0.0);
    // Orthographic cascade half-width R_i cancels across cascades:
    // W_uv = (h_world * light_tan) / (2 * R_i) = 2.5 * light_tan * (d_receiver - d_blocker).
    let raw_penumbra_uv = 2.5 * light_size * depth_delta;
    let penumbra_uv = clamp(
        vec2<f32>(raw_penumbra_uv),
        texel_size,
        texel_size * max_penumbra_texels,
    );

    var shadow_sum = 0.0;
    for (var i: u32 = 0u; i < 16u; i = i + 1u) {
        let offset = vogel_disk_sample(i, 16u, phi) * penumbra_uv;
        shadow_sum += textureSampleCompareLevel(
            shadow_map,
            shadow_sampler,
            uv + offset,
            cascade_idx,
            compare_depth,
        );
    }

    return shadow_sum / 16.0;
}

fn sample_shadow(world_pos: vec3<f32>, clip_xy: vec2<f32>) -> f32 {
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

    let cascade_bias_mult = array<f32, 4>(1.0, 1.5, 2.2, 3.0);
    let bias = light_space.shadow_bias * cascade_bias_mult[cascade_idx];
    let compare_depth = current_depth - bias;
    let dim = vec2<f32>(textureDimensions(shadow_map));
    let texel_size = 1.0 / max(dim, vec2<f32>(1.0));
    let uv = vec2<f32>(uv_x, uv_y);

    let use_pcss = (has_feature(FEATURE_PCSS_SHADOWS) || light_space.pcss_params.z > 0.5)
        && pbr_config.quality_tier <= TIER_HIGH
        && light_space.pcf_radius > 0;
    if use_pcss {
        return sample_shadow_pcss_vogel(uv, cascade_idx, compare_depth, dim, texel_size, clip_xy);
    }

    return sample_shadow_fixed_pcf(uv, cascade_idx, compare_depth, texel_size);
}

fn evaluate_exponential_height_fog(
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
    let base_h = light.height_fog_params.y;
    let h0 = max(cam_pos.y - base_h, -200.0);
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

fn build_surface_properties(
    in: VertexOutput,
    samples: SurfaceTextureSamples,
    mat: PbrMaterialUniform,
    front_facing: bool,
) -> SurfaceProperties {
    var p: SurfaceProperties;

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
                vec3<f32>(samples.normal_tex.xy * n_scale, max(samples.normal_tex.z, 1e-4)),
                vec3<f32>(0.0, 0.0, 1.0),
            );
        }
        if use_detail && has_detail_normal {
            let d_scale = clamp(mat.detail_params.z, 0.0, 2.0);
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

    var albedo = in.color.rgb * mat.base_color_factor.rgb * samples.albedo_tex.rgb;
    if use_detail && (mat.flags.y & TEX_DETAIL_ALBEDO) != 0u {
        albedo *= samples.detail_albedo_tex;
    }
    p.albedo = max(albedo, vec3<f32>(0.0));

    let has_emissive_tex = (mat.flags.y & TEX_EMISSIVE) != 0u;
    let em_tex = select(vec3<f32>(1.0), samples.emissive_tex, has_emissive_tex);
    let mat_em = em_tex * mat.emissive_factor_intensity.rgb * mat.emissive_factor_intensity.w;
    p.emissive = in.emissive + mat_em;

    let has_mr_tex = (mat.flags.y & TEX_METALLIC_ROUGHNESS) != 0u;
    p.metallic = clamp(select(mat.pbr_params.x, mat.pbr_params.x * samples.mr_tex.b, has_mr_tex), 0.0, 1.0);
    var roughness = clamp(select(mat.pbr_params.y, mat.pbr_params.y * samples.mr_tex.g, has_mr_tex), 0.04, 1.0);

    if has_feature(FEATURE_SPECULAR_AA) && pbr_config.quality_tier <= TIER_MEDIUM {
        let kernel_r2 = min(2.0 * samples.normal_variance, 0.18);
        let alpha = roughness * roughness;
        let filtered_alpha = sqrt(clamp(alpha * alpha + kernel_r2, 2.56e-6, 1.0));
        roughness = clamp(sqrt(filtered_alpha), 0.04, 1.0);
    }
    p.roughness = roughness;

    let reflectance = clamp(mat.pbr_params.z, 0.0, 1.0);
    let dielectric_f0 = vec3<f32>(0.16 * reflectance * reflectance);
    p.f0 = mix(dielectric_f0, p.albedo, p.metallic);
    p.f90 = clamp(dot(p.f0, vec3<f32>(16.5)), 0.0, 1.0);

    let ao_strength = clamp(mat.pbr_params.w, 0.0, 1.0);
    let ao_tex = select(1.0, samples.ao_tex, (mat.flags.y & TEX_AO) != 0u);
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

    p.clear_coat = clamp(mat.surface_params.z, 0.0, 1.0);
    p.clear_coat_roughness = clamp(mat.surface_params.w, 0.04, 1.0);
    p.anisotropy = clamp(mat.detail_params.x, -0.99, 0.99);
    p.shading_model = mat.flags.x;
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
    mat: PbrMaterialUniform,
    front_facing: bool,
) -> vec3<f32> {
    let surf = build_surface_properties(in, samples, mat, front_facing);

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

    let shadow = sample_shadow(in.world_pos, in.clip_position.xy);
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

    // When Stage 6 volumetric fog runs post-resolve, skip analytical height fog here to avoid double-fogging.
    let volumetric_handles_fog = has_feature(FEATURE_VOLUMETRIC_FOG) && pbr_config.quality_tier <= TIER_HIGH;
    if !volumetric_handles_fog {
        color_out = evaluate_exponential_height_fog(color_out, in.world_pos, camera.camera_pos.xyz);
    }

    return max(color_out, vec3<f32>(0.0));
}

@fragment
fn fs_main(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let mat = resolve_active_material(in.material_idx);
    let samples = sample_surface_textures(in.uv, in.uv1, in.world_normal, mat);
    let alpha = clamp(in.color.a * mat.base_color_factor.a * samples.albedo_tex.a, 0.0, 1.0);
    return vec4<f32>(shade_pbr_surface(in, samples, mat, front_facing), alpha);
}

@fragment
fn fs_cutout(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let mat = resolve_active_material(in.material_idx);
    let samples = sample_surface_textures(in.uv, in.uv1, in.world_normal, mat);
    let alpha = in.color.a * mat.base_color_factor.a * samples.albedo_tex.a;
    let cutoff = max(mat.surface_params.y, 0.01);
    if alpha < cutoff {
        discard;
    }
    return vec4<f32>(shade_pbr_surface(in, samples, mat, front_facing), 1.0);
}

@fragment
fn fs_transparent(in: VertexOutput, @builtin(front_facing) front_facing: bool) -> @location(0) vec4<f32> {
    let mat = resolve_active_material(in.material_idx);
    let samples = sample_surface_textures(in.uv, in.uv1, in.world_normal, mat);
    let alpha = in.color.a * mat.base_color_factor.a * samples.albedo_tex.a;
    if alpha < 0.05 {
        discard;
    }
    return vec4<f32>(shade_pbr_surface(in, samples, mat, front_facing), alpha);
}

@fragment
fn fs_wireframe(in: VertexOutput) -> @location(0) vec4<f32> {
    // Unshaded high-contrast edge tint preserving entity color without bloom overflow
    let wire_accent = vec3<f32>(0.22, 0.84, 0.98);
    let base = mix(in.color.rgb, wire_accent, 0.40);
    let wire_rgb = clamp(max(base, vec3<f32>(0.18, 0.24, 0.28)), vec3<f32>(0.0), vec3<f32>(0.96));
    return vec4<f32>(wire_rgb, 1.0);
}
