// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Velocity2D Component Inspector Card
//!
//! Declarative inspector view for planar [`ae_plugin_api::Velocity2D`].

use ae_plugin_api::Velocity2D;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::icons::ICON_TRANSLATE;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_with;
use crate::ui::types::EngineUiAction;

/// Renders the declarative [`Velocity2D`] inspector card if present on `entity`.
pub fn draw_velocity_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_with::<Velocity2D>(scope, world, entity, "Velocity2D", action_bus, |s, vel| {
        s.card_panel("Velocity2DCard", |card| {
            card.card_header_desc(
                CardHeaderDescriptor::new("Velocity2D")
                    .icon("➤")
                    .atlas_icon(ICON_TRANSLATE)
                    .color(Color::rgba(0.32, 0.88, 0.65, 1.0))
                    .action("×", UiScope::action_tag("Velocity2D")),
            );
            card.prop_vec2_xy("Linear Vel:", &mut vel.linear, 0.1);
            card.prop_f32(
                "Angular Vel (rad/s):",
                &mut vel.angular,
                -500.0..=500.0,
                0.05,
            );
        });
    });
}
