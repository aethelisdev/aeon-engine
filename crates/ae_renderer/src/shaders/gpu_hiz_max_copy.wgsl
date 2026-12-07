// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Copies 1x pre-pass Forward-Z depth into mip 0 of the occlusion MAX Hi-Z pyramid (0.0 near .. 1.0 far).

@group(0) @binding(0) var src_depth: texture_depth_2d;
@group(0) @binding(1) var dst_mip: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_hiz_max_copy(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dim = vec2<u32>(textureDimensions(dst_mip));
    if gid.x >= dst_dim.x || gid.y >= dst_dim.y {
        return;
    }
    let src_dim = vec2<i32>(textureDimensions(src_depth, 0));
    let coord = clamp(vec2<i32>(gid.xy), vec2<i32>(0), src_dim - vec2<i32>(1));
    let d = textureLoad(src_depth, coord, 0);
    textureStore(dst_mip, vec2<i32>(gid.xy), vec4<f32>(d, 0.0, 0.0, 1.0));
}
