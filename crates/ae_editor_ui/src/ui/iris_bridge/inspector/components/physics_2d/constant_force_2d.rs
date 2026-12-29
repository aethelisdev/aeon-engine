// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # ConstantForce2D Component Inspector Card
//!
//! Declarative inspector view for continuous planar [`ae_plugin_api::ConstantForce2D`].

use ae_plugin_api::ConstantForce2D;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::icons::ICON_LIGHTNING;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;

fn draw_constant_force_2d_body(card: &mut UiScope<'_>, cf: &mut ConstantForce2D) {
    fields::prop_bool(card, "Enabled", &mut cf.enabled);
    fields::prop_vec2_xy(card, "World Force", &mut cf.force, 0.2);
    fields::prop_vec2_xy(card, "Relative Force", &mut cf.relative_force, 0.2);
    fields::prop_f32(card, "Torque", &mut cf.torque, -100_000.0..=100_000.0, 0.1);
}

/// Renders the declarative [`ConstantForce2D`] inspector card if present on `entity`.
pub fn draw_constant_force_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ConstantForce2D>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "ConstantForce2DCard",
            "ConstantForce2D",
            "ConstantForce2D",
            "",
            Color::rgba(0.95, 0.68, 0.25, 1.0),
        )
        .atlas_icon(ICON_LIGHTNING),
        action_bus,
        draw_constant_force_2d_body,
    );
}
