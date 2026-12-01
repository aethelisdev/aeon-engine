// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Forward-Z conservative MIN Hi-Z mip downsample shader (`mip[i] -> mip[i+1]`).
// Includes extra edge taps when the source mip has odd width or height.

@group(0) @binding(0) var src_mip: texture_2d<f32>;
@group(0) @binding(1) var dst_mip: texture_storage_2d<r32float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_downsample_min(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dim = vec2<i32>(textureDimensions(dst_mip));
    let coord = vec2<i32>(gid.xy);
    if coord.x >= dst_dim.x || coord.y >= dst_dim.y {
        return;
    }

    let src_dim = vec2<i32>(textureDimensions(src_mip, 0));
    let max_coord = src_dim - vec2<i32>(1);
    let p = coord * 2;

    let d00 = textureLoad(src_mip, min(p + vec2<i32>(0, 0), max_coord), 0).r;
    let d10 = textureLoad(src_mip, min(p + vec2<i32>(1, 0), max_coord), 0).r;
    let d01 = textureLoad(src_mip, min(p + vec2<i32>(0, 1), max_coord), 0).r;
    let d11 = textureLoad(src_mip, min(p + vec2<i32>(1, 1), max_coord), 0).r;
    var min_d = min(min(d00, d10), min(d01, d11));

    let extra_x = (src_dim.x & 1) != 0 && (coord.x + 1) == dst_dim.x;
    let extra_y = (src_dim.y & 1) != 0 && (coord.y + 1) == dst_dim.y;

    if extra_x {
        min_d = min(min_d, textureLoad(src_mip, min(p + vec2<i32>(2, 0), max_coord), 0).r);
        min_d = min(min_d, textureLoad(src_mip, min(p + vec2<i32>(2, 1), max_coord), 0).r);
    }
    if extra_y {
        min_d = min(min_d, textureLoad(src_mip, min(p + vec2<i32>(0, 2), max_coord), 0).r);
        min_d = min(min_d, textureLoad(src_mip, min(p + vec2<i32>(1, 2), max_coord), 0).r);
    }
    if extra_x && extra_y {
        min_d = min(min_d, textureLoad(src_mip, min(p + vec2<i32>(2, 2), max_coord), 0).r);
    }

    textureStore(dst_mip, coord, vec4<f32>(min_d, 0.0, 0.0, 1.0));
}
