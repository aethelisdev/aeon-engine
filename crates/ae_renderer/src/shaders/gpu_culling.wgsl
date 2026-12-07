// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

// GPU-driven camera frustum, 4-cascade shadow frustum, and conservative MAX Hi-Z occlusion
// compute culling kernel outputting compacted VisibleInstanceIds and hardware indirect draw args.

const GPU_FLAG_ACTIVE: u32 = 1u;
const GPU_FLAG_VISIBLE: u32 = 2u;
const GPU_FLAG_ALWAYS_VISIBLE: u32 = 8u;
const GPU_FLAG_TRANSPARENT: u32 = 32u;
const GPU_FLAG_INDIRECT_ELIGIBLE: u32 = 64u;
const MODEL_MESH_BIT: u32 = 0x80000000u;
const NUM_PRIMITIVE_ROUTES: u32 = 6u;

struct GpuInstanceMeta {
    bounding_sphere: vec4<f32>,
    material_id: u32,
    probe_id: u32,
    mesh_id: u32,
    flags: u32,
}

struct CullFrustum {
    planes: array<vec4<f32>, 6>,
}

struct CullFrameUniform {
    prev_view_proj: mat4x4<f32>,
    frustums: array<CullFrustum, 5>,
    hiz_params: vec4<u32>,      // x: width, y: height, z: mip_count, w: has_prev_hiz
    dispatch_params: vec4<u32>, // x: slot_count, y: route_count, z: cascade_count, w: pass_visible_stride
    cmd_params: vec4<u32>,      // x: prim_route_count, y: model_route_count, z: total_prim_cmds, w: total_model_cmds
}

struct MeshCullRoute {
    kind: u32,          // 0 = primitive DrawIndirectCmd, 1 = model DrawIndexedIndirectCmd
    cmd_index: u32,
    instance_base: u32,
    max_instances: u32,
}

struct DrawIndirectCmd {
    vertex_count: u32,
    instance_count: atomic<u32>,
    first_vertex: u32,
    first_instance: u32,
}

struct DrawIndexedIndirectCmd {
    index_count: u32,
    instance_count: atomic<u32>,
    first_index: u32,
    base_vertex: i32,
    first_instance: u32,
}

struct CullAtomicStats {
    main_visible: atomic<u32>,
    main_frustum_culled: atomic<u32>,
    main_hiz_culled: atomic<u32>,
    shadow_visible: atomic<u32>,
}

@group(0) @binding(0) var<uniform> cull: CullFrameUniform;
@group(0) @binding(1) var<storage, read> metas: array<GpuInstanceMeta>;
@group(0) @binding(2) var<storage, read> routes: array<MeshCullRoute>;
@group(0) @binding(3) var<storage, read_write> visible_ids: array<u32>;
@group(0) @binding(4) var<storage, read_write> prim_indirect: array<DrawIndirectCmd>;
@group(0) @binding(5) var<storage, read_write> model_indirect: array<DrawIndexedIndirectCmd>;
@group(0) @binding(6) var<storage, read_write> stats: CullAtomicStats;
@group(0) @binding(7) var hiz_max_tex: texture_2d<f32>;

fn is_sphere_in_frustum(frustum: CullFrustum, sphere: vec4<f32>) -> bool {
    let radius = max(sphere.w, 0.0);
    for (var i: u32 = 0u; i < 6u; i = i + 1u) {
        let p = frustum.planes[i];
        let dist = p.x * sphere.x + p.y * sphere.y + p.z * sphere.z + p.w;
        if dist < -radius {
            return false;
        }
    }
    return true;
}

fn is_sphere_visible_in_prev_hiz(sphere: vec4<f32>) -> bool {
    if cull.hiz_params.w == 0u || cull.hiz_params.x == 0u || cull.hiz_params.y == 0u {
        return true;
    }

    let c = sphere.xyz;
    let r = max(sphere.w, 0.0);
    var uv_min = vec2<f32>(1e9, 1e9);
    var uv_max = vec2<f32>(-1e9, -1e9);
    var min_z = 1e9;

    for (var mask: u32 = 0u; mask < 8u; mask = mask + 1u) {
        let ox = select(-r, r, (mask & 1u) != 0u);
        let oy = select(-r, r, (mask & 2u) != 0u);
        let oz = select(-r, r, (mask & 4u) != 0u);
        let clip = cull.prev_view_proj * vec4<f32>(c + vec3<f32>(ox, oy, oz), 1.0);
        // Any corner crossing or behind the eye/near plane conservatively stays visible.
        if clip.w <= 1e-4 {
            return true;
        }
        let ndc = clip.xyz / clip.w;
        let uv = vec2<f32>(ndc.x * 0.5 + 0.5, ndc.y * -0.5 + 0.5);
        uv_min = min(uv_min, uv);
        uv_max = max(uv_max, uv);
        min_z = min(min_z, ndc.z);
    }

    // Do not cull objects touching or lying outside the previous frame screen/near bounds.
    if min_z <= 0.0
        || uv_min.x < 0.0
        || uv_max.x > 1.0
        || uv_min.y < 0.0
        || uv_max.y > 1.0
    {
        return true;
    }

    let clamped_min = clamp(uv_min, vec2<f32>(0.0), vec2<f32>(1.0));
    let clamped_max = clamp(uv_max, vec2<f32>(0.0), vec2<f32>(1.0));
    let hiz_dim = vec2<f32>(f32(cull.hiz_params.x), f32(cull.hiz_params.y));
    let span_px = (clamped_max - clamped_min) * hiz_dim;
    let max_span = max(max(span_px.x, span_px.y), 1.0);
    let max_mip = i32(max(cull.hiz_params.z, 1u) - 1u);
    var mip = clamp(i32(ceil(log2(max_span))), 0, max_mip);

    var mip_dim = max(vec2<i32>(textureDimensions(hiz_max_tex, mip)), vec2<i32>(1));
    var p00 = clamp(vec2<i32>(clamped_min * vec2<f32>(mip_dim)), vec2<i32>(0), mip_dim - vec2<i32>(1));
    var p11 = clamp(vec2<i32>(clamped_max * vec2<f32>(mip_dim)), vec2<i32>(0), mip_dim - vec2<i32>(1));
    if (p11.x - p00.x > 1 || p11.y - p00.y > 1) && mip < max_mip {
        mip = mip + 1;
        mip_dim = max(vec2<i32>(textureDimensions(hiz_max_tex, mip)), vec2<i32>(1));
        p00 = clamp(vec2<i32>(clamped_min * vec2<f32>(mip_dim)), vec2<i32>(0), mip_dim - vec2<i32>(1));
        p11 = clamp(vec2<i32>(clamped_max * vec2<f32>(mip_dim)), vec2<i32>(0), mip_dim - vec2<i32>(1));
    }

    let d00 = textureLoad(hiz_max_tex, p00, mip).r;
    let d10 = textureLoad(hiz_max_tex, vec2<i32>(p11.x, p00.y), mip).r;
    let d01 = textureLoad(hiz_max_tex, vec2<i32>(p00.x, p11.y), mip).r;
    let d11 = textureLoad(hiz_max_tex, p11, mip).r;
    let occluder_max_z = max(max(d00, d10), max(d01, d11));

    return min_z <= occluder_max_z + 1e-5;
}

fn cull_slot(slot_idx: u32, pass_id: u32) {
    if slot_idx >= cull.dispatch_params.x {
        return;
    }
    let inst_meta = metas[slot_idx];
    let required = GPU_FLAG_ACTIVE | GPU_FLAG_VISIBLE | GPU_FLAG_INDIRECT_ELIGIBLE;
    if (inst_meta.flags & required) != required || (inst_meta.flags & GPU_FLAG_TRANSPARENT) != 0u {
        return;
    }

    let is_model = (inst_meta.mesh_id & MODEL_MESH_BIT) != 0u;
    let route_idx = select(
        inst_meta.mesh_id,
        NUM_PRIMITIVE_ROUTES + (inst_meta.mesh_id & ~MODEL_MESH_BIT),
        is_model,
    );
    if route_idx >= cull.dispatch_params.y {
        return;
    }
    let route = routes[route_idx];
    if route.max_instances == 0u {
        return;
    }

    if (inst_meta.flags & GPU_FLAG_ALWAYS_VISIBLE) == 0u {
        if !is_sphere_in_frustum(cull.frustums[pass_id], inst_meta.bounding_sphere) {
            if pass_id == 0u {
                atomicAdd(&stats.main_frustum_culled, 1u);
            }
            return;
        }
        if pass_id == 0u && cull.hiz_params.w != 0u {
            if !is_sphere_visible_in_prev_hiz(inst_meta.bounding_sphere) {
                atomicAdd(&stats.main_hiz_culled, 1u);
                return;
            }
        }
    }

    let pass_base = pass_id * cull.dispatch_params.w + route.instance_base;
    var local_idx: u32 = 0u;
    if route.kind == 0u {
        let cmd_idx = pass_id * cull.cmd_params.x + route.cmd_index;
        if cmd_idx >= cull.cmd_params.z {
            return;
        }
        local_idx = atomicAdd(&prim_indirect[cmd_idx].instance_count, 1u);
    } else {
        let cmd_idx = pass_id * cull.cmd_params.y + route.cmd_index;
        if cmd_idx >= cull.cmd_params.w {
            return;
        }
        local_idx = atomicAdd(&model_indirect[cmd_idx].instance_count, 1u);
    }

    if local_idx < route.max_instances {
        let out_idx = pass_base + local_idx;
        if out_idx < arrayLength(&visible_ids) {
            visible_ids[out_idx] = slot_idx;
        }
    }

    if pass_id == 0u {
        atomicAdd(&stats.main_visible, 1u);
    } else {
        atomicAdd(&stats.shadow_visible, 1u);
    }
}

fn linear_invocation_index(gid: vec3<u32>, num_wgs: vec3<u32>) -> u32 {
    return gid.y * (num_wgs.x * 64u) + gid.x;
}

@compute @workgroup_size(64, 1, 1)
fn cs_reset_cull_args(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_wgs: vec3<u32>,
) {
    let idx = linear_invocation_index(gid, num_wgs);
    if idx == 0u {
        atomicStore(&stats.main_visible, 0u);
        atomicStore(&stats.main_frustum_culled, 0u);
        atomicStore(&stats.main_hiz_culled, 0u);
        atomicStore(&stats.shadow_visible, 0u);
    }
    if idx < cull.cmd_params.z {
        atomicStore(&prim_indirect[idx].instance_count, 0u);
    }
    if idx < cull.cmd_params.w {
        atomicStore(&model_indirect[idx].instance_count, 0u);
    }
}

@compute @workgroup_size(64, 1, 1)
fn cs_cull_main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_wgs: vec3<u32>,
) {
    cull_slot(linear_invocation_index(gid, num_wgs), 0u);
}

@compute @workgroup_size(64, 1, 1)
fn cs_cull_shadow_0(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_wgs: vec3<u32>,
) {
    cull_slot(linear_invocation_index(gid, num_wgs), 1u);
}

@compute @workgroup_size(64, 1, 1)
fn cs_cull_shadow_1(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_wgs: vec3<u32>,
) {
    cull_slot(linear_invocation_index(gid, num_wgs), 2u);
}

@compute @workgroup_size(64, 1, 1)
fn cs_cull_shadow_2(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_wgs: vec3<u32>,
) {
    cull_slot(linear_invocation_index(gid, num_wgs), 3u);
}

@compute @workgroup_size(64, 1, 1)
fn cs_cull_shadow_3(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_wgs: vec3<u32>,
) {
    cull_slot(linear_invocation_index(gid, num_wgs), 4u);
}
