// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Sparse GPU scene delta scatter kernel copying staged per-entity Instance and GpuInstanceMeta
// updates directly into persistent storage buffers at non-contiguous GpuInstanceSlot indices.

struct GpuInstance {
    model_col0: vec4<f32>,
    model_col1: vec4<f32>,
    model_col2: vec4<f32>,
    model_col3: vec4<f32>,
    color: vec4<f32>,
    emissive: vec4<f32>,
}

struct GpuInstanceMeta {
    bounding_sphere: vec4<f32>,
    material_id: u32,
    probe_id: u32,
    mesh_id: u32,
    flags: u32,
}

struct ScatterUniform {
    update_count: u32,
    dst_capacity: u32,
    _pad0: u32,
    _pad1: u32,
}

@group(0) @binding(0) var<uniform> params: ScatterUniform;
@group(0) @binding(1) var<storage, read> src_slots: array<u32>;
@group(0) @binding(2) var<storage, read> src_instances: array<GpuInstance>;
@group(0) @binding(3) var<storage, read> src_metas: array<GpuInstanceMeta>;
@group(0) @binding(4) var<storage, read_write> dst_instances: array<GpuInstance>;
@group(0) @binding(5) var<storage, read_write> dst_metas: array<GpuInstanceMeta>;

@compute @workgroup_size(64, 1, 1)
fn cs_scatter(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_wgs: vec3<u32>,
) {
    let idx = gid.y * (num_wgs.x * 64u) + gid.x;
    if idx >= params.update_count {
        return;
    }
    let dst_slot = src_slots[idx];
    if dst_slot >= params.dst_capacity {
        return;
    }
    dst_instances[dst_slot] = src_instances[idx];
    dst_metas[dst_slot] = src_metas[idx];
}
