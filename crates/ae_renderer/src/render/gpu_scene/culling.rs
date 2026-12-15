// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-driven compute frustum + previous-frame `MAX` Hi-Z occlusion culling pipeline (`GpuCullingSystem`).
//!
//! Dispatches compute kernels across active [`super::GpuSceneBuffer`] slots for the main camera
//! frustum + Hi-Z occlusion pass and up to 4 directional shadow cascades, writing compacted slot
//! indices into `visible_ids` and native `DrawIndirectCmd` / `DrawIndexedIndirectCmd` buffers.

use super::culling_math::{
    CullFrameUniform, CullFrustum, DrawIndexedIndirectCmd, DrawIndirectCmd, GpuCullingInputs,
    GpuCullingStats, MAX_COMPUTE_WORKGROUPS_PER_DIM, MAX_CULL_SHADOW_CASCADES, MeshCullPlanOutput,
    MeshCullPlanParams, MeshCullRoute, build_mesh_cull_plan, compute_2d_dispatch_dims,
    compute_scaled_buffer_capacity, max_storage_elements_for_device,
};
use super::culling_readback::{GpuCullReadbackRing, GpuCullReadbackStats};
use super::hiz::GpuOcclusionHiz;
use std::borrow::Cow;

const CULL_WORKGROUP_SIZE: u32 = 64;
const INITIAL_ROUTE_CAP: u32 = 32;
const INITIAL_VISIBLE_ID_CAP: u32 = 512;
const INITIAL_PRIM_CMD_CAP: u32 = 64;
const INITIAL_MODEL_CMD_CAP: u32 = 32;

struct PlanScratch {
    routes: Vec<MeshCullRoute>,
    prim_cmds: Vec<DrawIndirectCmd>,
    model_cmds: Vec<DrawIndexedIndirectCmd>,
    last_topology_hash: u64,
    last_pass_count: u32,
    last_slot_count: u32,
    pending_slots: u32,
    pending_cascade_count: u32,
    pending_prim_routes: u32,
    pending_model_routes: u32,
    pending_prim_cmds: u32,
    pending_model_cmds: u32,
}

impl Default for PlanScratch {
    fn default() -> Self {
        Self {
            routes: Vec::with_capacity(INITIAL_ROUTE_CAP as usize),
            prim_cmds: Vec::with_capacity(INITIAL_PRIM_CMD_CAP as usize),
            model_cmds: Vec::with_capacity(INITIAL_MODEL_CMD_CAP as usize),
            last_topology_hash: 0,
            last_pass_count: 0,
            last_slot_count: 0,
            pending_slots: 0,
            pending_cascade_count: 0,
            pending_prim_routes: 0,
            pending_model_routes: 0,
            pending_prim_cmds: 0,
            pending_model_cmds: 0,
        }
    }
}

/// GPU-driven compute frustum + conservative `MAX` Hi-Z occlusion culling orchestrator.
pub struct GpuCullingSystem {
    bind_group_layout: wgpu::BindGroupLayout,
    reset_pipeline: wgpu::ComputePipeline,
    main_pipeline: wgpu::ComputePipeline,
    shadow_pipelines: [wgpu::ComputePipeline; 4],
    uniform_buffer: wgpu::Buffer,
    routes_buffer: wgpu::Buffer,
    routes_cap: u32,
    visible_ids_buffer: wgpu::Buffer,
    visible_ids_cap: u32,
    visible_ids_gen: u64,
    pub(crate) prim_indirect_buffer: wgpu::Buffer,
    prim_cmd_cap: u32,
    pub(crate) model_indirect_buffer: wgpu::Buffer,
    model_cmd_cap: u32,
    stats_buffer: wgpu::Buffer,
    bind_group: Option<wgpu::BindGroup>,
    bound_scene_gen: u64,
    bound_hiz_gen: u64,
    /// Conservative `MAX` Hi-Z depth pyramid updated from completed Z-prepass depth each frame.
    pub hiz: GpuOcclusionHiz,
    plan: PlanScratch,
    pub(crate) readback: GpuCullReadbackRing,
    max_workgroups_per_dim: u32,
    /// Synchronous dispatch telemetry for the active frame.
    pub last_stats: GpuCullingStats,
}

impl GpuCullingSystem {
    /// Creates compute culling pipelines, indirect buffers, and [`GpuOcclusionHiz`].
    #[must_use]
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("GpuScene Culling BGL"),
            entries: &[
                bgl_uniform(0),
                bgl_storage(1, true),
                bgl_storage(2, true),
                bgl_storage(3, false),
                bgl_storage(4, false),
                bgl_storage(5, false),
                bgl_storage(6, false),
                bgl_hiz_tex(7),
            ],
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("GpuScene Frustum + Hi-Z Culling Shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!(
                "../../shaders/gpu_culling.wgsl"
            ))),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("GpuScene Culling Pipeline Layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let mk_pipe = |label: &'static str, entry: &'static str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("GpuCulling Uniform Buffer"),
            size: std::mem::size_of::<CullFrameUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let routes_buffer = create_storage_buf(
            device,
            "GpuCulling Routes Buffer",
            INITIAL_ROUTE_CAP as u64 * std::mem::size_of::<MeshCullRoute>() as u64,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let visible_ids_buffer = create_storage_buf(
            device,
            "VisibleInstanceIds Buffer",
            INITIAL_VISIBLE_ID_CAP as u64 * 4,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        let prim_indirect_buffer = create_storage_buf(
            device,
            "Primitive DrawIndirectArgs Buffer",
            INITIAL_PRIM_CMD_CAP as u64 * std::mem::size_of::<DrawIndirectCmd>() as u64,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let model_indirect_buffer = create_storage_buf(
            device,
            "Model DrawIndexedIndirectArgs Buffer",
            INITIAL_MODEL_CMD_CAP as u64 * std::mem::size_of::<DrawIndexedIndirectCmd>() as u64,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        );
        let stats_buffer = create_storage_buf(
            device,
            "GpuCulling Atomic Stats Buffer",
            16,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );

        let max_workgroups_per_dim = device
            .limits()
            .max_compute_workgroups_per_dimension
            .clamp(1, MAX_COMPUTE_WORKGROUPS_PER_DIM);

        Self {
            bind_group_layout,
            reset_pipeline: mk_pipe("GpuCulling Reset Indirect", "cs_reset_cull_args"),
            main_pipeline: mk_pipe("GpuCulling Main Camera", "cs_cull_main"),
            shadow_pipelines: [
                mk_pipe("GpuCulling Shadow Cascade 0", "cs_cull_shadow_0"),
                mk_pipe("GpuCulling Shadow Cascade 1", "cs_cull_shadow_1"),
                mk_pipe("GpuCulling Shadow Cascade 2", "cs_cull_shadow_2"),
                mk_pipe("GpuCulling Shadow Cascade 3", "cs_cull_shadow_3"),
            ],
            uniform_buffer,
            routes_buffer,
            routes_cap: INITIAL_ROUTE_CAP,
            visible_ids_buffer,
            visible_ids_cap: INITIAL_VISIBLE_ID_CAP,
            visible_ids_gen: 0,
            prim_indirect_buffer,
            prim_cmd_cap: INITIAL_PRIM_CMD_CAP,
            model_indirect_buffer,
            model_cmd_cap: INITIAL_MODEL_CMD_CAP,
            stats_buffer,
            bind_group: None,
            bound_scene_gen: u64::MAX,
            bound_hiz_gen: u64::MAX,
            hiz: GpuOcclusionHiz::new(device, queue),
            plan: PlanScratch::default(),
            readback: GpuCullReadbackRing::new(device),
            max_workgroups_per_dim,
            last_stats: GpuCullingStats::default(),
        }
    }

    /// Prepares frustum/Hi-Z uniforms, ensures capacity for `VisibleInstanceIds` and indirect args,
    /// and uploads topology buffers only when mesh slot counts or model registrations change.
    pub fn prepare_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        inputs: &GpuCullingInputs<'_>,
    ) -> GpuCullingStats {
        let slot_count = inputs.gpu_scene.allocator().high_water_mark();
        let cascade_count = (inputs.shadow_frustums.len() as u32).min(MAX_CULL_SHADOW_CASCADES);
        self.plan.pending_slots = slot_count;
        if slot_count == 0 {
            self.plan.pending_cascade_count = 0;
            self.plan.pending_prim_routes = 0;
            self.plan.pending_model_routes = 0;
            self.plan.pending_prim_cmds = 0;
            self.plan.pending_model_cmds = 0;
            self.readback.invalidate_latest();
            self.last_stats = GpuCullingStats::default();
            return self.last_stats;
        }

        let (pass_stride, prim_route_count, model_route_count) = build_mesh_cull_plan(
            &MeshCullPlanParams {
                primitive_vertex_counts: inputs.primitive_vertex_counts,
                primitive_counts: *inputs.gpu_scene.tracker.indirect_primitive_counts(),
                model_counts: inputs.gpu_scene.tracker.indirect_model_counts(),
                model_index_counts: inputs.model_index_counts,
                cascade_count,
            },
            MeshCullPlanOutput {
                routes: &mut self.plan.routes,
                prim_cmds: &mut self.plan.prim_cmds,
                model_cmds: &mut self.plan.model_cmds,
            },
        );

        let total_passes = 1 + cascade_count;
        let required_visible = total_passes.saturating_mul(pass_stride).max(1);
        let required_routes = (self.plan.routes.len() as u32).max(1);
        let required_prim_cmds = (self.plan.prim_cmds.len() as u32).max(1);
        let required_model_cmds = (self.plan.model_cmds.len() as u32).max(1);

        let buffers_resized = self.ensure_capacities(
            device,
            required_routes,
            required_visible,
            required_prim_cmds,
            required_model_cmds,
        );
        let topo_hash = hash_cull_topology(
            &self.plan.routes,
            &self.plan.prim_cmds,
            &self.plan.model_cmds,
        );
        if buffers_resized
            || self.plan.last_topology_hash != topo_hash
            || self.plan.last_pass_count != total_passes
            || self.plan.last_slot_count != slot_count
        {
            queue.write_buffer(
                &self.routes_buffer,
                0,
                bytemuck::cast_slice(&self.plan.routes),
            );
            queue.write_buffer(
                &self.prim_indirect_buffer,
                0,
                bytemuck::cast_slice(&self.plan.prim_cmds),
            );
            queue.write_buffer(
                &self.model_indirect_buffer,
                0,
                bytemuck::cast_slice(&self.plan.model_cmds),
            );
            self.plan.last_topology_hash = topo_hash;
            self.plan.last_pass_count = total_passes;
            self.plan.last_slot_count = slot_count;
        }

        let prev_view_proj = self.hiz.prev_view_proj();
        let (hiz_view, hiz_w, hiz_h, hiz_mips, hiz_active, hiz_gen) =
            self.hiz.culling_binding_info();
        let scene_gen = inputs.gpu_scene.buffer_generation();
        if buffers_resized
            || self.bind_group.is_none()
            || self.bound_scene_gen != scene_gen
            || self.bound_hiz_gen != hiz_gen
        {
            self.bind_group = Some(create_cull_bind_group(
                device,
                &self.bind_group_layout,
                &CullBindGroupSources {
                    uniform_buffer: &self.uniform_buffer,
                    meta_buffer: &inputs.gpu_scene.meta_buffer,
                    routes_buffer: &self.routes_buffer,
                    visible_ids_buffer: &self.visible_ids_buffer,
                    prim_indirect_buffer: &self.prim_indirect_buffer,
                    model_indirect_buffer: &self.model_indirect_buffer,
                    stats_buffer: &self.stats_buffer,
                    hiz_view,
                },
            ));
            self.bound_scene_gen = scene_gen;
            self.bound_hiz_gen = hiz_gen;
        }

        let total_prim_cmds = total_passes * prim_route_count;
        let total_model_cmds = total_passes * model_route_count;
        let mut frustums = [CullFrustum::default(); 5];
        frustums[0].planes = inputs.camera_frustum;
        for (i, planes) in inputs
            .shadow_frustums
            .iter()
            .take(cascade_count as usize)
            .enumerate()
        {
            frustums[1 + i].planes = *planes;
        }

        let uniform = CullFrameUniform {
            prev_view_proj,
            frustums,
            hiz_params: [hiz_w, hiz_h, hiz_mips, u32::from(hiz_active)],
            dispatch_params: [
                slot_count,
                self.plan.routes.len() as u32,
                cascade_count,
                pass_stride,
            ],
            cmd_params: [
                prim_route_count,
                model_route_count,
                total_prim_cmds,
                total_model_cmds,
            ],
        };
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&uniform));

        self.plan.pending_cascade_count = cascade_count;
        self.plan.pending_prim_routes = prim_route_count;
        self.plan.pending_model_routes = model_route_count;
        self.plan.pending_prim_cmds = total_prim_cmds;
        self.plan.pending_model_cmds = total_model_cmds;
        self.last_stats = GpuCullingStats {
            dispatched_slots: slot_count,
            route_count: self.plan.routes.len() as u32,
            cascade_passes: cascade_count,
            hiz_occlusion_active: hiz_active,
        };
        self.last_stats
    }

    /// Encodes `cs_reset_cull_args`, `cs_cull_main`, and active `cs_cull_shadow_0..3` passes onto
    /// `encoder` directly after [`GpuSceneBuffer::record_scatter_pass`], returning the total count
    /// of compute dispatches recorded onto `encoder`.
    pub fn record_passes(&self, encoder: &mut wgpu::CommandEncoder) -> u32 {
        self.record_passes_with_limit(encoder, self.max_workgroups_per_dim)
    }

    /// Test-accessible inner dispatch helper parameterized by `max_dim` to verify multi-row 2D
    /// workgroup execution (`gid.y > 0`) on compact buffers without multi-million-slot allocations.
    pub(super) fn record_passes_with_limit(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        max_dim: u32,
    ) -> u32 {
        let slots = self.plan.pending_slots;
        if slots == 0 {
            return 0;
        }
        let Some(ref bg) = self.bind_group else {
            return 0;
        };

        let max_cmds = self
            .plan
            .pending_prim_cmds
            .max(self.plan.pending_model_cmds)
            .max(1);
        let (reset_gx, reset_gy) = compute_2d_dispatch_dims(max_cmds, CULL_WORKGROUP_SIZE, max_dim);
        let (slot_gx, slot_gy) = compute_2d_dispatch_dims(slots, CULL_WORKGROUP_SIZE, max_dim);

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("GpuScene Frustum + Hi-Z Culling Pass"),
            timestamp_writes: None,
        });
        pass.set_bind_group(0, bg, &[]);

        pass.set_pipeline(&self.reset_pipeline);
        pass.dispatch_workgroups(reset_gx, reset_gy, 1);

        pass.set_pipeline(&self.main_pipeline);
        pass.dispatch_workgroups(slot_gx, slot_gy, 1);

        let shadow_passes = (self.plan.pending_cascade_count as usize).min(4);
        for pipeline in self.shadow_pipelines.iter().take(shadow_passes) {
            pass.set_pipeline(pipeline);
            pass.dispatch_workgroups(slot_gx, slot_gy, 1);
        }
        2 + shadow_passes as u32
    }

    /// Non-blockingly polls completed GPU culling readbacks and optionally reserves an idle
    /// ring slot for this frame when `capture_stats` is `true` and live slots exist.
    pub fn poll_and_reserve_readback(
        &mut self,
        device: &wgpu::Device,
        capture_stats: bool,
    ) -> Option<usize> {
        let reserve = capture_stats && self.plan.pending_slots > 0;
        self.readback.poll_and_reserve(
            device,
            reserve,
            self.plan.pending_prim_routes,
            self.plan.pending_model_routes,
        )
    }

    /// Copies atomic culling stats and pass-0 indirect command counts into the reserved staging slot.
    pub fn record_readback_copy(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        slot: Option<usize>,
    ) {
        if let Some(slot_idx) = slot
            && self.plan.pending_slots > 0
            && self.bind_group.is_some()
        {
            self.readback.record_copy(
                encoder,
                slot_idx,
                &self.stats_buffer,
                &self.prim_indirect_buffer,
                &self.model_indirect_buffer,
            );
        }
    }

    /// Initiates non-blocking `map_async(Read)` for `slot` immediately after `queue.submit`.
    pub fn begin_readback(&mut self, slot: Option<usize>) {
        if let Some(slot_idx) = slot {
            self.readback.begin_async_readback(slot_idx);
        }
    }

    /// Returns decoded GPU culling and surviving indirect instance telemetry from the latest completed frame.
    #[inline]
    #[must_use]
    pub const fn latest_readback(&self) -> Option<&GpuCullReadbackStats> {
        self.readback.latest()
    }

    /// Returns an immutable reference to the compacted GPU `VisibleInstanceIds` storage buffer.
    #[inline]
    #[must_use]
    pub const fn visible_ids_buffer(&self) -> &wgpu::Buffer {
        &self.visible_ids_buffer
    }

    /// Returns the monotonic generation counter incremented whenever [`Self::visible_ids_buffer`]
    /// is reallocated.
    #[inline]
    #[must_use]
    pub const fn visible_ids_generation(&self) -> u64 {
        self.visible_ids_gen
    }

    /// Returns an immutable reference to the non-indexed primitive `DrawIndirectCmd` buffer.
    #[inline]
    #[must_use]
    pub const fn prim_indirect_buffer(&self) -> &wgpu::Buffer {
        &self.prim_indirect_buffer
    }

    /// Returns an immutable reference to the indexed 3D model `DrawIndexedIndirectCmd` buffer.
    #[inline]
    #[must_use]
    pub const fn model_indirect_buffer(&self) -> &wgpu::Buffer {
        &self.model_indirect_buffer
    }

    /// Returns total allocated Video RAM footprint (in bytes) across culling and Hi-Z buffers.
    #[must_use]
    pub fn vram_bytes(&self) -> usize {
        std::mem::size_of::<CullFrameUniform>()
            + (self.routes_cap as usize * std::mem::size_of::<MeshCullRoute>())
            + (self.visible_ids_cap as usize * 4)
            + (self.prim_cmd_cap as usize * std::mem::size_of::<DrawIndirectCmd>())
            + (self.model_cmd_cap as usize * std::mem::size_of::<DrawIndexedIndirectCmd>())
            + 16
            + self.hiz.vram_bytes()
    }

    fn ensure_capacities(
        &mut self,
        device: &wgpu::Device,
        req_routes: u32,
        req_visible: u32,
        req_prim_cmds: u32,
        req_model_cmds: u32,
    ) -> bool {
        let mut resized = grow_storage_buf(
            device,
            &mut self.routes_buffer,
            &mut self.routes_cap,
            req_routes,
            std::mem::size_of::<MeshCullRoute>() as u64,
            "GpuCulling Routes Buffer",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        );
        let visible_resized = grow_storage_buf(
            device,
            &mut self.visible_ids_buffer,
            &mut self.visible_ids_cap,
            req_visible,
            4,
            "VisibleInstanceIds Buffer",
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        );
        if visible_resized {
            self.visible_ids_gen = self.visible_ids_gen.wrapping_add(1);
        }
        resized |= visible_resized;
        let indirect_usage = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::INDIRECT
            | wgpu::BufferUsages::COPY_DST
            | wgpu::BufferUsages::COPY_SRC;
        resized |= grow_storage_buf(
            device,
            &mut self.prim_indirect_buffer,
            &mut self.prim_cmd_cap,
            req_prim_cmds,
            std::mem::size_of::<DrawIndirectCmd>() as u64,
            "Primitive DrawIndirectArgs Buffer",
            indirect_usage,
        );
        resized |= grow_storage_buf(
            device,
            &mut self.model_indirect_buffer,
            &mut self.model_cmd_cap,
            req_model_cmds,
            std::mem::size_of::<DrawIndexedIndirectCmd>() as u64,
            "Model DrawIndexedIndirectArgs Buffer",
            indirect_usage,
        );
        resized
    }
}

struct CullBindGroupSources<'a> {
    uniform_buffer: &'a wgpu::Buffer,
    meta_buffer: &'a wgpu::Buffer,
    routes_buffer: &'a wgpu::Buffer,
    visible_ids_buffer: &'a wgpu::Buffer,
    prim_indirect_buffer: &'a wgpu::Buffer,
    model_indirect_buffer: &'a wgpu::Buffer,
    stats_buffer: &'a wgpu::Buffer,
    hiz_view: &'a wgpu::TextureView,
}

fn create_cull_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    src: &CullBindGroupSources<'_>,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("GpuScene Culling BindGroup"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: src.uniform_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: src.meta_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: src.routes_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: src.visible_ids_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: src.prim_indirect_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: src.model_indirect_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: src.stats_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 7,
                resource: wgpu::BindingResource::TextureView(src.hiz_view),
            },
        ],
    })
}

fn hash_cull_topology(
    routes: &[MeshCullRoute],
    prim_cmds: &[DrawIndirectCmd],
    model_cmds: &[DrawIndexedIndirectCmd],
) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytemuck::cast_slice::<MeshCullRoute, u8>(routes)
        .iter()
        .chain(bytemuck::cast_slice::<DrawIndirectCmd, u8>(prim_cmds).iter())
        .chain(bytemuck::cast_slice::<DrawIndexedIndirectCmd, u8>(model_cmds).iter())
    {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn grow_storage_buf(
    device: &wgpu::Device,
    buf: &mut wgpu::Buffer,
    cap: &mut u32,
    required: u32,
    elem_stride: u64,
    label: &str,
    usage: wgpu::BufferUsages,
) -> bool {
    if required <= *cap {
        return false;
    }
    let max_supported = max_storage_elements_for_device(device, elem_stride);
    let next_cap = compute_scaled_buffer_capacity(required, *cap, max_supported);
    if next_cap <= *cap {
        log::error!(
            "{label} reached GPU storage limit ({} elements); cannot grow to {required}",
            *cap
        );
        return false;
    }
    *cap = next_cap;
    buf.destroy();
    *buf = create_storage_buf(device, label, u64::from(*cap) * elem_stride, usage);
    true
}

fn create_storage_buf(
    device: &wgpu::Device,
    label: &str,
    size: u64,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size.max(16),
        usage,
        mapped_at_creation: false,
    })
}

fn bgl_uniform(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn bgl_storage(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn bgl_hiz_tex(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            multisampled: false,
            view_dimension: wgpu::TextureViewDimension::D2,
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
        },
        count: None,
    }
}
