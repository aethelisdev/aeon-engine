// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

@group(1) @binding(0)
var t_bindless: binding_array<texture_2d<f32>, 128>;

@group(1) @binding(1)
var s_bindless: sampler;

fn sample_ui_texture(uv: vec2<f32>, tex_slot: u32) -> vec4<f32> {
    return textureSample(t_bindless[min(tex_slot, 127u)], s_bindless, uv);
}
