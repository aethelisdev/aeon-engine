// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Typed action intents and persistent widget interaction state for the `LineRenderer` Inspector.
//!
//! Decouples `ae_editor_ui` from `ae_editor_app` / `ae_scene` disk persistence while keeping
//! curve and gradient editor interaction indices explicit inside `InspectorPanelState`.

use irisui::widgets::declarative::widget::{CurveEditorState, GradientEditorState};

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
}

/// Persistent UI selection and drag state for the `LineRenderer` Inspector card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineRendererEditorState {
    /// Active keyframe selection and drag tracking state for `width_curve`.
    pub curve_state: CurveEditorState,
    /// Active stop selection and drag tracking state for `color_gradient`.
    pub gradient_state: GradientEditorState,
}
