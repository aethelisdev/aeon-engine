// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Velocity2D Component Inspector Card
//!
//! Declarative inspector view for planar [`ae_plugin_api::Velocity2D`].

use ae_plugin_api::Velocity2D;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::icons::ICON_TRANSLATE;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;

fn draw_velocity_2d_body(card: &mut UiScope<'_>, vel: &mut Velocity2D) {
    fields::prop_vec2_xy(card, "Linear Vel", &mut vel.linear, 0.1);
    fields::prop_f32(
        card,
        "Angular (rad/s)",
        &mut vel.angular,
        -500.0..=500.0,
        0.05,
    );
}

/// Renders the declarative [`Velocity2D`] inspector card if present on `entity`.
pub fn draw_velocity_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<Velocity2D>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "Velocity2DCard",
            "Velocity2D",
            "Velocity2D",
            "➤",
            Color::rgba(0.32, 0.88, 0.65, 1.0),
        )
        .atlas_icon(ICON_TRANSLATE),
        action_bus,
        draw_velocity_2d_body,
    );
}
