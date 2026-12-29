// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # ScriptTag Component Inspector Card
//!
//! Renders the declarative inspector card for [`ae_plugin_api::ScriptTag`], enabling
//! gameplay tag editing for cross-script entity queries without inspecting display names.

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Renders the declarative [`ae_plugin_api::ScriptTag`] component card into [`UiScope`] if
/// present on `entity`.
pub fn draw_script_tag_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::ScriptTag>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "ScriptTagCard",
            "ScriptTag",
            "Script Tag",
            "🏷",
            Color::rgba(0.22, 0.84, 0.72, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_TAG),
        action_bus,
        |card, tag| {
            fields::prop_text(card, "Tag", &mut tag.tag, "e.g. enemy, pickup...");
            card.label_desc(
                "ScriptTagDesc",
                "Interned numeric tag queryable across WASM and Rhai scripts.",
            );
        },
    );
}
