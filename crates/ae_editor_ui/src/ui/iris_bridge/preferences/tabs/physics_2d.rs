// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Preferences `Physics 2D` Tab Orchestrator
//!
//! Renders project-wide [`Physics2DSettings`] controls, the shared [`PhysicsMaterial2DAsset`]
//! registry, layer names, and the interactive symmetric 32×32 collision matrix without
//! modifying `crates/irisui/` or using imperative `let` statements.

pub mod layer_matrix;
pub mod materials;
pub mod settings;

use ae_plugin_api::Physics2DSettings;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::physics_2d_types::Physics2DUiAction;
use crate::ui::types::EngineUiAction;

/// Builds the complete `Physics 2D` Preferences tab inside `scroll_col`.
pub fn build_physics_2d_tab(
    scroll_col: &mut UiScope<'_>,
    current_settings: Option<&Physics2DSettings>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scroll_col.edit_snapshot_with(
        action_bus,
        &current_settings.cloned().unwrap_or_default(),
        |s, bus, draft| {
            settings::draw_physics_2d_settings_section(s, draft);
            materials::draw_physics_2d_materials_section(s, draft, bus);
            layer_matrix::draw_physics_2d_layer_matrix_section(s, draft);
        },
        |bus, _, updated| {
            bus.emit(EngineUiAction::Physics2D(
                Physics2DUiAction::UpdateSettings(Box::new(updated)),
            ));
        },
    );
}
