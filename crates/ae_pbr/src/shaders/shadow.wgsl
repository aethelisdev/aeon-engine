// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
// Shadow Depth Pass Shader
// Opaque: depth-only (no fragment output)
// Cutout/Mask: alpha-tested discard fragment shader

const TEX_ALBEDO: u32 = 1u;

struct CascadeUniform {
    matrix: mat4x4<f32>,
}

struct PbrMaterialUniform {
    base_color_factor: vec4<f32>,
    emissive_factor_intensity: vec4<f32>,
    pbr_params: vec4<f32>,
    surface_params: vec4<f32>,
    uv_tiling_offset: vec4<f32>,
    detail_params: vec4<f32>,
    flags: vec4<u32>,
}

@group(0) @binding(0)
var<uniform> cascade: CascadeUniform;

@group(1) @binding(0)
var<uniform> material: PbrMaterialUniform;
@group(1) @binding(1)
var t_albedo: texture_2d<f32>;
@group(1) @binding(8)
var s_material: sampler;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) color: vec3<f32>,
    @location(6) normal: vec3<f32>,
    @location(8) uv: vec2<f32>,
    @location(11) uv1: vec2<f32>,
}

struct InstanceInput {
    @location(2) model_matrix_0: vec4<f32>,
    @location(3) model_matrix_1: vec4<f32>,
    @location(4) model_matrix_2: vec4<f32>,
    @location(5) model_matrix_3: vec4<f32>,
    @location(7) color: vec4<f32>,
}

@vertex
fn vs_shadow(
    @location(0) position: vec3<f32>,
    instance: InstanceInput,
) -> @builtin(position) vec4<f32> {
    let model_matrix = mat4x4<f32>(
        instance.model_matrix_0,
        instance.model_matrix_1,
        instance.model_matrix_2,
        instance.model_matrix_3,
    );
    let world_pos = model_matrix * vec4<f32>(position, 1.0);
    return cascade.matrix * world_pos;
}

struct ShadowCutoutVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv0: vec2<f32>,
    @location(1) uv1: vec2<f32>,
    @location(2) instance_alpha: f32,
}

@vertex
fn vs_shadow_cutout(
    model: VertexInput,
    instance: InstanceInput,
) -> ShadowCutoutVertexOutput {
    var out: ShadowCutoutVertexOutput;
    let model_matrix = mat4x4<f32>(
        instance.model_matrix_0,
        instance.model_matrix_1,
        instance.model_matrix_2,
        instance.model_matrix_3,
    );
    let world_pos = model_matrix * vec4<f32>(model.position, 1.0);
    out.clip_position = cascade.matrix * world_pos;
    out.uv0 = model.uv;
    out.uv1 = model.uv1;
    out.instance_alpha = instance.color.a;
    return out;
}

@fragment
fn fs_shadow_cutout(in: ShadowCutoutVertexOutput) {
    let raw_uv = select(in.uv0, in.uv1, (material.flags.w & TEX_ALBEDO) != 0u);
    let uv_albedo = raw_uv * material.uv_tiling_offset.xy + material.uv_tiling_offset.zw;
    let alpha = in.instance_alpha
        * material.base_color_factor.a
        * textureSample(t_albedo, s_material, uv_albedo).a;
    let cutoff = max(material.surface_params.y, 0.01);
    if alpha < cutoff {
        discard;
    }
}


