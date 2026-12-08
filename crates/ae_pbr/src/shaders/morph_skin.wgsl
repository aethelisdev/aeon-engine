// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// Unified MorphTarget + Linear Blend Skinning compute pass updating PBR `Vertex` buffers
// in place on the GPU (stride = 17 f32 / 68 bytes matching `ae_mesh::Vertex`).

struct MorphSkinParams {
    vertex_count: u32,
    morph_count: u32,
    joint_count: u32,
    apply_skinning: u32,
}

struct GpuSkinVertex {
    bind_position: vec4<f32>,
    bind_normal: vec4<f32>,
    bind_tangent: vec4<f32>,
    joint_indices: vec4<u32>,
    joint_weights: vec4<f32>,
}

struct GpuMorphDelta {
    pos_delta: vec4<f32>,
    normal_delta: vec4<f32>,
}

@group(0) @binding(0) var<uniform> params: MorphSkinParams;
@group(0) @binding(1) var<storage, read> bind_vertices: array<GpuSkinVertex>;
@group(0) @binding(2) var<storage, read> morph_deltas: array<GpuMorphDelta>;
@group(0) @binding(3) var<storage, read> morph_weights: array<f32>;
@group(0) @binding(4) var<storage, read> joint_matrices: array<mat4x4<f32>>;
@group(0) @binding(5) var<storage, read_write> out_vertex_floats: array<f32>;

@compute @workgroup_size(64)
fn cs_morph_skin(@builtin(global_invocation_id) gid: vec3<u32>) {
    let v_idx = gid.x;
    if v_idx >= params.vertex_count {
        return;
    }

    let bv = bind_vertices[v_idx];
    var pos = bv.bind_position.xyz;
    var norm = bv.bind_normal.xyz;

    // Step 1 (MORPH): Apply active blend-shape displacements in bind space.
    for (var m = 0u; m < params.morph_count; m = m + 1u) {
        let w = morph_weights[m];
        if abs(w) > 1e-6 {
            let d = morph_deltas[m * params.vertex_count + v_idx];
            pos = pos + d.pos_delta.xyz * w;
            norm = norm + d.normal_delta.xyz * w;
        }
    }

    let norm_len = length(norm);
    if norm_len > 1e-6 {
        norm = norm / norm_len;
    }

    var final_pos = pos;
    var final_norm = norm;
    var final_tan = bv.bind_tangent.xyz;

    // Step 2 (SKIN): Linear-blend up to 4 skeletal joint matrices when skinning is active.
    if params.apply_skinning != 0u {
        let jw = bv.joint_weights;
        let w_sum = jw.x + jw.y + jw.z + jw.w;
        if w_sum >= 0.001 {
            let ji = bv.joint_indices;
            var skin_mat = mat4x4<f32>(
                vec4<f32>(0.0, 0.0, 0.0, 0.0),
                vec4<f32>(0.0, 0.0, 0.0, 0.0),
                vec4<f32>(0.0, 0.0, 0.0, 0.0),
                vec4<f32>(0.0, 0.0, 0.0, 0.0),
            );
            let ident = mat4x4<f32>(
                vec4<f32>(1.0, 0.0, 0.0, 0.0),
                vec4<f32>(0.0, 1.0, 0.0, 0.0),
                vec4<f32>(0.0, 0.0, 1.0, 0.0),
                vec4<f32>(0.0, 0.0, 0.0, 1.0),
            );
            for (var s = 0u; s < 4u; s = s + 1u) {
                let weight_s = jw[s];
                if weight_s > 0.0 {
                    let j_slot = ji[s];
                    var m_joint = ident;
                    if j_slot < params.joint_count {
                        m_joint = joint_matrices[j_slot];
                    }
                    skin_mat = skin_mat + m_joint * weight_s;
                }
            }
            final_pos = (skin_mat * vec4<f32>(pos, 1.0)).xyz;
            final_norm = (skin_mat * vec4<f32>(norm, 0.0)).xyz;
            let fn_len = length(final_norm);
            if fn_len > 1e-6 {
                final_norm = final_norm / fn_len;
            }
            final_tan = (skin_mat * vec4<f32>(bv.bind_tangent.xyz, 0.0)).xyz;
        }
    }

    // Orthonormalize tangent against final surface normal via Gram-Schmidt.
    var ortho_tan = final_tan - final_norm * dot(final_norm, final_tan);
    let tan_len = length(ortho_tan);
    if tan_len > 1e-6 {
        ortho_tan = ortho_tan / tan_len;
    } else {
        ortho_tan = bv.bind_tangent.xyz;
    }

    let base = v_idx * 17u;
    out_vertex_floats[base + 0u] = final_pos.x;
    out_vertex_floats[base + 1u] = final_pos.y;
    out_vertex_floats[base + 2u] = final_pos.z;
    out_vertex_floats[base + 6u] = final_norm.x;
    out_vertex_floats[base + 7u] = final_norm.y;
    out_vertex_floats[base + 8u] = final_norm.z;
    out_vertex_floats[base + 11u] = ortho_tan.x;
    out_vertex_floats[base + 12u] = ortho_tan.y;
    out_vertex_floats[base + 13u] = ortho_tan.z;
    out_vertex_floats[base + 14u] = bv.bind_tangent.w;
}
