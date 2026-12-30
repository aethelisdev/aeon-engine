// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated 2D and 3D editor gizmo, overlay, and collider debug hosts.
//!
//! Ensures 2D sessions never allocate 3D transform/billboard/root-motion GPU state
//! and 3D sessions never carry 2D physics debug snapshots or 2D handles.

use ae_gizmos::{
    DebugLineVertex, Gizmo2D, LineEditTool, Physics2DGizmoTool, RootMotionTrailPoint,
    RootMotionWarpGizmoMarker, TransformGizmo,
};
use ae_gizmos_render::{BillboardSystem, DebugRenderer, Gizmo2DRenderer, GizmoRenderer};

/// Viewport-only 3D gizmos, entity icon billboards, and skeletal root-motion overlay state.
pub struct EditorGizmos3D {
    /// Interactive 3D translation/rotation/scale gizmo state machine.
    pub transform: TransformGizmo,
    /// WGPU post-tonemap gizmo handle renderer targeting Pass 3 `editor_overlays`.
    pub renderer: GizmoRenderer,
    /// Editor sprite/light/camera icon billboard system targeting Pass 3 `editor_overlays`.
    pub billboards: BillboardSystem,
    /// Enables Edit-mode 3D root-motion trajectory wireframe visualization.
    pub root_motion_preview: bool,
    /// Authored clip snapshot providing `RootMotionTrack` + `WarpWindowAsset` preview data.
    pub root_motion_clip: Option<ae_animation::AnimationClipAsset>,
    /// Normalized scrubbed cursor phase `[0.0, 1.0]` highlighted along the 3D root trail.
    pub root_motion_scrub_norm: f32,
    /// Persistent scratch buffer storing sampled world-space root-motion waypoints.
    pub root_motion_trail_scratch: Vec<RootMotionTrailPoint>,
    /// Persistent scratch buffer storing motion-warp target crosshairs along the path.
    pub root_motion_warp_scratch: Vec<RootMotionWarpGizmoMarker>,
}

/// Viewport-only 2D gizmo, physics debug snapshot, and vertex/joint handle state.
pub struct EditorGizmos2D {
    /// Planar `Vec2` 2D transform gizmo state machine (`W`/`E`/`R`).
    pub gizmo_2d: Gizmo2D,
    /// WGPU MSAA overlay renderer drawing solid filled + dark-haloed 2D transform gizmos.
    pub renderer: Gizmo2DRenderer,
    /// Authoritative `curr_isometry` 2D Physics Debugger toggles and selection filters.
    pub physics_2d_debug: ae_2d::physics::Physics2DDebugOptions,
    /// Reusable CPU snapshot extracted from `Physics2DWorld` (`curr_isometry`) for 2D debugging.
    pub physics_2d_snapshot: ae_2d::physics::Physics2DDebugSnapshot,
    /// Interactive 2D vertex & joint-anchor gizmo handles for Edit-mode viewport manipulation.
    pub physics_2d_handles: Physics2DGizmoTool,
}

/// Dimension-isolated editor gizmo state avoiding unused 3D GPU buffers in 2D sessions.
pub enum EditorGizmosMode {
    /// Pure 2D editor overlay/handle host.
    Mode2D(Box<EditorGizmos2D>),
    /// Pure 3D editor transform/billboard/root-motion host.
    Mode3D(Box<EditorGizmos3D>),
}

/// Top-level editor gizmo and overlay wireframe container owned by [`crate::session::EditorSession`].
pub struct EditorGizmos {
    /// Dimension-specific gizmo state (`Mode2D` or `Mode3D`).
    pub mode: EditorGizmosMode,
    /// Wireframe debug line renderer targeting Pass 1 depth-tested `overlays` (or 2D surface).
    pub debug: DebugRenderer,
    /// Post-tonemap always-on-top wireframe renderer for `LineRenderer` edit handles, selection
    /// outlines, control cages, snap crosshairs, and screen-space marquee rectangles.
    pub line_overlay: DebugRenderer,
    /// Render target format currently bound by `debug`'s pipeline (3D HDR vs 2D surface).
    debug_format: wgpu::TextureFormat,
    /// Depth attachment format bound by `debug`'s pipeline (`None` for 2D overlay passes).
    debug_depth: Option<wgpu::TextureFormat>,
    /// MSAA sample count currently bound by `debug`'s pipeline (`1` for 2D, `scene_msaa` for 3D).
    debug_msaa: u32,
    /// Interactive `LineRenderer` viewport authoring state (multi-select, append, simplify preview).
    pub line_edit: LineEditTool,
    /// Reusable scratch buffer storing per-frame dynamic debug/gizmo lines.
    pub debug_lines_scratch: Vec<DebugLineVertex>,
    /// Reusable scratch buffer storing always-on-top `LineRenderer` edit overlay vertices.
    pub line_overlay_scratch: Vec<DebugLineVertex>,
    /// Reusable world-space control-point buffer for `LineRenderer` overlay assembly.
    pub line_world_pts_scratch: Vec<[f32; 3]>,
    /// Reusable `glam::Vec3` input buffer for `CatmullRom` overlay subdivision.
    pub line_raw_glam_scratch: Vec<ae_transform::glam::Vec3>,
    /// Reusable `glam::Vec3` output buffer for `CatmullRom` overlay subdivision.
    pub line_spine_glam_scratch: Vec<ae_transform::glam::Vec3>,
    /// Reusable `[f32; 3]` spine buffer passed to `build_line_edit_overlay`.
    pub line_spine_arr_scratch: Vec<[f32; 3]>,
}

impl EditorGizmos {
    /// Allocates GPU overlay renderers exclusively for the active `is_2d` dimension mode.
    #[must_use]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        overlay_msaa: u32,
        debug_format: wgpu::TextureFormat,
        scene_msaa: u32,
        is_2d: bool,
    ) -> Self {
        let debug_depth = (!is_2d).then_some(wgpu::TextureFormat::Depth32Float);
        let debug_msaa = if is_2d { 1 } else { scene_msaa.max(1) };
        let mode = if is_2d {
            EditorGizmosMode::Mode2D(Box::new(EditorGizmos2D {
                gizmo_2d: Gizmo2D::new(),
                renderer: Gizmo2DRenderer::new(device, surface_format, overlay_msaa),
                physics_2d_debug: ae_2d::physics::Physics2DDebugOptions::default(),
                physics_2d_snapshot: ae_2d::physics::Physics2DDebugSnapshot::default(),
                physics_2d_handles: Physics2DGizmoTool::new(),
            }))
        } else {
            EditorGizmosMode::Mode3D(Box::new(EditorGizmos3D {
                transform: TransformGizmo::new(),
                renderer: GizmoRenderer::new(device, surface_format, overlay_msaa),
                billboards: BillboardSystem::new(device, queue, surface_format, overlay_msaa),
                root_motion_preview: true,
                root_motion_clip: None,
                root_motion_scrub_norm: 0.0,
                root_motion_trail_scratch: Vec::new(),
                root_motion_warp_scratch: Vec::new(),
            }))
        };
        Self {
            mode,
            debug: DebugRenderer::new_with_depth(device, debug_format, debug_depth, debug_msaa),
            line_overlay: DebugRenderer::new_with_depth(device, surface_format, None, overlay_msaa),
            debug_format,
            debug_depth,
            debug_msaa,
            line_edit: LineEditTool::new(),
            debug_lines_scratch: Vec::new(),
            line_overlay_scratch: Vec::new(),
            line_world_pts_scratch: Vec::new(),
            line_raw_glam_scratch: Vec::new(),
            line_spine_glam_scratch: Vec::new(),
            line_spine_arr_scratch: Vec::new(),
        }
    }

    /// Returns an immutable reference to 2D gizmo state when running in `Mode2D`.
    #[inline]
    #[must_use]
    pub fn as_2d(&self) -> Option<&EditorGizmos2D> {
        match &self.mode {
            EditorGizmosMode::Mode2D(g2d) => Some(g2d),
            EditorGizmosMode::Mode3D(_) => None,
        }
    }

    /// Returns a mutable reference to 2D gizmo state when running in `Mode2D`.
    #[inline]
    pub fn as_2d_mut(&mut self) -> Option<&mut EditorGizmos2D> {
        match &mut self.mode {
            EditorGizmosMode::Mode2D(g2d) => Some(g2d),
            EditorGizmosMode::Mode3D(_) => None,
        }
    }

    /// Returns an immutable reference to 3D gizmo state when running in `Mode3D`.
    #[inline]
    #[must_use]
    pub fn as_3d(&self) -> Option<&EditorGizmos3D> {
        match &self.mode {
            EditorGizmosMode::Mode3D(g3d) => Some(g3d),
            EditorGizmosMode::Mode2D(_) => None,
        }
    }

    /// Returns a mutable reference to 3D gizmo state when running in `Mode3D`.
    #[inline]
    pub fn as_3d_mut(&mut self) -> Option<&mut EditorGizmos3D> {
        match &mut self.mode {
            EditorGizmosMode::Mode3D(g3d) => Some(g3d),
            EditorGizmosMode::Mode2D(_) => None,
        }
    }

    /// Returns disjoint mutable references to 2D state and the shared dynamic debug line buffer.
    #[inline]
    pub fn split_2d_and_lines_mut(
        &mut self,
    ) -> (Option<&mut EditorGizmos2D>, &mut Vec<DebugLineVertex>) {
        let g2d = match &mut self.mode {
            EditorGizmosMode::Mode2D(g2d) => Some(&mut **g2d),
            EditorGizmosMode::Mode3D(_) => None,
        };
        (g2d, &mut self.debug_lines_scratch)
    }

    /// Returns disjoint mutable references to 3D state and the shared dynamic debug line buffer.
    #[inline]
    pub fn split_3d_and_lines_mut(
        &mut self,
    ) -> (Option<&mut EditorGizmos3D>, &mut Vec<DebugLineVertex>) {
        let g3d = match &mut self.mode {
            EditorGizmosMode::Mode3D(g3d) => Some(&mut **g3d),
            EditorGizmosMode::Mode2D(_) => None,
        };
        (g3d, &mut self.debug_lines_scratch)
    }

    /// Returns active viewport interaction gizmo targets for pointer routing.
    #[inline]
    pub fn interaction_targets_mut(
        &mut self,
    ) -> (
        Option<&mut TransformGizmo>,
        Option<&mut Gizmo2D>,
        Option<&mut Physics2DGizmoTool>,
    ) {
        match &mut self.mode {
            EditorGizmosMode::Mode2D(g2d) => (
                None,
                Some(&mut g2d.gizmo_2d),
                Some(&mut g2d.physics_2d_handles),
            ),
            EditorGizmosMode::Mode3D(g3d) => (Some(&mut g3d.transform), None, None),
        }
    }

    /// Returns `true` when any active 2D or 3D gizmo/handle drag is in progress.
    #[inline]
    #[must_use]
    pub fn is_any_dragging(&self) -> bool {
        match &self.mode {
            EditorGizmosMode::Mode2D(g2d) => {
                g2d.gizmo_2d.dragging || g2d.physics_2d_handles.is_dragging()
            }
            EditorGizmosMode::Mode3D(g3d) => g3d.transform.is_dragging,
        }
    }

    /// Rebuilds the debug wireframe pipeline when color format, depth format, or MSAA samples change.
    pub fn ensure_debug_format(
        &mut self,
        device: &wgpu::Device,
        target_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        msaa_samples: u32,
    ) {
        let target_msaa = msaa_samples.max(1);
        if self.debug_format != target_format
            || self.debug_depth != depth_format
            || self.debug_msaa != target_msaa
        {
            self.debug.rebuild_pipeline_with_depth(
                device,
                target_format,
                depth_format,
                target_msaa,
            );
            self.debug_format = target_format;
            self.debug_depth = depth_format;
            self.debug_msaa = target_msaa;
        }
    }

    /// Rebuilds MSAA-dependent editor overlay pipelines after graphics setting changes.
    pub fn rebuild_for_msaa(
        &mut self,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        overlay_msaa: u32,
        debug_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
        debug_msaa: u32,
    ) {
        let target_msaa = debug_msaa.max(1);
        match &mut self.mode {
            EditorGizmosMode::Mode3D(g3d) => {
                g3d.renderer
                    .rebuild_pipeline(device, surface_format, overlay_msaa);
                g3d.billboards
                    .rebuild_pipeline(device, surface_format, overlay_msaa);
            }
            EditorGizmosMode::Mode2D(g2d) => {
                g2d.renderer
                    .rebuild_pipeline(device, surface_format, overlay_msaa);
            }
        }
        self.debug
            .rebuild_pipeline_with_depth(device, debug_format, depth_format, target_msaa);
        self.line_overlay
            .rebuild_pipeline_with_depth(device, surface_format, None, overlay_msaa);
        self.debug_format = debug_format;
        self.debug_depth = depth_format;
        self.debug_msaa = target_msaa;
    }
}
