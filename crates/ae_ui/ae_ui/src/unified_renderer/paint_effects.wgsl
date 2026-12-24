// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Analytical multi-stop gradients (linear, radial, conic), gradient-filled text (bitmap + MTSDF),
// outer box shadows, centered glows, and inset inner shadows sharing the unified SDF/stencil stack.

struct PaintUniforms {
    view_proj: mat4x4<f32>,
    mask_inv_row0: array<vec4<f32>, 4>,
    mask_inv_row1: array<vec4<f32>, 4>,
    mask_shape: array<vec4<f32>, 4>,
    mask_meta: vec4<f32>,
    // [paint_mode (0=grad_quad, 1=outer_shadow, 2=inner_shadow, 3=grad_text), corner_radius, border_width, stop_count]
    mode_params: vec4<f32>,
    // [host_half_w, host_half_h, blur_radius, spread]
    box_params: vec4<f32>,
    // [offset_x, offset_y, grad_kind (0=linear, 1=radial, 2=conic), grad_angle_rad]
    grad_params: vec4<f32>,
    // [center_u, center_v, radial_radius, aspect_w_over_h]
    grad_center: vec4<f32>,
    stop_offsets_0: vec4<f32>,
    stop_offsets_1: vec4<f32>,
    stop_colors: array<vec4<f32>, 8>,
    border_color: vec4<f32>,
    shadow_color: vec4<f32>,
    gamut_row0: vec4<f32>,
    gamut_row1: vec4<f32>,
    gamut_row2: vec4<f32>,
    hdr_params: vec4<f32>,
};

@group(0) @binding(0)
var<uniform> u_paint: PaintUniforms;

@group(1) @binding(0)
var t_atlas: texture_2d<f32>;

@group(1) @binding(1)
var s_atlas: sampler;

struct PaintVertexIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) local_pos: vec2<f32>,
    @location(3) grad_uv: vec2<f32>,
    @location(4) glyph_meta: vec4<f32>,
    @location(5) outline_color: vec4<f32>,
    @location(6) sdf_params: vec4<f32>,
};

struct PaintVertexOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local_pos: vec2<f32>,
    @location(2) grad_uv: vec2<f32>,
    @location(3) glyph_meta: vec4<f32>,
    @location(4) outline_color: vec4<f32>,
    @location(5) sdf_params: vec4<f32>,
    @location(6) logical_pos: vec2<f32>,
};

const TAU: f32 = 6.283185307179586;

@vertex
fn vs_main(v: PaintVertexIn) -> PaintVertexOut {
    var out: PaintVertexOut;
    out.clip_pos = u_paint.view_proj * vec4<f32>(v.pos, 0.0, 1.0);
    out.uv = v.uv;
    out.local_pos = v.local_pos;
    out.grad_uv = v.grad_uv;
    out.glyph_meta = v.glyph_meta;
    out.outline_color = v.outline_color;
    out.sdf_params = v.sdf_params;
    out.logical_pos = v.pos;
    return out;
}

fn sd_mask_slot(logical_pos: vec2<f32>, idx: u32) -> f32 {
    return sd_mask_shape_from_params(
        logical_pos,
        u_paint.mask_inv_row0[idx],
        u_paint.mask_inv_row1[idx],
        u_paint.mask_shape[idx],
    );
}

fn eval_sdf_mask_coverage(logical_pos: vec2<f32>) -> f32 {
    let count = min(u32(max(u_paint.mask_meta.x, 0.0) + 0.5), 4u);
    if (count == 0u) {
        return 1.0;
    }
    var cov = 1.0;
    for (var i: u32 = 0u; i < count; i = i + 1u) {
        let d = sd_mask_slot(logical_pos, i);
        let aa = max(fwidth(d), 0.75);
        cov = cov * (1.0 - smoothstep(-aa * 0.5, aa * 0.5, d));
    }
    return cov;
}

fn get_stop_offset(idx: u32) -> f32 {
    if (idx < 4u) {
        return u_paint.stop_offsets_0[idx];
    }
    return u_paint.stop_offsets_1[idx - 4u];
}

fn sample_gradient(grad_uv: vec2<f32>) -> vec4<f32> {
    let kind = u_paint.grad_params.z;
    var t = 0.0;
    if (kind < 0.5) {
        // Linear: 0 deg = left-to-right (+X), 90 deg = top-to-bottom (+Y).
        let ang = u_paint.grad_params.w;
        let dir = vec2<f32>(cos(ang), sin(ang));
        let p = grad_uv - vec2<f32>(0.5, 0.5);
        let span = abs(dir.x) + abs(dir.y);
        t = clamp(dot(p, dir) / max(span, 1e-4) + 0.5, 0.0, 1.0);
    } else if (kind < 1.5) {
        // Radial: normalized relative to half the smaller extent.
        let center = u_paint.grad_center.xy;
        let aspect = max(u_paint.grad_center.w, 1e-4);
        var delta = (grad_uv - center) * 2.0;
        if (aspect >= 1.0) {
            delta.x = delta.x * aspect;
        } else {
            delta.y = delta.y / aspect;
        }
        let radius = max(u_paint.grad_center.z, 1e-3);
        t = clamp(length(delta) / radius, 0.0, 1.0);
    } else {
        // Conic: clockwise from start_angle_deg where 0 deg = +X right.
        let center = u_paint.grad_center.xy;
        let delta = grad_uv - center;
        let angle = atan2(delta.y, delta.x) - u_paint.grad_params.w;
        t = fract(angle / TAU + 10.0);
    }

    let count = min(u32(max(u_paint.mode_params.w, 1.0) + 0.5), 8u);
    if (count <= 1u) {
        return u_paint.stop_colors[0];
    }
    if (t <= get_stop_offset(0u)) {
        return u_paint.stop_colors[0];
    }
    for (var i: u32 = 1u; i < count; i = i + 1u) {
        let prev_off = get_stop_offset(i - 1u);
        let cur_off = get_stop_offset(i);
        if (t <= cur_off) {
            let span = max(cur_off - prev_off, 1e-5);
            let f = clamp((t - prev_off) / span, 0.0, 1.0);
            return mix(u_paint.stop_colors[i - 1u], u_paint.stop_colors[i], f);
        }
    }
    return u_paint.stop_colors[count - 1u];
}

// Smooth approximation of error-function Gaussian box shadow falloff (zero overflow/banding).
fn shadow_falloff(d: f32, blur_radius: f32) -> f32 {
    if (blur_radius <= 0.25) {
        return 1.0 - smoothstep(-0.5, 0.5, d);
    }
    let sigma = blur_radius * 0.5;
    let x = d / (sigma * 1.41421356);
    let exponent = clamp(2.3 * x, -40.0, 40.0);
    return 1.0 / (1.0 + exp(exponent));
}

@fragment
fn fs_main(in: PaintVertexOut) -> @location(0) vec4<f32> {
    let mask_cov = eval_sdf_mask_coverage(in.logical_pos);
    if (mask_cov <= 0.001) {
        discard;
    }

    let mode = u_paint.mode_params.x;
    let corner_r = u_paint.mode_params.y;
    let border_w = u_paint.mode_params.z;
    let half_ext = u_paint.box_params.xy;
    let blur_r = u_paint.box_params.z;
    let spread = u_paint.box_params.w;
    let offset = u_paint.grad_params.xy;

    // Mode 0: Multi-stop analytical gradient rounded quad + optional border.
    if (mode < 0.5) {
        let fill_rgba = sample_gradient(in.grad_uv);
        let fill_pm = vec4<f32>(fill_rgba.rgb * fill_rgba.a, fill_rgba.a);
        let d = sd_rounded_box(in.local_pos, half_ext, corner_r);
        let aa = max(fwidth(d), 0.75);
        let outer_cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d);
        if (border_w > 0.0) {
            let inner_cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d + border_w);
            let stroke_pm = vec4<f32>(
                u_paint.border_color.rgb * u_paint.border_color.a,
                u_paint.border_color.a,
            );
            return apply_hdr_output(mix(stroke_pm, fill_pm, inner_cov) * outer_cov * mask_cov, u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
        }
        return apply_hdr_output(fill_pm * outer_cov * mask_cov, u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
    }

    // Mode 1: Outer box shadow / centered glow.
    if (mode < 1.5) {
        let shadow_half = half_ext + vec2<f32>(spread, spread);
        let shadow_r = max(corner_r + spread, 0.0);
        let d_shadow = sd_rounded_box(in.local_pos - offset, shadow_half, shadow_r);
        let cov = shadow_falloff(d_shadow, blur_r) * u_paint.shadow_color.a * mask_cov;
        if (cov <= 0.0005) {
            discard;
        }
        return apply_hdr_output(vec4<f32>(u_paint.shadow_color.rgb * cov, cov), u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
    }

    // Mode 2: Inner inset shadow strictly clipped inside host rounded box.
    if (mode < 2.5) {
        let d_host = sd_rounded_box(in.local_pos, half_ext, corner_r);
        let aa = max(fwidth(d_host), 0.75);
        let host_cov = 1.0 - smoothstep(-aa * 0.5, aa * 0.5, d_host);
        if (host_cov <= 0.001) {
            discard;
        }
        let cutout_half = max(half_ext - vec2<f32>(spread, spread), vec2<f32>(0.0, 0.0));
        let cutout_r = max(corner_r - spread, 0.0);
        let d_cutout = sd_rounded_box(in.local_pos - offset, cutout_half, cutout_r);
        let inside_cov = shadow_falloff(d_cutout, blur_r);
        let shadow_cov = (1.0 - inside_cov) * host_cov * u_paint.shadow_color.a * mask_cov;
        if (shadow_cov <= 0.0005) {
            discard;
        }
        return apply_hdr_output(vec4<f32>(u_paint.shadow_color.rgb * shadow_cov, shadow_cov), u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
    }

    // Mode 3: Gradient-filled text run (HintedBitmap alpha + MTSDF glyph/outline/shadow).
    let tex_sample = textureSample(t_atlas, s_atlas, in.uv);
    let grad_rgba = sample_gradient(in.grad_uv);
    let glyph_alpha = in.glyph_meta.z;
    let glyph_mode = in.glyph_meta.x;

    // MTSDF soft drop-shadow / underlay pass keeps original shadow tint.
    if (glyph_mode < -1.5) {
        let screen_px_range = compute_msdf_screen_px_range(in.uv, in.sdf_params.xy);
        let sd_true = (tex_sample.a - EDGE_THRESHOLD) + in.sdf_params.z;
        let soft = max(in.sdf_params.w, 0.5);
        let cov = smoothstep(-soft, soft, screen_px_range * sd_true + 0.5);
        let a = in.outline_color.a * cov * mask_cov;
        return apply_hdr_output(vec4<f32>(in.outline_color.rgb * a, a), u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
    }

    // MTSDF crisp glyph fill colored by gradient + optional outline stroke.
    if (glyph_mode < -0.5) {
        let screen_px_range = compute_msdf_screen_px_range(in.uv, in.sdf_params.xy);
        let msd = median3(tex_sample.r, tex_sample.g, tex_sample.b);
        let sd = msd - EDGE_THRESHOLD;
        let fill_cov = clamp(screen_px_range * sd + 0.5, 0.0, 1.0);
        let fill_a = grad_rgba.a * glyph_alpha;
        let fill_pm = vec4<f32>(grad_rgba.rgb * fill_a, fill_a);
        let outline_norm = in.sdf_params.z;
        if (outline_norm > 0.0001) {
            let outer_cov = clamp(screen_px_range * (sd + outline_norm) + 0.5, 0.0, 1.0);
            let stroke_pm = vec4<f32>(
                in.outline_color.rgb * in.outline_color.a,
                in.outline_color.a,
            );
            return apply_hdr_output(mix(stroke_pm, fill_pm, fill_cov) * outer_cov * mask_cov, u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
        }
        return apply_hdr_output(fill_pm * fill_cov * mask_cov, u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
    }

    // Full-color bitmap emoji (COLR/CBDT/sbix) preserves texture RGBA modulated by opacity.
    if (glyph_mode > 1.5) {
        let a = tex_sample.a * glyph_alpha * mask_cov;
        return apply_hdr_output(vec4<f32>(tex_sample.rgb * a, a), u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
    }

    // Hinted bitmap drop shadow preserves explicit shadow tint instead of sampling gradient.
    if (glyph_mode > 0.5) {
        let a = in.outline_color.a * tex_sample.a * mask_cov;
        return apply_hdr_output(vec4<f32>(in.outline_color.rgb * a, a), u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
    }

    // Hinted bitmap alpha mask colored by analytical gradient.
    let a = grad_rgba.a * glyph_alpha * tex_sample.a * mask_cov;
    return apply_hdr_output(vec4<f32>(grad_rgba.rgb * a, a), u_paint.gamut_row0, u_paint.gamut_row1, u_paint.gamut_row2, u_paint.hdr_params);
}
