// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Typed action intents and persistent widget interaction state for the `LineRenderer` Inspector.
//!
//! Decouples `ae_editor_ui` from `ae_editor_app` / `ae_scene` disk persistence while keeping
//! curve and gradient editor interaction indices explicit inside `InspectorPanelState`.

use ae_gizmos::LineEditMode;
use irisui::widgets::declarative::widget::{CurveEditorState, GradientEditorState};

/// Identifies which [`ae_plugin_api::LineRenderer`] asset slot an Inspector picker targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineAssetSlot {
    /// Primary albedo/mask texture (`LineRenderer::texture`).
    Texture,
    /// Optional custom WGSL shader (`LineRenderer::custom_shader`).
    CustomShader,
    /// Secondary independent UV1 texture (`LineRenderer::uv1.texture`).
    Uv1Texture,
}

/// Discrete editor host actions emitted by the `LineRenderer` Inspector card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LineUiAction {
    /// Tessellates `entity`'s [`ae_plugin_api::LineRenderer`] into target-local space, writes
    /// `Assets/BakedLines/<guid>.aemesh`, uploads it via `AssetManager`, and assigns `ModelId`.
    BakeToModel(ae_ecs::Entity),
    /// Simplifies `entity`'s [`ae_plugin_api::LineRenderer`] spine into a `Collider2D`
    /// (`ColliderShape2D::Polyline`) component using `tolerance` world units.
    BakeToCollider2D {
        /// Target entity owning the `LineRenderer` and receiving `Collider2D`.
        entity: ae_ecs::Entity,
        /// Ramer-Douglas-Peucker simplification tolerance in world units (`>= 0.0`).
        tolerance: f32,
    },
    /// Switches the active viewport `LineEditTool` authoring mode.
    SetEditMode {
        /// Target `LineRenderer` entity.
        entity: ae_ecs::Entity,
        /// Desired authoring mode (`Off`, `SelectPoints`, `ContinuousAppend`).
        mode: LineEditMode,
    },
    /// Toggles grid snapping during `LineRenderer` point append and handle dragging.
    SetSnapToGrid(bool),
    /// Toggles 3D surface raycast snapping during `ContinuousAppend` point placement.
    SetSnapToSurface(bool),
    /// Enables or clears the dashed-red `Simplify` preview overlay for `entity`.
    SetSimplifyPreview {
        /// Target `LineRenderer` entity.
        entity: ae_ecs::Entity,
        /// Active tolerance in local line units (`None` disables preview).
        tolerance: Option<f32>,
    },
    /// Commits 3D `Simplify` removal onto `entity` with Undo/Redo and clears preview.
    ApplySimplify {
        /// Target `LineRenderer` entity.
        entity: ae_ecs::Entity,
        /// Simplification tolerance in local line units (`> 0.0`).
        tolerance: f32,
    },
    /// Deletes currently selected control points on `entity` with Undo/Redo.
    DeleteSelectedPoints(ae_ecs::Entity),
    /// Opens a native file dialog to pick and bind a texture or WGSL shader asset slot.
    PickAssetSlot {
        /// Target `LineRenderer` entity.
        entity: ae_ecs::Entity,
        /// Target slot to populate.
        slot: LineAssetSlot,
    },
}

/// Persistent UI selection and authoring toolbar state for the `LineRenderer` Inspector card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineRendererEditorState {
    /// Active keyframe selection and drag tracking state for `width_curve`.
    pub curve_state: CurveEditorState,
    /// Active keyframe selection and drag tracking state for `twist_curve`.
    pub twist_curve_state: CurveEditorState,
    /// Active stop selection and drag tracking state for `color_gradient`.
    pub gradient_state: GradientEditorState,
    /// Active pagination page (`0`-based, 16 rows/page) for `points`.
    pub points_page: usize,
    /// Active pagination page (`0`-based, 16 rows/page) for `CustomProfile` vertices.
    pub profile_page: usize,
    /// Active pagination page (`0`-based, 16 rows/page) for `point_attributes`.
    pub attrs_page: usize,
    /// Mirrored viewport authoring mode (`Off`, `SelectPoints`, `ContinuousAppend`).
    pub edit_mode: LineEditMode,
    /// Mirrored grid-snap toggle for line authoring.
    pub snap_to_grid: bool,
    /// Mirrored 3D surface-raycast snap toggle for line authoring.
    pub snap_to_surface: bool,
    /// Whether live `Simplify` preview is active.
    pub simplify_preview: bool,
    /// Tolerance value shown in the `Simplify` controls.
    pub simplify_tolerance: f32,
}

impl Default for LineRendererEditorState {
    fn default() -> Self {
        Self {
            curve_state: CurveEditorState::default(),
            twist_curve_state: CurveEditorState::default(),
            gradient_state: GradientEditorState::default(),
            points_page: 0,
            profile_page: 0,
            attrs_page: 0,
            edit_mode: LineEditMode::Off,
            snap_to_grid: false,
            snap_to_surface: false,
            simplify_preview: false,
            simplify_tolerance: 0.15,
        }
    }
}

impl crate::ui::editor_ui::EngineUi {
    /// Mirrors live `LineEditTool` mode and snap state into the `LineRenderer` Inspector card.
    pub fn sync_line_edit_state(
        &mut self,
        edit_mode: LineEditMode,
        snap_to_grid: bool,
        snap_to_surface: bool,
        simplify_preview: bool,
    ) {
        self.host
            .panel_state_mut::<crate::ui::iris_bridge::inspector::InspectorPanelState>(
                &crate::ui::PanelId::Inspector,
            )
            .into_iter()
            .for_each(|inspector| {
                inspector.line_editor.edit_mode = edit_mode;
                inspector.line_editor.snap_to_grid = snap_to_grid;
                inspector.line_editor.snap_to_surface = snap_to_surface;
                inspector.line_editor.simplify_preview = simplify_preview;
            });
    }
}
