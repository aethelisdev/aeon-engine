// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Static dirty-flag GPU mesh cache and per-view dynamic buffer isolation for
//! [`ae_plugin_api::LineRenderer`] ribbons.
//!
//! Static lines (`!View && World && min_screen_width_px <= 0.0`) key on
//! `(entity_id, geometry_revision, world_matrix_bits)` (`world_matrix_bits = [0; 16]` for
//! `LineSpace::World`) so unchanged environment cables incur `0.00 ms` CPU tessellation and
//! `0 B` GPU upload after their initial build. Dynamic `View`-aligned lines isolate buffers
//! strictly per `(entity_id, LineViewId)` so main/editor cameras, reflection probes, and each
//! CSM shadow cascade never clobber one another.

use ae_line::{
    LineAabb, LineScratchBuffer, LineViewParams, can_use_gpu_local_transform_aligned,
    ribbon_input_from_component, tessellate_ribbon,
};
use ae_plugin_api::{LineLightingMode, LineRenderer, LineSpace};
use glam::Mat4;
use std::collections::HashMap;
use wgpu::util::DeviceExt;

/// Distinct camera or directional shadow view owning isolated dynamic ribbon buffers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LineViewId {
    /// Primary gameplay or standalone runtime camera.
    Main,
    /// Interactive editor viewport camera.
    Editor,
    /// Localized cubemap capture view keyed by probe entity bits.
    ReflectionProbe(u64),
    /// Split-screen or secondary preview camera index.
    SplitScreen(u8),
    /// Directional CSM shadow cascade index (`0..=3`).
    ShadowCascade(u8),
}

/// Canonical cache key for static ribbons (`LineRenderer::is_static_cacheable() == true`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineStaticCacheKey {
    /// Stable ECS entity identifier bits.
    pub entity_id: u64,
    /// Monotonic structural revision counter from [`LineRenderer::geometry_revision`].
    pub geometry_revision: u64,
    /// Canonicalized `f32::to_bits` world transform (`[0; 16]` when `space == LineSpace::World`).
    pub world_matrix_bits: [u32; 16],
}

impl LineStaticCacheKey {
    /// Builds a canonicalized static cache key.
    ///
    /// `LineSpace::World` ribbons and GPU-transformable `LineSpace::Local` ribbons (rigid,
    /// rotating, uniformly scaled, or `scale_width_with_transform == true`) zero out
    /// `world_matrix_bits` so moving entities keep 100% cache hits (`0.00 ms` CPU tessellation).
    /// Non-uniformly scaled `Local` ribbons with `scale_width_with_transform == false` still
    /// bake world-space positions keyed on canonicalized `world_matrix_bits`.
    #[must_use]
    pub fn from_line(entity_id: u64, line: &LineRenderer, world_matrix: Mat4) -> Self {
        let world_matrix_bits = if line.space == LineSpace::World
            || can_use_gpu_local_transform_aligned(
                line.space,
                line.alignment,
                world_matrix,
                line.scale_width_with_transform,
            ) {
            [0u32; 16]
        } else {
            world_matrix.to_cols_array().map(|f| {
                let bits = f.to_bits();
                if (bits & 0x7fff_ffff) == 0 { 0 } else { bits }
            })
        };
        Self {
            entity_id,
            geometry_revision: line.geometry_revision,
            world_matrix_bits,
        }
    }
}

/// Resident GPU vertex/index buffers backing one cached ribbon entry.
///
/// Buffers grow monotonically (`next_power_of_two` capacity policy) and reuse existing VRAM
/// in-place on updates to avoid per-frame buffer creation churn.
pub struct LineGpuBuffers {
    /// Stream `0` buffer storing packed 32-byte [`LineVertex`] records.
    pub vertex_buffer: wgpu::Buffer,
    /// Optional stream `1` buffer storing 16-byte [`LineLightingVertex`] records (`Lit` only).
    pub lighting_buffer: Option<wgpu::Buffer>,
    /// Secondary UV1 buffer storing 8-byte [`ae_line::LineUv1Vertex`] records (slot 1 Unlit / slot 2 Lit).
    pub uv1_buffer: wgpu::Buffer,
    /// `Uint32` triangle-list index buffer.
    pub index_buffer: wgpu::Buffer,
    /// Allocated byte capacity of `vertex_buffer`.
    pub vertex_capacity_bytes: u64,
    /// Allocated byte capacity of `lighting_buffer` (`0` when unallocated).
    pub lighting_capacity_bytes: u64,
    /// Allocated byte capacity of `uv1_buffer`.
    pub uv1_capacity_bytes: u64,
    /// Allocated byte capacity of `index_buffer`.
    pub index_capacity_bytes: u64,
    /// Active triangle-list index count to submit in `draw_indexed`.
    pub index_count: u32,
    /// Active vertex count stored in `vertex_buffer` (used for accurate draw telemetry).
    pub vertex_count: u32,
    /// World-space (or local-space when `is_local_space` is `true`) AABB enclosing the ribbon.
    pub aabb: LineAabb,
    /// True when vertex positions/normals are stored in entity local space and require
    /// `LineDrawUniform::model_matrix` on the GPU.
    pub is_local_space: bool,
    /// Monotonic frame stamp for idle eviction via [`LineMeshCache::prune_stale`].
    pub last_used_frame: u64,
    /// Debug-only structural hash catching direct `LineRenderer` field mutations lacking `bump_revision()`.
    #[cfg(debug_assertions)]
    pub cached_geometry_hash: u64,
}

#[derive(Clone, Copy)]
struct LineUploadMeta {
    aabb: LineAabb,
    is_local_space: bool,
    frame: u64,
    #[cfg(debug_assertions)]
    geometry_hash: u64,
}

impl LineGpuBuffers {
    fn from_scratch(
        device: &wgpu::Device,
        scratch: &LineScratchBuffer,
        meta: LineUploadMeta,
    ) -> Self {
        let v_bytes: &[u8] = bytemuck::cast_slice(&scratch.vertices);
        let u1_bytes: &[u8] = bytemuck::cast_slice(&scratch.uv1_vertices);
        let i_bytes: &[u8] = bytemuck::cast_slice(&scratch.indices);
        let vertex_capacity_bytes = v_bytes.len().max(256) as u64;
        let uv1_capacity_bytes = u1_bytes.len().max(64) as u64;
        let index_capacity_bytes = i_bytes.len().max(64) as u64;
        let vertex_buffer = create_or_init_buffer(
            device,
            "Line Vertex Buffer",
            v_bytes,
            vertex_capacity_bytes,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let uv1_buffer = create_or_init_buffer(
            device,
            "Line UV1 Buffer",
            u1_bytes,
            uv1_capacity_bytes,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        );
        let index_buffer = create_or_init_buffer(
            device,
            "Line Index Buffer",
            i_bytes,
            index_capacity_bytes,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        );
        let (lighting_buffer, lighting_capacity_bytes) = if !scratch.lighting_vertices.is_empty() {
            let l_bytes: &[u8] = bytemuck::cast_slice(&scratch.lighting_vertices);
            let cap = l_bytes.len().max(128) as u64;
            (
                Some(create_or_init_buffer(
                    device,
                    "Line Lighting Buffer",
                    l_bytes,
                    cap,
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                )),
                cap,
            )
        } else {
            (None, 0)
        };
        Self {
            vertex_buffer,
            lighting_buffer,
            uv1_buffer,
            index_buffer,
            vertex_capacity_bytes,
            lighting_capacity_bytes,
            uv1_capacity_bytes,
            index_capacity_bytes,
            index_count: scratch.indices.len() as u32,
            vertex_count: scratch.vertices.len() as u32,
            aabb: meta.aabb,
            is_local_space: meta.is_local_space,
            last_used_frame: meta.frame,
            #[cfg(debug_assertions)]
            cached_geometry_hash: meta.geometry_hash,
        }
    }

    fn upload_from_scratch(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        scratch: &LineScratchBuffer,
        meta: LineUploadMeta,
    ) -> u64 {
        let mut uploaded = 0u64;
        let v_bytes: &[u8] = bytemuck::cast_slice(&scratch.vertices);
        uploaded += upload_growing_buffer(
            device,
            queue,
            &mut self.vertex_buffer,
            &mut self.vertex_capacity_bytes,
            v_bytes,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            "Line Vertex Buffer",
        );
        let u1_bytes: &[u8] = bytemuck::cast_slice(&scratch.uv1_vertices);
        uploaded += upload_growing_buffer(
            device,
            queue,
            &mut self.uv1_buffer,
            &mut self.uv1_capacity_bytes,
            u1_bytes,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            "Line UV1 Buffer",
        );
        let i_bytes: &[u8] = bytemuck::cast_slice(&scratch.indices);
        uploaded += upload_growing_buffer(
            device,
            queue,
            &mut self.index_buffer,
            &mut self.index_capacity_bytes,
            i_bytes,
            wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            "Line Index Buffer",
        );
        if !scratch.lighting_vertices.is_empty() {
            let l_bytes: &[u8] = bytemuck::cast_slice(&scratch.lighting_vertices);
            if let Some(ref mut l_buf) = self.lighting_buffer {
                uploaded += upload_growing_buffer(
                    device,
                    queue,
                    l_buf,
                    &mut self.lighting_capacity_bytes,
                    l_bytes,
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    "Line Lighting Buffer",
                );
            } else {
                let cap = (l_bytes.len() as u64).max(128).next_power_of_two();
                self.lighting_buffer = Some(create_or_init_buffer(
                    device,
                    "Line Lighting Buffer",
                    l_bytes,
                    cap,
                    wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                ));
                self.lighting_capacity_bytes = cap;
                uploaded += l_bytes.len() as u64;
            }
        } else if self.lighting_buffer.is_some() {
            // Reclaim lighting stream VRAM immediately on Lit -> Unlit transitions.
            self.lighting_buffer = None;
            self.lighting_capacity_bytes = 0;
        }
        self.index_count = scratch.indices.len() as u32;
        self.vertex_count = scratch.vertices.len() as u32;
        self.aabb = meta.aabb;
        self.is_local_space = meta.is_local_space;
        self.last_used_frame = meta.frame;
        #[cfg(debug_assertions)]
        {
            self.cached_geometry_hash = meta.geometry_hash;
        }
        uploaded
    }
}

fn create_or_init_buffer(
    device: &wgpu::Device,
    label: &str,
    data: &[u8],
    capacity: u64,
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    if data.len() as u64 == capacity && !data.is_empty() {
        return device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: data,
            usage,
        });
    }
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: capacity.max(16),
        usage,
        mapped_at_creation: true,
    });
    if !data.is_empty()
        && let Ok(mut view) = buf.slice(..data.len() as u64).get_mapped_range_mut()
    {
        view.copy_from_slice(data);
    }
    buf.unmap();
    buf
}

fn upload_growing_buffer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    capacity: &mut u64,
    data: &[u8],
    usage: wgpu::BufferUsages,
    label: &str,
) -> u64 {
    if data.is_empty() {
        return 0;
    }
    let needed = data.len() as u64;
    if needed > *capacity {
        let next_cap = needed.next_power_of_two().max(64);
        *buffer = create_or_init_buffer(device, label, data, next_cap, usage);
        *capacity = next_cap;
        return needed;
    }
    queue.write_buffer(buffer, 0, data);
    needed
}

/// Per-frame telemetry counters emitted by [`LineMeshCache`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineMeshCacheStats {
    /// Static cache hits skipping CPU tessellation and GPU upload completely.
    pub static_hits: u32,
    /// Static cache misses triggering a CPU rebuild and GPU upload.
    pub static_misses: u32,
    /// Dynamic `View`-aligned entries tessellated/uploaded during the frame.
    pub dynamic_uploads: u32,
    /// Total bytes uploaded from static cache rebuilds (`0` on steady-state static frames).
    pub static_bytes_uploaded: u64,
    /// Stale entries evicted during [`LineMeshCache::prune_stale`].
    pub evicted_entries: u32,
}

/// Input bundle for preparing one ribbon entity's GPU buffers for a specific view.
pub struct LinePrepareDesc<'a> {
    /// Stable ECS entity identifier bits.
    pub entity_id: u64,
    /// Target camera or shadow cascade view isolating dynamic buffers.
    pub view_id: LineViewId,
    /// Source component parameters and control points.
    pub line: &'a LineRenderer,
    /// World transform matrix for `Local` space ribbons.
    pub world_matrix: Mat4,
    /// View/projection descriptor for `View` alignment and sub-pixel width clamping.
    pub view: &'a LineViewParams,
    /// Forces generation of the 16-byte `LineLightingVertex` stream even if `Unlit`.
    pub force_lighting: bool,
}

/// Persistent GPU mesh cache managing static dirty-flagged and view-isolated dynamic ribbons.
pub struct LineMeshCache {
    static_entries: HashMap<LineStaticCacheKey, LineGpuBuffers>,
    active_static_key: HashMap<u64, LineStaticCacheKey>,
    dynamic_entries: HashMap<(u64, LineViewId), LineGpuBuffers>,
    scratch: LineScratchBuffer,
    frame_index: u64,
    stats: LineMeshCacheStats,
}

impl Default for LineMeshCache {
    fn default() -> Self {
        Self::new()
    }
}

impl LineMeshCache {
    /// Creates an empty [`LineMeshCache`] with reusable scratch memory.
    #[must_use]
    pub fn new() -> Self {
        Self {
            static_entries: HashMap::new(),
            active_static_key: HashMap::new(),
            dynamic_entries: HashMap::new(),
            scratch: LineScratchBuffer::new(),
            frame_index: 0,
            stats: LineMeshCacheStats::default(),
        }
    }

    /// Advances the internal frame stamp and resets per-frame cache counters.
    pub fn begin_frame(&mut self) {
        self.frame_index = self.frame_index.wrapping_add(1);
        self.stats = LineMeshCacheStats::default();
    }

    /// Returns telemetry collected since the most recent [`Self::begin_frame`].
    #[inline]
    #[must_use]
    pub const fn stats(&self) -> LineMeshCacheStats {
        self.stats
    }

    /// Returns the number of resident static GPU mesh entries.
    #[inline]
    #[must_use]
    pub fn static_len(&self) -> usize {
        self.static_entries.len()
    }

    /// Returns the number of resident view-isolated dynamic GPU mesh entries.
    #[inline]
    #[must_use]
    pub fn dynamic_len(&self) -> usize {
        self.dynamic_entries.len()
    }

    /// Looks up a previously prepared entry for `(entity_id, view_id)` without mutating.
    ///
    /// Checks static entries first (if `entity_id` has an active static key) and otherwise
    /// falls back to the view-isolated dynamic bucket.
    #[must_use]
    pub fn get_entry(&self, entity_id: u64, view_id: LineViewId) -> Option<&LineGpuBuffers> {
        if let Some(static_key) = self.active_static_key.get(&entity_id)
            && let Some(entry) = self.static_entries.get(static_key)
        {
            return Some(entry);
        }
        self.dynamic_entries.get(&(entity_id, view_id))
    }

    /// Ensures up-to-date GPU vertex/index buffers exist for `desc` and returns a borrow to them.
    ///
    /// Static lines whose `(entity_id, geometry_revision, world_matrix_bits)` matches skip both
    /// CPU tessellation and GPU upload entirely. When a static `Local` line moves or bumps
    /// revision, its previous GPU allocation is reclaimed and reused in-place.
    pub fn prepare_entry(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        desc: &LinePrepareDesc<'_>,
    ) -> &LineGpuBuffers {
        let wants_lighting =
            desc.force_lighting || matches!(desc.line.lighting_mode, LineLightingMode::Lit);
        if desc.line.is_static_cacheable() {
            let key = LineStaticCacheKey::from_line(desc.entity_id, desc.line, desc.world_matrix);
            if let Some(entry) = self.static_entries.get_mut(&key) {
                let needs_lighting = wants_lighting && entry.lighting_buffer.is_none();
                if !needs_lighting {
                    #[cfg(debug_assertions)]
                    debug_assert_eq!(
                        entry.cached_geometry_hash,
                        desc.line.structural_geometry_hash(),
                        "LineRenderer entity {} mutated geometry fields without calling bump_revision()",
                        desc.entity_id
                    );
                    entry.last_used_frame = self.frame_index;
                    self.stats.static_hits += 1;
                    // Return immutable reference from map after marking frame stamp.
                    return &self.static_entries[&key];
                }
            }

            let use_gpu_local = can_use_gpu_local_transform_aligned(
                desc.line.space,
                desc.line.alignment,
                desc.world_matrix,
                desc.line.scale_width_with_transform,
            );
            let tess_matrix = if use_gpu_local {
                Mat4::IDENTITY
            } else {
                desc.world_matrix
            };
            let stats = tessellate_ribbon(
                &ribbon_input_from_component(
                    desc.line,
                    tess_matrix,
                    wants_lighting.then_some(LineLightingMode::Lit),
                ),
                desc.view,
                &mut self.scratch,
            );
            let prev_static = self.active_static_key.insert(desc.entity_id, key);
            if prev_static.is_none() {
                // Switching dynamic -> static: reclaim any prior per-view dynamic slots immediately.
                self.dynamic_entries
                    .retain(|&(id, _), _| id != desc.entity_id);
            }
            let mut reused = prev_static.and_then(|old_key| self.static_entries.remove(&old_key));
            if reused.is_none() {
                reused = self.static_entries.remove(&key);
            }
            let meta = LineUploadMeta {
                aabb: stats.aabb,
                is_local_space: use_gpu_local,
                frame: self.frame_index,
                #[cfg(debug_assertions)]
                geometry_hash: desc.line.structural_geometry_hash(),
            };
            let uploaded = if let Some(mut buf) = reused {
                let bytes = buf.upload_from_scratch(device, queue, &self.scratch, meta);
                self.static_entries.insert(key, buf);
                bytes
            } else {
                let buf = LineGpuBuffers::from_scratch(device, &self.scratch, meta);
                let bytes = (core::mem::size_of_val(self.scratch.vertices.as_slice())
                    + core::mem::size_of_val(self.scratch.uv1_vertices.as_slice())
                    + core::mem::size_of_val(self.scratch.indices.as_slice())
                    + core::mem::size_of_val(self.scratch.lighting_vertices.as_slice()))
                    as u64;
                self.static_entries.insert(key, buf);
                bytes
            };
            self.stats.static_misses += 1;
            self.stats.static_bytes_uploaded += uploaded;
            return &self.static_entries[&key];
        }

        // Dynamic path: strictly isolated per (entity_id, LineViewId).
        // Evict any prior active static key so `get_entry` resolves the dynamic buffer immediately
        // if an entity switches from static alignment to `View` alignment at runtime.
        if let Some(old_static) = self.active_static_key.remove(&desc.entity_id) {
            self.static_entries.remove(&old_static);
        }
        let dyn_key = (desc.entity_id, desc.view_id);
        let tess_stats = tessellate_ribbon(
            &ribbon_input_from_component(
                desc.line,
                desc.world_matrix,
                wants_lighting.then_some(LineLightingMode::Lit),
            ),
            desc.view,
            &mut self.scratch,
        );
        let dyn_meta = LineUploadMeta {
            aabb: tess_stats.aabb,
            is_local_space: false,
            frame: self.frame_index,
            #[cfg(debug_assertions)]
            geometry_hash: desc.line.structural_geometry_hash(),
        };
        if let Some(entry) = self.dynamic_entries.get_mut(&dyn_key) {
            entry.upload_from_scratch(device, queue, &self.scratch, dyn_meta);
        } else {
            let entry = LineGpuBuffers::from_scratch(device, &self.scratch, dyn_meta);
            self.dynamic_entries.insert(dyn_key, entry);
        }
        self.stats.dynamic_uploads += 1;
        &self.dynamic_entries[&dyn_key]
    }

    /// Evicts cached static and dynamic buffers unused for more than `max_idle_frames`.
    pub fn prune_stale(&mut self, max_idle_frames: u64) {
        let now = self.frame_index;
        let before_s = self.static_entries.len();
        self.static_entries
            .retain(|_, buf| now.saturating_sub(buf.last_used_frame) <= max_idle_frames);
        self.active_static_key
            .retain(|_, key| self.static_entries.contains_key(key));
        let before_d = self.dynamic_entries.len();
        self.dynamic_entries
            .retain(|_, buf| now.saturating_sub(buf.last_used_frame) <= max_idle_frames);
        let removed =
            (before_s - self.static_entries.len()) + (before_d - self.dynamic_entries.len());
        self.stats.evicted_entries += removed as u32;
    }

    /// Returns `true` when views `a` and `b` hold distinct underlying GPU `wgpu::Buffer` handles.
    #[cfg(test)]
    #[must_use]
    pub fn has_distinct_buffers(&self, entity_id: u64, a: LineViewId, b: LineViewId) -> bool {
        match (
            self.dynamic_entries.get(&(entity_id, a)),
            self.dynamic_entries.get(&(entity_id, b)),
        ) {
            (Some(ea), Some(eb)) => ea.vertex_buffer != eb.vertex_buffer,
            _ => false,
        }
    }
}
