// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Persistent Editor State and Session Context for the UI Designer.

use crate::breakpoints::{UiBreakpointPreset, resolve_active_canvas_size};
use crate::editors::{
    UiActionGraphEditorState, UiAnimEditorState, UiBindingEditorState, UiStateMachineGraph,
    UiThemeLocEditorState,
};
use crate::layout_ops::UiResizeHandle;
use crate::preview::{
    MockViewModelPreview, UiDpiScaleCurve, UiDpiScalePoint, UiFlowPrototypeState,
    UiPseudoStateLock, UiSizingMode, UiTemplateCatalogState, UiTextDiffReport,
};
use crate::snapping::SnapGuideLine;
use crate::types::{CanvasAspectRatio, UiDragState};
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiElement, UiRect, UiRenderTransform};
use std::collections::BTreeSet;

/// Active perimeter resize handle drag session supporting both single-entity and multi-selection
/// group scaling with atomic Undo/Redo snapshots.
#[derive(Debug, Clone, PartialEq)]
pub struct UiResizeDragState {
    /// Active perimeter resize handle being dragged.
    pub handle: UiResizeHandle,
    /// Bounding box enclosing all participating elements at drag start.
    pub initial_group_rect: UiRect,
    /// Pre-drag snapshots of every selected unlocked element being resized.
    pub initial_elements: Vec<(Entity, UiElement)>,
    /// Parent canvas bounds at drag start.
    pub parent_rect: UiRect,
}

impl UiResizeDragState {
    /// Returns the leading entity participating in this resize drag, if any.
    #[inline]
    #[must_use]
    pub fn primary_entity(&self) -> Option<Entity> {
        self.initial_elements.first().map(|(e, _)| *e)
    }

    /// Returns `true` when this drag session matches `handle` and the exact `entities` slice.
    #[must_use]
    pub fn matches(&self, handle: UiResizeHandle, entities: &[(Entity, UiElement)]) -> bool {
        self.handle == handle
            && self.initial_elements.len() == entities.len()
            && self
                .initial_elements
                .iter()
                .zip(entities.iter())
                .all(|((a, _), (b, _))| a == b)
    }
}

/// Active rotation handle drag session capturing the pre-drag [`UiRenderTransform`] for Undo/Redo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiRotateDragState {
    /// Selected entity currently being rotated.
    pub entity: Entity,
    /// Snapshot of [`UiRenderTransform`] at drag start used for Undo/Redo diffs.
    pub initial_transform: UiRenderTransform,
    /// Selection bounding-box center in virtual canvas coordinates.
    pub center: [f32; 2],
    /// Initial handle angle in degrees relative to `center`.
    pub start_angle_deg: f32,
}

/// Active pivot handle drag session preserving visual bounds via `set_pivot_keep_rect`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPivotDragState {
    /// Selected entity whose pivot is being dragged.
    pub entity: Entity,
    /// Snapshot of [`UiElement`] at drag start used for Undo/Redo diffs.
    pub initial_element: UiElement,
    /// Parent canvas bounds at drag start.
    pub parent_rect: UiRect,
    /// Element visual rectangle at drag start in virtual canvas coordinates.
    pub visual_rect: UiRect,
}

/// Active sub-tab selected inside the visual logic editors bottom dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiLogicEditorTab {
    /// Visual [`UiStateMachineGraph`] state/transition editor.
    #[default]
    StateMachine,
    /// No-code `.aeuiaction` `Trigger -> Action` rule graph editor.
    ActionGraph,
    /// Visual MVVM binding, converter, `.aeuitheme`/`.aeuistyle` token, and `.aeuiloc` editors.
    DataAndTokens,
}

/// Display filter controlling which rows appear inside the Usage Scanner report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiUsageFilterMode {
    /// Displays both dependency edges and orphan asset entries.
    #[default]
    All,
    /// Displays only dependency edges (`source -> target`).
    Edges,
    /// Displays only unreferenced orphan asset entries.
    Orphans,
}

/// Cross-asset UI dependency report surfaced in the UI Designer Prototype pane.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiUsageScanSummary {
    /// Total UI text asset documents scanned.
    pub doc_count: usize,
    /// Total resolved dependency edges detected across documents.
    pub edge_count: usize,
    /// Number of assets not referenced by any other scanned document.
    pub orphan_count: usize,
    /// Sorted `(source_doc, target_ref)` dependency edges discovered during the scan.
    pub edges: Vec<(String, String)>,
    /// Sorted unreferenced orphan document paths discovered during the scan.
    pub orphans: Vec<String>,
}

/// Persistent editor state for the UI Designer canvas panel.
///
/// Selection itself remains owned exclusively by `EditorState` (single source of truth).
#[derive(Debug, Clone)]
pub struct UiDesignerState {
    /// Active target resolution aspect ratio preset.
    pub aspect_ratio: CanvasAspectRatio,
    /// Optional responsive device breakpoint overriding [`Self::aspect_ratio`] dimensions.
    pub active_breakpoint: Option<UiBreakpointPreset>,
    /// Whether SafeArea insets and foldable hinge exclusion overlays are rendered.
    pub show_safe_area_guides: bool,
    /// Whether the right-hand WCAG accessibility & contrast auditor pane is visible.
    pub show_audit_pane: bool,
    /// Design-time Mock ViewModel override state for binding previews.
    pub mock_vm: MockViewModelPreview,
    /// Persistent `.aeuianim` timeline & keyframe curve editor session state.
    pub anim_editor: UiAnimEditorState,
    /// Persistent visual state machine transition graph editor state.
    pub state_machine_editor: UiStateMachineGraph,
    /// Last validated runtime state machine compiled from [`Self::state_machine_editor`].
    pub compiled_state_machine: Option<ae_ui_reactive::animation::UiStateMachine>,
    /// Persistent no-code `.aeuiaction` interaction rule graph editor state.
    pub action_graph_editor: UiActionGraphEditorState,
    /// Persistent visual MVVM binding & converter editor state.
    pub binding_editor: UiBindingEditorState,
    /// Persistent `.aeuitheme` / `.aeuistyle` / `.aeuiloc` live editor state.
    pub theme_loc_editor: UiThemeLocEditorState,
    /// Persistent typed `.aeuitemplate` and `Size x State` variant catalog state.
    pub template_catalog: UiTemplateCatalogState,
    /// Persistent in-editor clickable `.aeuiflow` live prototype runner state.
    pub flow_prototype: UiFlowPrototypeState,
    /// Latest cross-asset UI dependency scan summary (`docs`, `edges`, `orphans`).
    pub usage_scan_summary: Option<UiUsageScanSummary>,
    /// Active filter controlling which Usage Scanner entries are listed.
    pub usage_filter: UiUsageFilterMode,
    /// Zero-based page index inside the paginated Usage Scanner report.
    pub usage_page: usize,
    /// Whether the right-hand Template Catalog & Flow Prototype side pane is visible.
    pub show_prototype_pane: bool,
    /// Whether the right-hand text UI asset diff preview pane is visible.
    pub show_diff_pane: bool,
    /// Active diff preview summary displayed in the Designer diff pane.
    pub asset_diff_preview: UiTextDiffReport,
    /// Whether the bottom logic editors dock (`StateMachine` / `ActionGraph` / `DataAndTokens`) is visible.
    pub show_logic_pane: bool,
    /// Active tab inside the bottom logic editors dock.
    pub active_logic_tab: UiLogicEditorTab,
    /// Viewport zoom scale factor (default = 1.0).
    pub zoom: f32,
    /// 2D pan offset in pixels.
    pub pan_offset: [f32; 2],
    /// Grid snapping interval in pixels (None = free placement).
    pub snap_grid: Option<f32>,
    /// Whether visual anchor pins and distance guidelines are visible.
    pub show_anchor_guides: bool,
    /// Whether the background pixel grid is drawn on the virtual canvas.
    pub show_grid: bool,
    /// Whether the left-hand UI Outliner pane is visible.
    pub show_outliner: bool,
    /// Whether graduated canvas ruler bars are displayed.
    pub show_rulers: bool,
    /// Whether smart edge/center snapping guides are active while dragging.
    pub smart_snap_enabled: bool,
    /// Snap attraction threshold in virtual canvas pixels.
    pub smart_snap_threshold: f32,
    /// Active 9-slice border line drag state (captures pre-drag `UiImage` for Undo/Redo).
    pub nine_slice_drag: Option<crate::nine_slice::NineSliceDragState>,
    /// Preview zoom factor used inside the 9-slice border editor.
    pub nine_slice_zoom: f32,
    /// Preview pan offset used inside the 9-slice border editor.
    pub nine_slice_pan: [f32; 2],
    /// Reference texture dimensions `[width, height]` backing the 9-slice border editor.
    pub nine_slice_texture_size: [f32; 2],
    /// Registered Iris external texture slot backing the live 9-slice preview quad, if available.
    pub nine_slice_texture_id: Option<u64>,
    /// Mapping from `UiImage::sprite_id` to registered Iris external texture slots for canvas rendering.
    pub image_texture_ids: std::collections::BTreeMap<u64, u64>,
    /// Case-insensitive filter string applied inside the UI Outliner.
    pub outliner_search: String,
    /// Entities locked against canvas selection dragging in the UI Designer.
    pub locked_entities: BTreeSet<Entity>,
    /// Bounded Undo/Redo history for outliner entity lock toggles.
    pub lock_history: crate::editors::SnapshotHistory<BTreeSet<Entity>>,
    /// Active single- or multi-element dragging state.
    pub drag_state: Option<UiDragState>,
    /// Active 8-point perimeter resize handle drag session.
    pub resize_drag: Option<UiResizeDragState>,
    /// Active rotation handle drag session.
    pub rotate_drag: Option<UiRotateDragState>,
    /// Active pivot handle drag session.
    pub pivot_drag: Option<UiPivotDragState>,
    /// Live magnetic alignment guide lines emitted while dragging with smart snap enabled.
    pub active_snap_guides: Vec<SnapGuideLine>,
    /// Whether the CPU overdraw heatmap grid overlay is drawn on the virtual canvas.
    pub show_overdraw_heatmap: bool,
    /// Active single-axis sizing mode preview (`Fixed` / `Hug` / `Fill`).
    pub sizing_mode_preview: UiSizingMode,
    /// Forced widget pseudo-state preview lock (`None` / `Hover` / `Pressed` / `Focused` / `Disabled`).
    pub pseudo_state_lock: UiPseudoStateLock,
    /// Piecewise-linear DPI scale curve evaluated against the active canvas width.
    pub dpi_scale_curve: UiDpiScaleCurve,
}

impl Default for UiDesignerState {
    fn default() -> Self {
        Self {
            aspect_ratio: CanvasAspectRatio::Ratio16x9,
            active_breakpoint: None,
            show_safe_area_guides: true,
            show_audit_pane: false,
            mock_vm: MockViewModelPreview::default(),
            anim_editor: UiAnimEditorState::default(),
            state_machine_editor: UiStateMachineGraph::default(),
            compiled_state_machine: None,
            action_graph_editor: UiActionGraphEditorState::default(),
            binding_editor: UiBindingEditorState::default(),
            theme_loc_editor: UiThemeLocEditorState::default(),
            template_catalog: UiTemplateCatalogState::default(),
            flow_prototype: UiFlowPrototypeState::default(),
            usage_scan_summary: None,
            usage_filter: UiUsageFilterMode::All,
            usage_page: 0,
            show_prototype_pane: false,
            show_diff_pane: false,
            asset_diff_preview: UiTextDiffReport::default(),
            show_logic_pane: false,
            active_logic_tab: UiLogicEditorTab::StateMachine,
            zoom: 1.0,
            pan_offset: [0.0, 0.0],
            snap_grid: Some(8.0),
            show_anchor_guides: true,
            show_grid: true,
            show_outliner: true,
            show_rulers: true,
            smart_snap_enabled: true,
            smart_snap_threshold: 6.0,
            nine_slice_drag: None,
            nine_slice_zoom: 1.0,
            nine_slice_pan: [0.0, 0.0],
            nine_slice_texture_size: [64.0, 64.0],
            nine_slice_texture_id: None,
            image_texture_ids: std::collections::BTreeMap::new(),
            outliner_search: String::new(),
            locked_entities: BTreeSet::new(),
            lock_history: crate::editors::SnapshotHistory::default(),
            drag_state: None,
            resize_drag: None,
            rotate_drag: None,
            pivot_drag: None,
            active_snap_guides: Vec::new(),
            show_overdraw_heatmap: false,
            sizing_mode_preview: UiSizingMode::Fixed(160.0),
            pseudo_state_lock: UiPseudoStateLock::None,
            dpi_scale_curve: UiDpiScaleCurve::from_points(&[
                UiDpiScalePoint {
                    width_px: 1280.0,
                    scale: 0.75,
                },
                UiDpiScalePoint {
                    width_px: 1920.0,
                    scale: 1.0,
                },
                UiDpiScalePoint {
                    width_px: 3840.0,
                    scale: 1.5,
                },
            ]),
        }
    }
}

/// Captures pre-drag [`UiElement`] snapshots for `primary` and all unlocked `selected` peers.
#[must_use]
pub fn capture_drag_start(
    world: &World,
    primary: Entity,
    selected: &[Entity],
    locked_entities: &BTreeSet<Entity>,
    anchor_origin: [f32; 2],
) -> Option<UiDragState> {
    if locked_entities.contains(&primary) {
        return None;
    }
    let primary_elem = world.get_copied::<UiElement>(primary).ok()?;
    let initial_elements = if selected.contains(&primary) {
        selected
            .iter()
            .copied()
            .filter(|ent| !locked_entities.contains(ent))
            .filter_map(|ent| world.get_copied::<UiElement>(ent).ok().map(|el| (ent, el)))
            .collect()
    } else {
        vec![(primary, primary_elem)]
    };
    Some(UiDragState {
        entity: primary,
        anchor_origin,
        drag_start_mouse_canvas: [0.0, 0.0],
        initial_offset: primary_elem.anchored_position,
        initial_elements,
    })
}

impl UiDesignerState {
    /// Returns `true` when `entity` is currently locked in the UI Designer outliner.
    #[must_use]
    pub fn is_locked(&self, entity: Entity) -> bool {
        self.locked_entities.contains(&entity)
    }

    /// Toggles the lock state for `entity` and returns the new locked flag (`true` = locked).
    pub fn toggle_lock(&mut self, entity: Entity) -> bool {
        self.lock_history.record(self.locked_entities.clone());
        if self.locked_entities.remove(&entity) {
            false
        } else {
            self.locked_entities.insert(entity);
            true
        }
    }

    /// Reverts the most recent outliner lock toggle.
    pub fn undo_lock(&mut self) -> bool {
        let Some(prev) = self.lock_history.undo(self.locked_entities.clone()) else {
            return false;
        };
        self.locked_entities = prev;
        true
    }

    /// Reapplies the most recently undone outliner lock toggle.
    pub fn redo_lock(&mut self) -> bool {
        let Some(next) = self.lock_history.redo(self.locked_entities.clone()) else {
            return false;
        };
        self.locked_entities = next;
        true
    }

    /// Removes stale entity handles no longer present in `world`.
    pub fn prune_missing_locks(&mut self, world: &World) {
        self.locked_entities.retain(|&ent| world.contains(ent));
    }

    /// Captures pre-drag [`UiElement`] snapshots for `primary` and all unlocked `selected` peers.
    ///
    /// Returns `false` and starts no drag when `primary` is locked or lacks a [`UiElement`].
    pub fn begin_drag(
        &mut self,
        world: &World,
        primary: Entity,
        selected: &[Entity],
        anchor_origin: [f32; 2],
    ) -> bool {
        let Some(drag) = capture_drag_start(
            world,
            primary,
            selected,
            &self.locked_entities,
            anchor_origin,
        ) else {
            return false;
        };
        self.drag_state = Some(drag);
        true
    }

    /// Clears the active drag state and returns its pre-drag snapshots if one was active.
    pub fn take_drag_state(&mut self) -> Option<UiDragState> {
        self.drag_state.take()
    }

    /// Returns the authoritative logical canvas dimensions `[width, height]` accounting for any
    /// active responsive [`UiBreakpointPreset`] override.
    #[must_use]
    pub fn canvas_resolution(&self) -> [f32; 2] {
        resolve_active_canvas_size(self.aspect_ratio, self.active_breakpoint)
    }
}
