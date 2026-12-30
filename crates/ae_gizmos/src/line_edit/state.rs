// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure CPU state machine for `LineRenderer` viewport authoring (multi-select, box selection,
//! continuous append mode, `Simplify` preview, and grid/surface snap toggles).

/// Active viewport authoring mode for a selected `LineRenderer`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineEditMode {
    /// Standard object manipulation; only selection outline renders.
    #[default]
    Off,
    /// Interactive control-point selection, `Shift`-toggle, box-select, and handle dragging.
    SelectPoints,
    /// Clicking in the viewport continuously appends new points; `Esc` or right-click finishes.
    ContinuousAppend,
}

/// Interactive 3D handle representing one control point on the active `LineRenderer`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineHandle {
    /// Zero-based control-point index inside `LineRenderer::points`.
    pub index: usize,
    /// World-space handle coordinate `[x, y, z]`.
    pub world_pos: [f32; 3],
}

/// Stateful controller managing multi-point selection, box selection, continuous append mode,
/// simplify preview indices, and snap flags for `LineRenderer` viewport authoring.
#[derive(Debug, Clone, Default)]
pub struct LineEditTool {
    /// Packed `Entity::to_bits().get()` of the line currently being edited, if any.
    pub active_entity_bits: Option<u64>,
    /// Current viewport authoring mode (`Off`, `SelectPoints`, `ContinuousAppend`).
    pub mode: LineEditMode,
    /// Sorted, deduplicated indices of selected control points.
    pub selected_points: Vec<usize>,
    /// Control-point index currently under the editor pointer.
    pub hovered_point: Option<usize>,
    /// Whether selected handles are currently being dragged.
    pub dragging: bool,
    /// Last world-space cursor position projected onto the active handle-drag plane.
    pub drag_last_world: Option<[f32; 3]>,
    /// Snapshot of original control points captured when a handle drag starts for atomic Undo.
    pub drag_start_points: Option<Vec<[f32; 3]>>,
    /// Live snapped world-space ghost position previewed during `ContinuousAppend`.
    pub hover_preview_world: Option<[f32; 3]>,
    /// Screen-space drag start corner during box selection.
    pub box_select_start: Option<[f32; 2]>,
    /// Screen-space drag end corner during box selection.
    pub box_select_end: Option<[f32; 2]>,
    /// Active `Simplify` preview tolerance in world units (`None` disables preview).
    pub simplify_preview_tolerance: Option<f32>,
    /// Cached `LineRenderer::geometry_revision` backing `simplify_removed_indices`.
    pub simplify_cached_revision: Option<u64>,
    /// Cached tolerance bit pattern backing `simplify_removed_indices`.
    pub simplify_cached_tolerance_bits: Option<u32>,
    /// Sorted indices that would be removed if the active simplify preview is confirmed.
    pub simplify_removed_indices: Vec<usize>,
    /// Snaps appended/moved points onto the active editor grid interval.
    pub snap_to_grid: bool,
    /// Snaps appended/moved points onto 3D scene geometry surfaces via raycast.
    pub snap_to_surface: bool,
}

impl LineEditTool {
    /// Creates a clean `LineEditTool` in [`LineEditMode::Off`].
    #[inline]
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Synchronizes target entity identity, clearing stale selection/preview when switching entities.
    pub fn sync_entity(&mut self, entity_bits: Option<u64>) {
        if self.active_entity_bits != entity_bits {
            self.active_entity_bits = entity_bits;
            self.selected_points.clear();
            self.hovered_point = None;
            self.dragging = false;
            self.drag_last_world = None;
            self.drag_start_points = None;
            self.hover_preview_world = None;
            self.box_select_start = None;
            self.box_select_end = None;
            self.simplify_preview_tolerance = None;
            self.simplify_cached_revision = None;
            self.simplify_cached_tolerance_bits = None;
            self.simplify_removed_indices.clear();
            if entity_bits.is_none() {
                self.mode = LineEditMode::Off;
            }
        }
    }

    /// Returns `true` when this tool's cached selection belongs to `entity_bits`.
    #[inline]
    #[must_use]
    pub fn is_active_for(&self, entity_bits: u64) -> bool {
        self.active_entity_bits == Some(entity_bits)
    }

    /// Starts an interactive drag across currently selected control points.
    pub fn begin_drag(&mut self, world_anchor: [f32; 3], original_points: Vec<[f32; 3]>) {
        self.dragging = true;
        self.drag_last_world = Some(world_anchor);
        self.drag_start_points = Some(original_points);
    }

    /// Finishes an active drag and returns the original points snapshot for atomic Undo commit.
    pub fn end_drag(&mut self) -> Option<Vec<[f32; 3]>> {
        self.dragging = false;
        self.drag_last_world = None;
        self.drag_start_points.take()
    }

    /// Returns `true` when `index` is currently selected.
    #[inline]
    #[must_use]
    pub fn is_selected(&self, index: usize) -> bool {
        self.selected_points.binary_search(&index).is_ok()
    }

    /// Replaces selection with a single control-point index.
    pub fn select_single(&mut self, index: usize) {
        self.selected_points.clear();
        self.selected_points.push(index);
    }

    /// Toggles membership of `index` inside the sorted selection set (`Shift`-click behavior).
    pub fn toggle_point(&mut self, index: usize) {
        match self.selected_points.binary_search(&index) {
            Ok(pos) => {
                self.selected_points.remove(pos);
            }
            Err(pos) => {
                self.selected_points.insert(pos, index);
            }
        }
    }

    /// Applies screen-space box selection indices (replacing or unioning when `additive` is true).
    pub fn apply_box_selection(&mut self, indices: &[usize], additive: bool) {
        if !additive {
            self.selected_points.clear();
        }
        for &idx in indices {
            if let Err(pos) = self.selected_points.binary_search(&idx) {
                self.selected_points.insert(pos, idx);
            }
        }
        self.box_select_start = None;
        self.box_select_end = None;
    }

    /// Removes out-of-range selected indices after external point deletions or simplify commits.
    pub fn clamp_to_len(&mut self, point_count: usize) {
        self.selected_points.retain(|&i| i < point_count);
        self.simplify_removed_indices.retain(|&i| i < point_count);
        if self.hovered_point.is_some_and(|i| i >= point_count) {
            self.hovered_point = None;
        }
    }

    /// Clears all selected control points and any active drag/box-select gesture.
    pub fn clear_selection(&mut self) {
        self.selected_points.clear();
        self.dragging = false;
        self.drag_last_world = None;
        self.drag_start_points = None;
        self.box_select_start = None;
        self.box_select_end = None;
    }

    /// Enters [`LineEditMode::ContinuousAppend`] mode for the active entity.
    pub fn begin_continuous_append(&mut self) {
        self.mode = LineEditMode::ContinuousAppend;
        self.dragging = false;
        self.drag_last_world = None;
        self.drag_start_points = None;
        self.box_select_start = None;
        self.box_select_end = None;
    }

    /// Updates the active simplify preview state, ignoring non-finite or negative tolerances.
    pub fn set_simplify_preview(&mut self, tolerance: Option<f32>, mut removed: Vec<usize>) {
        match tolerance.filter(|t| t.is_finite() && *t >= 0.0) {
            Some(tol) => {
                removed.sort_unstable();
                removed.dedup();
                self.simplify_preview_tolerance = Some(tol);
                self.simplify_cached_tolerance_bits = Some(tol.to_bits());
                self.simplify_removed_indices = removed;
            }
            None => {
                self.simplify_preview_tolerance = None;
                self.simplify_cached_revision = None;
                self.simplify_cached_tolerance_bits = None;
                self.simplify_removed_indices.clear();
            }
        }
    }

    /// Cancels transient gestures (`box_select`, `simplify` preview) or exits `ContinuousAppend`
    /// on `Esc` / right-click, returning `true` if any state changed.
    pub fn cancel_or_exit_mode(&mut self) -> bool {
        if self.dragging {
            self.dragging = false;
            self.drag_last_world = None;
            self.drag_start_points = None;
            return true;
        }
        if self.box_select_start.is_some() || self.box_select_end.is_some() {
            self.box_select_start = None;
            self.box_select_end = None;
            return true;
        }
        if self.simplify_preview_tolerance.is_some() {
            self.simplify_preview_tolerance = None;
            self.simplify_cached_revision = None;
            self.simplify_cached_tolerance_bits = None;
            self.simplify_removed_indices.clear();
            return true;
        }
        match self.mode {
            LineEditMode::ContinuousAppend => {
                self.mode = LineEditMode::SelectPoints;
                self.hover_preview_world = None;
                true
            }
            LineEditMode::SelectPoints => {
                self.mode = LineEditMode::Off;
                self.dragging = false;
                self.hover_preview_world = None;
                true
            }
            LineEditMode::Off => false,
        }
    }
}
