// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU culling ABI structs, mesh routing plan builder, and deterministic CPU parity math helpers.

use super::buffer::GpuSceneBuffer;

/// Maximum compute workgroups allowed per dispatch dimension by WebGPU (`65535`).
pub const MAX_COMPUTE_WORKGROUPS_PER_DIM: u32 = 65_535;
const LINEAR_GROWTH_THRESHOLD_SLOTS: u32 = 1_048_576;
const LARGE_CAPACITY_ALIGNMENT: u32 = 65_536;

/// Maps `total_items` into a `[gx, gy, 1]` compute dispatch grid (`workgroup_size` threads along X
/// per group) so neither dispatch axis exceeds `max_dim` (`<= 65535`).
///
/// Paired WGSL shaders recover flat thread indices cleanly via
/// `gid.y * (num_workgroups.x * workgroup_size) + gid.x`.
#[inline]
#[must_use]
pub const fn compute_2d_dispatch_dims(
    total_items: u32,
    workgroup_size: u32,
    max_dim: u32,
) -> (u32, u32) {
    let wg = if workgroup_size == 0 {
        1
    } else {
        workgroup_size
    };
    let limit = if max_dim == 0 || max_dim > MAX_COMPUTE_WORKGROUPS_PER_DIM {
        MAX_COMPUTE_WORKGROUPS_PER_DIM
    } else {
        max_dim
    };
    let total_groups = if total_items == 0 {
        1
    } else {
        total_items.div_ceil(wg)
    };
    if total_groups <= limit {
        (total_groups, 1)
    } else {
        (limit, total_groups.div_ceil(limit))
    }
}

/// Computes a bounded growth capacity for large storage buffers (`next_power_of_two` up to `1M`,
/// then `+25%` aligned to `65536` slots) clamped to `max_supported_slots`.
#[inline]
#[must_use]
pub const fn compute_scaled_buffer_capacity(
    required: u32,
    min_cap: u32,
    max_supported_slots: u32,
) -> u32 {
    let target = if required < min_cap {
        min_cap
    } else {
        required
    };
    let grown = if target <= LINEAR_GROWTH_THRESHOLD_SLOTS {
        target.next_power_of_two()
    } else {
        let padded = target.saturating_add(target / 4);
        let align = LARGE_CAPACITY_ALIGNMENT;
        padded.div_ceil(align).saturating_mul(align)
    };
    if max_supported_slots == 0 || grown <= max_supported_slots {
        grown
    } else {
        max_supported_slots
    }
}

/// Returns the maximum element capacity supported for a GPU storage buffer of element size `stride`.
#[inline]
#[must_use]
pub fn max_storage_elements_for_device(device: &wgpu::Device, elem_stride: u64) -> u32 {
    if elem_stride == 0 {
        return u32::MAX;
    }
    let limits = device.limits();
    let max_bytes = limits
        .max_buffer_size
        .min(limits.max_storage_buffer_binding_size);
    (max_bytes / elem_stride).min(u64::from(u32::MAX)) as u32
}

/// Number of built-in opaque primitive mesh routes (`Triangle=0..=Torus=5`).
pub const NUM_PRIMITIVE_CULL_ROUTES: usize = 6;
/// Maximum shadow cascades evaluated alongside the main camera frustum (`4`).
pub const MAX_CULL_SHADOW_CASCADES: u32 = 4;

/// Normalized 6-plane culling frustum uploaded inside [`CullFrameUniform`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CullFrustum {
    /// Plane normals & offsets `(nx, ny, nz, d)` in world space.
    pub planes: [[f32; 4]; 6],
}

/// Frame uniform payload (`592` bytes, 16-byte aligned) bound by `gpu_culling.wgsl`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CullFrameUniform {
    /// Completed previous-frame view-projection matrix used for conservative Hi-Z reprojection.
    pub prev_view_proj: [[f32; 4]; 4],
    /// Frustum `[0]` = main camera; frustums `[1..=4]` = shadow cascades `0..=3`.
    pub frustums: [CullFrustum; 5],
    /// `[width, height, mip_count, has_prev_hiz]`.
    pub hiz_params: [u32; 4],
    /// `[slot_count, route_count, cascade_count, pass_visible_stride]`.
    pub dispatch_params: [u32; 4],
    /// `[prim_route_count, model_route_count, total_prim_cmds, total_model_cmds]`.
    pub cmd_params: [u32; 4],
}

/// Per-mesh routing entry telling the culling shader which indirect command buffer & `visible_ids`
/// slice receives surviving instances of that mesh.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MeshCullRoute {
    /// `0` = primitive (`draw_indirect_args`), `1` = indexed model (`draw_indexed_indirect_args`).
    pub kind: u32,
    /// Per-pass command slot index within the target indirect argument buffer.
    pub cmd_index: u32,
    /// Prefix offset within one pass slice of `visible_ids`.
    pub instance_base: u32,
    /// Maximum live instances reserved for this mesh inside one pass slice (`0` skips dispatch).
    pub max_instances: u32,
}

/// Hardware `DrawIndirectArgs` ABI (`16` bytes) for non-indexed primitive meshes.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DrawIndirectCmd {
    /// Vertex count per primitive mesh (`vertex_count`).
    pub vertex_count: u32,
    /// Surviving instance count atomically incremented on the GPU (`instance_count`).
    pub instance_count: u32,
    /// First vertex index (`0`).
    pub first_vertex: u32,
    /// Base instance index inside `visible_ids` (`first_instance`).
    pub first_instance: u32,
}

/// Hardware `DrawIndexedIndirectArgs` ABI (`20` bytes) for indexed 3D models.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct DrawIndexedIndirectCmd {
    /// Index count per model mesh (`index_count`).
    pub index_count: u32,
    /// Surviving instance count atomically incremented on the GPU (`instance_count`).
    pub instance_count: u32,
    /// First index offset (`first_index`).
    pub first_index: u32,
    /// Base vertex offset (`base_vertex`).
    pub base_vertex: i32,
    /// Base instance index inside `visible_ids` (`first_instance`).
    pub first_instance: u32,
}

/// Frame read-only inputs supplied to [`super::GpuCullingSystem::prepare_frame`].
pub struct GpuCullingInputs<'a> {
    /// Retained GPU scene buffer supplying `meta_buffer`, `high_water_mark`, and mesh counts.
    pub gpu_scene: &'a GpuSceneBuffer,
    /// Main camera world-space 6 frustum planes (`[f32; 4]; 6`).
    pub camera_frustum: [[f32; 4]; 6],
    /// Directional shadow cascade world-space frustums (`0..=4` active).
    pub shadow_frustums: &'a [[[f32; 4]; 6]],
    /// Primitive mesh vertex counts `[Triangle, Cube, Sphere, Cylinder, Capsule, Torus]`.
    pub primitive_vertex_counts: [u32; NUM_PRIMITIVE_CULL_ROUTES],
    /// Index counts ordered identically to `tracker.model_handles()`.
    pub model_index_counts: &'a [u32],
}

/// Dispatch summary telemetry recorded synchronously on CPU when culling passes are encoded.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuCullingStats {
    /// Upper slot watermark dispatched (`0..slot_count`).
    pub dispatched_slots: u32,
    /// Active mesh routes (`6 + model_count`).
    pub route_count: u32,
    /// Number of shadow cascade culling passes dispatched (`0..=4`).
    pub cascade_passes: u32,
    /// `true` when previous-frame conservative `MAX` Hi-Z occlusion was active.
    pub hiz_occlusion_active: bool,
}

/// CPU parity test for world bounding sphere `[x, y, z, r]` against a normalized 6-plane frustum.
///
/// Mirrors WGSL `is_sphere_in_frustum` exactly (`NaN`-safe radius clamping via `.max(0.0)`).
#[must_use]
pub fn cpu_is_sphere_in_frustum(frustum: &CullFrustum, sphere: [f32; 4]) -> bool {
    if !sphere[0].is_finite() || !sphere[1].is_finite() || !sphere[2].is_finite() {
        return false;
    }
    let radius = if sphere[3].is_finite() {
        sphere[3].max(0.0)
    } else {
        0.0
    };
    for plane in &frustum.planes {
        let dist = plane[0] * sphere[0] + plane[1] * sphere[1] + plane[2] * sphere[2] + plane[3];
        if dist < -radius {
            return false;
        }
    }
    true
}

/// Projected screen-space rectangle and minimum Forward-Z depth for Hi-Z conservative testing.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct SphereHizProjection {
    /// Clamped screen UV minimum `(u_min, v_min)` in `[0, 1]`.
    pub uv_min: [f32; 2],
    /// Clamped screen UV maximum `(u_max, v_max)` in `[0, 1]`.
    pub uv_max: [f32; 2],
    /// Closest Forward-Z NDC depth (`0.0` near .. `1.0` far) of the sphere's world AABB.
    pub min_z: f32,
    /// Target conservative `MAX` Hi-Z mip level whose `2x2` footprint covers `[uv_min, uv_max]`.
    pub mip: u32,
}

/// CPU parity solver projecting a world sphere's 8-corner AABB into previous-frame screen UV + mip.
///
/// Returns `None` when the sphere crosses/lies behind the near plane or touches off-screen bounds
/// (indicating callers must treat it as conservatively visible without occlusion culling).
#[must_use]
pub fn cpu_project_sphere_hiz_bounds(
    prev_view_proj: &[[f32; 4]; 4],
    sphere: [f32; 4],
    hiz_width: u32,
    hiz_height: u32,
    mip_count: u32,
) -> Option<SphereHizProjection> {
    if hiz_width == 0 || hiz_height == 0 || !sphere[0].is_finite() {
        return None;
    }
    let r = if sphere[3].is_finite() {
        sphere[3].max(0.0)
    } else {
        return None;
    };

    let mut uv_min = [f32::INFINITY; 2];
    let mut uv_max = [f32::NEG_INFINITY; 2];
    let mut min_z = f32::INFINITY;

    for mask in 0_u32..8 {
        let ox = if (mask & 1) != 0 { r } else { -r };
        let oy = if (mask & 2) != 0 { r } else { -r };
        let oz = if (mask & 4) != 0 { r } else { -r };
        let px = sphere[0] + ox;
        let py = sphere[1] + oy;
        let pz = sphere[2] + oz;

        let cx = prev_view_proj[0][0] * px
            + prev_view_proj[1][0] * py
            + prev_view_proj[2][0] * pz
            + prev_view_proj[3][0];
        let cy = prev_view_proj[0][1] * px
            + prev_view_proj[1][1] * py
            + prev_view_proj[2][1] * pz
            + prev_view_proj[3][1];
        let cz = prev_view_proj[0][2] * px
            + prev_view_proj[1][2] * py
            + prev_view_proj[2][2] * pz
            + prev_view_proj[3][2];
        let cw = prev_view_proj[0][3] * px
            + prev_view_proj[1][3] * py
            + prev_view_proj[2][3] * pz
            + prev_view_proj[3][3];

        if !cw.is_finite() || cw <= 1e-4 {
            return None;
        }
        let inv_w = 1.0 / cw;
        let ndc_x = cx * inv_w;
        let ndc_y = cy * inv_w;
        let ndc_z = cz * inv_w;
        let u = ndc_x * 0.5 + 0.5;
        let v = ndc_y * -0.5 + 0.5;

        uv_min[0] = uv_min[0].min(u);
        uv_min[1] = uv_min[1].min(v);
        uv_max[0] = uv_max[0].max(u);
        uv_max[1] = uv_max[1].max(v);
        min_z = min_z.min(ndc_z);
    }

    if min_z <= 0.0 || uv_min[0] < 0.0 || uv_max[0] > 1.0 || uv_min[1] < 0.0 || uv_max[1] > 1.0 {
        return None;
    }

    let clamped_min = [uv_min[0].clamp(0.0, 1.0), uv_min[1].clamp(0.0, 1.0)];
    let clamped_max = [uv_max[0].clamp(0.0, 1.0), uv_max[1].clamp(0.0, 1.0)];
    let span_x = (clamped_max[0] - clamped_min[0]) * hiz_width as f32;
    let span_y = (clamped_max[1] - clamped_min[1]) * hiz_height as f32;
    let max_span = span_x.max(span_y).max(1.0);
    let max_mip = mip_count.max(1) - 1;
    let mut mip = (max_span.log2().ceil() as u32).min(max_mip);

    let [mw, mh] = ae_post_process::compute_hiz_mip_size(hiz_width, hiz_height, mip);
    let p00_x = ((clamped_min[0] * mw as f32) as i32).clamp(0, mw as i32 - 1);
    let p00_y = ((clamped_min[1] * mh as f32) as i32).clamp(0, mh as i32 - 1);
    let p11_x = ((clamped_max[0] * mw as f32) as i32).clamp(0, mw as i32 - 1);
    let p11_y = ((clamped_max[1] * mh as f32) as i32).clamp(0, mh as i32 - 1);
    if (p11_x - p00_x > 1 || p11_y - p00_y > 1) && mip < max_mip {
        mip += 1;
    }

    Some(SphereHizProjection {
        uv_min: clamped_min,
        uv_max: clamped_max,
        min_z,
        mip,
    })
}

/// CPU parity evaluation testing conservative visibility against a sampled `MAX` Hi-Z depth value.
#[inline]
#[must_use]
pub fn cpu_is_sphere_visible_in_prev_hiz(
    projection: Option<SphereHizProjection>,
    occluder_max_z: f32,
) -> bool {
    let Some(proj) = projection else {
        return true;
    };
    if !occluder_max_z.is_finite() {
        return true;
    }
    proj.min_z <= occluder_max_z + 1e-5
}

/// Input counts and scratch destinations for [`build_mesh_cull_plan`].
pub struct MeshCullPlanParams<'a> {
    /// Vertex counts for built-in primitives `[Triangle, Cube, Sphere, Cylinder, Capsule, Torus]`.
    pub primitive_vertex_counts: [u32; NUM_PRIMITIVE_CULL_ROUTES],
    /// Exact live opaque primitive instance counts ordered `0..6`.
    pub primitive_counts: [u32; NUM_PRIMITIVE_CULL_ROUTES],
    /// Exact live opaque instance counts per registered model index.
    pub model_counts: &'a [u32],
    /// Index counts per registered model index.
    pub model_index_counts: &'a [u32],
    /// Active shadow cascade count (`0..=4`).
    pub cascade_count: u32,
}

/// Reusable output slices populated by [`build_mesh_cull_plan`].
pub struct MeshCullPlanOutput<'a> {
    /// Populated mesh routing descriptors (`6 + model_counts.len()`).
    pub routes: &'a mut Vec<MeshCullRoute>,
    /// Populated `DrawIndirectCmd` templates for built-in primitives across all passes.
    pub prim_cmds: &'a mut Vec<DrawIndirectCmd>,
    /// Populated `DrawIndexedIndirectCmd` templates for registered 3D models across all passes.
    pub model_cmds: &'a mut Vec<DrawIndexedIndirectCmd>,
}

/// Builds deterministic mesh routing and per-pass indirect command templates into reusable scratch
/// vectors without steady-state heap allocations.
///
/// Returns `(pass_visible_stride, prim_route_count, model_route_count)`.
pub fn build_mesh_cull_plan(
    params: &MeshCullPlanParams<'_>,
    out: MeshCullPlanOutput<'_>,
) -> (u32, u32, u32) {
    out.routes.clear();
    out.prim_cmds.clear();
    out.model_cmds.clear();

    let mut running_base = 0_u32;
    for (idx, &count) in params.primitive_counts.iter().enumerate() {
        out.routes.push(MeshCullRoute {
            kind: 0,
            cmd_index: idx as u32,
            instance_base: running_base,
            max_instances: count,
        });
        running_base = running_base.saturating_add(count);
    }

    for (model_idx, &count) in params.model_counts.iter().enumerate() {
        out.routes.push(MeshCullRoute {
            kind: 1,
            cmd_index: model_idx as u32,
            instance_base: running_base,
            max_instances: count,
        });
        running_base = running_base.saturating_add(count);
    }

    let pass_visible_stride = running_base.max(1);
    let total_passes = 1 + params.cascade_count.min(MAX_CULL_SHADOW_CASCADES);
    let prim_route_count = NUM_PRIMITIVE_CULL_ROUTES as u32;
    let model_route_count = params.model_counts.len() as u32;

    for pass_id in 0..total_passes {
        let pass_base = pass_id * pass_visible_stride;
        for prim_idx in 0..NUM_PRIMITIVE_CULL_ROUTES {
            out.prim_cmds.push(DrawIndirectCmd {
                vertex_count: params.primitive_vertex_counts[prim_idx],
                instance_count: 0,
                first_vertex: 0,
                first_instance: pass_base + out.routes[prim_idx].instance_base,
            });
        }
        for model_idx in 0..params.model_counts.len() {
            let route = &out.routes[NUM_PRIMITIVE_CULL_ROUTES + model_idx];
            out.model_cmds.push(DrawIndexedIndirectCmd {
                index_count: params
                    .model_index_counts
                    .get(model_idx)
                    .copied()
                    .unwrap_or(0),
                instance_count: 0,
                first_index: 0,
                base_vertex: 0,
                first_instance: pass_base + route.instance_base,
            });
        }
    }

    if out.model_cmds.is_empty() {
        out.model_cmds.push(DrawIndexedIndirectCmd::default());
    }

    (pass_visible_stride, prim_route_count, model_route_count)
}
