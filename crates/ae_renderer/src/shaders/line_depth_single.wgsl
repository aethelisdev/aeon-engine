// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Single-sample scene depth binding used when msaa_samples == 1 or a resolved 1x depth prepass exists.

@group(3) @binding(3) var scene_depth: texture_depth_2d;

fn line_scene_depth_dimensions() -> vec2<i32> {
    return vec2<i32>(textureDimensions(scene_depth));
}

fn line_load_scene_depth(px: vec2<i32>) -> f32 {
    return textureLoad(scene_depth, px, 0);
}
