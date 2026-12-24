// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

@group(1) @binding(0)
var t_diffuse: texture_2d<f32>;

@group(1) @binding(1)
var s_diffuse: sampler;

fn sample_ui_texture(uv: vec2<f32>, tex_slot: u32) -> vec4<f32> {
    let _unused = tex_slot;
    return textureSample(t_diffuse, s_diffuse, uv);
}
