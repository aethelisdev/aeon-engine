// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
// Indirect Shadow Depth Pass Shader (GPU-driven storage instance & visible ID buffers)

struct CascadeUniform {
    matrix: mat4x4<f32>,
}

struct ShadowGpuInstance {
    model_matrix_0: vec4<f32>,
    model_matrix_1: vec4<f32>,
    model_matrix_2: vec4<f32>,
    model_matrix_3: vec4<f32>,
    color: vec4<f32>,
    emissive: vec4<f32>,
}

@group(0) @binding(0)
var<uniform> cascade: CascadeUniform;

@group(1) @binding(0)
var<storage, read> shadow_gpu_instances: array<ShadowGpuInstance>;
@group(1) @binding(1)
var<storage, read> shadow_visible_ids: array<u32>;

@vertex
fn vs_shadow_indirect(
    @location(0) position: vec3<f32>,
    @builtin(instance_index) instance_idx: u32,
) -> @builtin(position) vec4<f32> {
    if instance_idx >= arrayLength(&shadow_visible_ids) {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let slot = shadow_visible_ids[instance_idx];
    if slot >= arrayLength(&shadow_gpu_instances) {
        return vec4<f32>(0.0, 0.0, 2.0, 1.0);
    }
    let inst = shadow_gpu_instances[slot];
    let model_matrix = mat4x4<f32>(
        inst.model_matrix_0,
        inst.model_matrix_1,
        inst.model_matrix_2,
        inst.model_matrix_3,
    );
    return cascade.matrix * (model_matrix * vec4<f32>(position, 1.0));
}
