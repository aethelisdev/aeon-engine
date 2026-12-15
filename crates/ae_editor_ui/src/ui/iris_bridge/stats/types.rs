// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Performance Stats & Telemetry Panel Types
//!
//! Exposes parameter structures, semantic [`UiTag`] identifiers, and panel state
//! for the pure declarative [`UiScope`] Stats & Profiler panel.

use ae_diagnostic::FrameRingBuffer;
use irisui::prelude::*;

// ── Semantic 64-bit Tags ──────────────────────────────────────────────────

/// Semantic tag assigned to the Wireframe Mode toggle checkbox container.
pub const STATS_TAG_TOGGLE_WIREFRAME: u64 = UiTag::from_str("stats.toggle.wireframe").raw();

/// Semantic tag assigned to the Viewport Coordinate Grid toggle checkbox container.
pub const STATS_TAG_TOGGLE_GRID: u64 = UiTag::from_str("stats.toggle.grid").raw();

/// Semantic tag assigned to the Show All Colliders toggle checkbox container.
pub const STATS_TAG_TOGGLE_COLLIDERS: u64 = UiTag::from_str("stats.toggle.colliders").raw();

/// Semantic tag assigned to the Stats Panel root viewport container.
pub const STATS_TAG_PANEL_ROOT: u64 = UiTag::from_str("stats.panel_root").raw();

/// Semantic tag assigned to the Oscilloscope frametime canvas container.
pub const STATS_TAG_CANVAS: u64 = UiTag::from_str("stats.canvas").raw();

/// Semantic tag assigned to the Stats telemetry scroll viewport container.
pub const STATS_TAG_VIEWPORT: u64 = UiTag::from_str("stats.viewport").raw();

/// Semantic tag assigned to the Average FPS & frametime telemetry label.
pub const STATS_TAG_AVG_FPS: u64 = UiTag::from_str("stats.avg_fps").raw();

/// Semantic tag assigned to the 1% Low FPS telemetry label.
pub const STATS_TAG_LOW_1: u64 = UiTag::from_str("stats.low_1").raw();

/// Semantic tag assigned to the 0.1% Low FPS telemetry label.
pub const STATS_TAG_LOW_01: u64 = UiTag::from_str("stats.low_01").raw();

/// Semantic tag assigned to the Frametime Jitter telemetry label.
pub const STATS_TAG_JITTER: u64 = UiTag::from_str("stats.jitter").raw();

/// Semantic tag assigned to the Frame Pacing Summary footer telemetry label.
pub const STATS_TAG_SUMMARY: u64 = UiTag::from_str("stats.summary").raw();

/// Semantic tag assigned to the CPU Thread Balance status telemetry label.
pub const STATS_TAG_CPU_BALANCE: u64 = UiTag::from_str("stats.cpu.balance").raw();

/// Semantic tag assigned to the CPU ECS/Logic timing telemetry label.
pub const STATS_TAG_CPU_ECS: u64 = UiTag::from_str("stats.cpu.ecs").raw();

/// Semantic tag assigned to the CPU Physics timing telemetry label.
pub const STATS_TAG_CPU_PHYSICS: u64 = UiTag::from_str("stats.cpu.physics").raw();

/// Semantic tag assigned to the CPU Render Prep timing telemetry label.
pub const STATS_TAG_CPU_RENDER: u64 = UiTag::from_str("stats.cpu.render").raw();

/// Semantic tag assigned to Render Prep Transforms sub-stage timing telemetry.
pub const STATS_TAG_CPU_PREP_TRANSFORMS: u64 = UiTag::from_str("stats.cpu.prep.transforms").raw();

/// Semantic tag assigned to Render Prep SpatialGrid sub-stage timing telemetry.
pub const STATS_TAG_CPU_PREP_SPATIAL_GRID: u64 =
    UiTag::from_str("stats.cpu.prep.spatial_grid").raw();

/// Semantic tag assigned to Render Prep SceneExtract sub-stage timing telemetry.
pub const STATS_TAG_CPU_PREP_SCENE_EXTRACT: u64 =
    UiTag::from_str("stats.cpu.prep.scene_extract").raw();

/// Semantic tag assigned to Render Prep GpuUpload sub-stage timing telemetry.
pub const STATS_TAG_CPU_PREP_GPU_UPLOAD: u64 = UiTag::from_str("stats.cpu.prep.gpu_upload").raw();

/// Semantic tag assigned to Render Prep CmdRecord sub-stage timing telemetry.
pub const STATS_TAG_CPU_PREP_CMD_RECORD: u64 = UiTag::from_str("stats.cpu.prep.cmd_record").raw();

/// Semantic tag assigned to the CPU Wait for GPU timing telemetry label.
pub const STATS_TAG_CPU_WAIT: u64 = UiTag::from_str("stats.cpu.wait").raw();

/// Semantic tag assigned to the CPU UI/Editor timing telemetry label.
pub const STATS_TAG_CPU_UI: u64 = UiTag::from_str("stats.cpu.ui").raw();

/// Semantic tag assigned to the CPU Total Frame timing telemetry label.
pub const STATS_TAG_CPU_TOTAL: u64 = UiTag::from_str("stats.cpu.total").raw();

/// Semantic tag assigned to the GPU Shadow Pass Record timing telemetry label.
pub const STATS_TAG_GPU_SHADOW: u64 = UiTag::from_str("stats.gpu.shadow").raw();

/// Semantic tag assigned to the GPU Main Forward Record timing telemetry label.
pub const STATS_TAG_GPU_FORWARD: u64 = UiTag::from_str("stats.gpu.forward").raw();

/// Semantic tag assigned to the GPU Post-Process Record timing telemetry label.
pub const STATS_TAG_GPU_POST: u64 = UiTag::from_str("stats.gpu.post").raw();

/// Semantic tag assigned to the GPU UI Composite Record timing telemetry label.
pub const STATS_TAG_GPU_UI: u64 = UiTag::from_str("stats.gpu.ui").raw();

/// Semantic tag assigned to the GPU Total Frame timing telemetry label.
pub const STATS_TAG_GPU_TOTAL: u64 = UiTag::from_str("stats.gpu.total").raw();

/// Semantic tag assigned to hardware GPU shadow pass execution time.
pub const STATS_TAG_GPU_EXEC_SHADOW: u64 = UiTag::from_str("stats.gpu_exec.shadow").raw();

/// Semantic tag assigned to hardware GPU prepass and screen-space compute time.
pub const STATS_TAG_GPU_EXEC_PREPASS: u64 = UiTag::from_str("stats.gpu_exec.prepass").raw();

/// Semantic tag assigned to hardware GPU forward and volumetric composite time.
pub const STATS_TAG_GPU_EXEC_FORWARD: u64 = UiTag::from_str("stats.gpu_exec.forward").raw();

/// Semantic tag assigned to hardware GPU post-process, outline, and overlay time.
pub const STATS_TAG_GPU_EXEC_POST: u64 = UiTag::from_str("stats.gpu_exec.post").raw();

/// Semantic tag assigned to hardware GPU Iris UI pass execution time.
pub const STATS_TAG_GPU_EXEC_UI: u64 = UiTag::from_str("stats.gpu_exec.ui").raw();

/// Semantic tag assigned to total decoded hardware GPU execution time.
pub const STATS_TAG_GPU_EXEC_TOTAL: u64 = UiTag::from_str("stats.gpu_exec.total").raw();

/// Semantic tag assigned to the Draw Calls total telemetry label.
pub const STATS_TAG_GEO_DRAW_CALLS: u64 = UiTag::from_str("stats.geo.draw_calls").raw();

/// Semantic tag assigned to the Hardware Instanced percentage telemetry label.
pub const STATS_TAG_GEO_INSTANCED_PCT: u64 = UiTag::from_str("stats.geo.instanced_pct").raw();

/// Semantic tag assigned to Batched Primitives telemetry label.
pub const STATS_TAG_GEO_BATCHED: u64 = UiTag::from_str("stats.geo.batched").raw();

/// Semantic tag assigned to Hardware Instanced draw calls telemetry label.
pub const STATS_TAG_GEO_INSTANCED: u64 = UiTag::from_str("stats.geo.instanced").raw();

/// Semantic tag assigned to Dispatched Compute telemetry label.
pub const STATS_TAG_GEO_COMPUTE: u64 = UiTag::from_str("stats.geo.compute").raw();

/// Semantic tag assigned to Culled/Occluded meshes telemetry label.
pub const STATS_TAG_GEO_CULLED: u64 = UiTag::from_str("stats.geo.culled").raw();

/// Semantic tag assigned to Triangles Rendered telemetry label.
pub const STATS_TAG_GEO_TRIS: u64 = UiTag::from_str("stats.geo.tris").raw();

/// Semantic tag assigned to Vertices Rendered telemetry label.
pub const STATS_TAG_GEO_VERTS: u64 = UiTag::from_str("stats.geo.verts").raw();

/// Semantic tag assigned to Scene Entities count telemetry label.
pub const STATS_TAG_GEO_ENTITIES: u64 = UiTag::from_str("stats.geo.entities").raw();

/// Semantic tag assigned to Texture Assets VRAM telemetry label.
pub const STATS_TAG_VRAM_TEXTURES: u64 = UiTag::from_str("stats.vram.textures").raw();

/// Semantic tag assigned to Mesh & Index Buffers VRAM telemetry label.
pub const STATS_TAG_VRAM_MESHES: u64 = UiTag::from_str("stats.vram.meshes").raw();

/// Semantic tag assigned to Dynamic Uniform & Instance Buffers VRAM telemetry label.
pub const STATS_TAG_VRAM_UNIFORMS: u64 = UiTag::from_str("stats.vram.uniforms").raw();

/// Semantic tag assigned to Render Targets & MSAA VRAM telemetry label.
pub const STATS_TAG_VRAM_TARGETS: u64 = UiTag::from_str("stats.vram.targets").raw();

/// Semantic tag assigned to Total VRAM Allocated telemetry label.
pub const STATS_TAG_VRAM_TOTAL: u64 = UiTag::from_str("stats.vram.total").raw();

const ALL_STATS_TAGS: &[u64] = &[
    STATS_TAG_TOGGLE_WIREFRAME,
    STATS_TAG_TOGGLE_GRID,
    STATS_TAG_TOGGLE_COLLIDERS,
    STATS_TAG_PANEL_ROOT,
    STATS_TAG_CANVAS,
    STATS_TAG_VIEWPORT,
    STATS_TAG_AVG_FPS,
    STATS_TAG_LOW_1,
    STATS_TAG_LOW_01,
    STATS_TAG_JITTER,
    STATS_TAG_SUMMARY,
    STATS_TAG_CPU_BALANCE,
    STATS_TAG_CPU_ECS,
    STATS_TAG_CPU_PHYSICS,
    STATS_TAG_CPU_RENDER,
    STATS_TAG_CPU_WAIT,
    STATS_TAG_CPU_UI,
    STATS_TAG_CPU_TOTAL,
    STATS_TAG_GPU_SHADOW,
    STATS_TAG_GPU_FORWARD,
    STATS_TAG_GPU_POST,
    STATS_TAG_GPU_UI,
    STATS_TAG_GPU_TOTAL,
    STATS_TAG_GEO_DRAW_CALLS,
    STATS_TAG_GEO_INSTANCED_PCT,
    STATS_TAG_GEO_BATCHED,
    STATS_TAG_GEO_INSTANCED,
    STATS_TAG_GEO_COMPUTE,
    STATS_TAG_GEO_CULLED,
    STATS_TAG_GEO_TRIS,
    STATS_TAG_GEO_VERTS,
    STATS_TAG_GEO_ENTITIES,
    STATS_TAG_VRAM_TEXTURES,
    STATS_TAG_VRAM_MESHES,
    STATS_TAG_VRAM_UNIFORMS,
    STATS_TAG_VRAM_TARGETS,
    STATS_TAG_VRAM_TOTAL,
];

/// Returns `true` if the given 64-bit widget tag belongs to the Stats & Telemetry panel subsystem.
#[inline]
pub fn is_stats_tag(tag: u64) -> bool {
    ALL_STATS_TAGS.contains(&tag) || super::script_breakdown::is_script_stats_tag(tag)
}

/// Persistent interactive state for the Performance Stats & Telemetry panel overlay.
///
/// Periodic 33ms live refresh timing is governed autonomously by `Workbench`.
#[derive(Debug, Clone)]
pub struct StatsPanelState {
    /// Accumulated frame count within the current 250ms telemetry rolling average window.
    pub frame_counter: u32,
    /// Timestamp of the last visual rolling window update for the FPS text in the Stats panel.
    pub last_fps_refresh: std::time::Instant,
    /// Windowed rolling average FPS displayed in the UI, updated every 250ms for rock-solid readability.
    pub displayed_fps: f32,
    /// Ring buffer snapshot of recent frame pacing samples used to draw the oscilloscope polyline.
    pub frame_ring_buffer: Option<FrameRingBuffer>,
    /// Cached digest of per-file scripting breakdown order to detect file additions/reordering.
    pub last_script_digest: u64,
}

impl Default for StatsPanelState {
    fn default() -> Self {
        Self {
            frame_counter: 0,
            last_fps_refresh: std::time::Instant::now(),
            displayed_fps: 60.0,
            frame_ring_buffer: None,
            last_script_digest: 0,
        }
    }
}

/// Semantic alias for [`StatsPanelState`].
pub type StatsState = StatsPanelState;
