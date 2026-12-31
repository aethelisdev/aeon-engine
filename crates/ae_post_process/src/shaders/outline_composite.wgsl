// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    var out: VertexOutput;
    let x = f32(i32(vertex_index & 1u) * 4 - 1);
    let y = f32(i32(vertex_index & 2u) * 2 - 1);
    out.position = vec4<f32>(x, y, 0.0, 1.0);
    out.uv = vec2<f32>((x + 1.0) * 0.5, 1.0 - (y + 1.0) * 0.5);
    return out;
}

@group(0) @binding(0) var mask_texture: texture_2d<f32>;
@group(0) @binding(1) var mask_sampler: sampler;

struct OutlineUniforms {
    viewport_size: vec2<f32>,
    _padding: vec2<f32>,
    primary_color: vec4<f32>,
    secondary_color: vec4<f32>,
};
@group(0) @binding(2) var<uniform> uniforms: OutlineUniforms;

struct TapResult {
    sel: f32,
    edge: f32,
};

fn sample_tap(uv: vec2<f32>, texel_size: vec2<f32>, offset: vec2<f32>, center_id: f32, weight: f32) -> TapResult {
    let n = textureSampleLevel(mask_texture, mask_sampler, uv + offset * texel_size, 0.0);
    let edge = select(0.0, weight, abs(n.g - center_id) > 0.002);
    return TapResult(n.r, edge);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let texel_size = vec2<f32>(1.0 / uniforms.viewport_size.x, 1.0 / uniforms.viewport_size.y);
    let center = textureSampleLevel(mask_texture, mask_sampler, in.uv, 0.0);
    let center_sel = center.r;
    let center_id = center.g;

    var max_sel: f32 = center_sel;
    var has_primary: bool = center_sel > 0.75;
    var edge_weight: f32 = 0.0;

    // 16-tap dual-ring kernel with explicit constant offsets and explicit LOD 0 so HLSL FXC
    // avoids local array indexing and implicit-derivative errors inside loops.
    var t = sample_tap(in.uv, texel_size, vec2<f32>(0.0, -0.75), center_id, 1.4);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(0.0, 0.75), center_id, 1.4);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(-0.75, 0.0), center_id, 1.4);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(0.75, 0.0), center_id, 1.4);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;

    t = sample_tap(in.uv, texel_size, vec2<f32>(1.40, 0.0), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(1.212, 0.70), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(0.70, 1.212), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(0.0, 1.40), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(-0.70, 1.212), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(-1.212, 0.70), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(-1.40, 0.0), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(-1.212, -0.70), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(-0.70, -1.212), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(0.0, -1.40), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(0.70, -1.212), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;
    t = sample_tap(in.uv, texel_size, vec2<f32>(1.212, -0.70), center_id, 0.8);
    max_sel = max(max_sel, t.sel); has_primary = has_primary || t.sel > 0.75; edge_weight += t.edge;

    if (edge_weight > 0.8 && max_sel > 0.05) {
        let coverage = smoothstep(0.8, 6.5, edge_weight);
        let alpha = clamp(coverage * 1.05, 0.0, 1.0);
        let outline_color = select(uniforms.secondary_color, uniforms.primary_color, has_primary);
        return vec4<f32>(outline_color.rgb, alpha * outline_color.a);
    }

    discard;
}
