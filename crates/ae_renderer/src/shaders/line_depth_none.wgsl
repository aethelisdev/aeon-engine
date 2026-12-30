// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Depth-free variant used by depth-writing Opaque and Cutout pipelines so the active
// scene depth attachment is never simultaneously bound for shader reading.

fn line_scene_depth_dimensions() -> vec2<i32> {
    return vec2<i32>(0, 0);
}

fn line_load_scene_depth(_px: vec2<i32>) -> f32 {
    return 1.0;
}
