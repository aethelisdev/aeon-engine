// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Multisampled scene depth binding used when msaa_samples > 1 (default MSAA = 4) without a 1x copy.

@group(3) @binding(3) var scene_depth_ms: texture_depth_multisampled_2d;

fn line_scene_depth_dimensions() -> vec2<i32> {
    return vec2<i32>(textureDimensions(scene_depth_ms));
}

fn line_load_scene_depth(px: vec2<i32>) -> f32 {
    // Standard-Z (CompareFunction::Less): select the closest depth sample across all MSAA
    // sub-samples so silhouettes never leak background depth and produce 1 px bright edge halos.
    let sample_count = textureNumSamples(scene_depth_ms);
    var closest = textureLoad(scene_depth_ms, px, 0);
    for (var s: u32 = 1u; s < sample_count; s = s + 1u) {
        closest = min(closest, textureLoad(scene_depth_ms, px, i32(s)));
    }
    return closest;
}
