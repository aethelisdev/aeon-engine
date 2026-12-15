// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # ConstantForce2D Component Inspector Card
//!
//! Declarative inspector view for continuous planar [`ae_plugin_api::ConstantForce2D`].

use ae_plugin_api::ConstantForce2D;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::icons::ICON_SPARKLE;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_with;
use crate::ui::types::EngineUiAction;

fn draw_constant_force_2d_body(card: &mut UiScope<'_>, cf: &mut ConstantForce2D) {
    card.card_header_desc(
        CardHeaderDescriptor::new("ConstantForce2D")
            .icon("⚡")
            .atlas_icon(ICON_SPARKLE)
            .color(Color::rgba(0.95, 0.68, 0.25, 1.0))
            .action("×", UiScope::action_tag("ConstantForce2D")),
    );
    card.prop_bool("Enabled:", &mut cf.enabled);
    card.prop_vec2_xy("World Force:", &mut cf.force, 0.2);
    card.prop_vec2_xy("Relative Force:", &mut cf.relative_force, 0.2);
    card.prop_f32("Torque:", &mut cf.torque, -100_000.0..=100_000.0, 0.1);
}

/// Renders the declarative [`ConstantForce2D`] inspector card if present on `entity`.
pub fn draw_constant_force_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_with::<ConstantForce2D>(
        scope,
        world,
        entity,
        "ConstantForce2D",
        action_bus,
        |s, cf| {
            s.card_panel("ConstantForce2DCard", |card| {
                draw_constant_force_2d_body(card, cf)
            });
        },
    );
}
