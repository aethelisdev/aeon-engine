// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Trigger Zone Component Inspector Card
//!
//! Provides a declarative inspector card for proximity-activated trigger zones and elevation targets.

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

#[inline]
const fn trigger_status_text(is_triggered: bool) -> &'static str {
    if is_triggered {
        "Status: ● ACTIVATED"
    } else {
        "Status: ○ IDLE"
    }
}

#[inline]
fn trigger_status_color(theme: Theme, is_triggered: bool) -> Color {
    if is_triggered {
        theme.success
    } else {
        theme.text_muted
    }
}

/// Renders the declarative Trigger Zone component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates speed scrubber, target position 3D vector, and proximity status pill inside a
/// collapsible Inspector section.
pub fn draw_trigger_zone_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::TriggerZone>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "TriggerZoneCard",
            "TriggerZone",
            "Trigger Zone",
            "",
            Color::rgba(0.98, 0.80, 0.15, 1.0),
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_LIGHTNING),
        action_bus,
        |card, zone| {
            fields::prop_f32(card, "Speed (m/s)", &mut zone.speed, 0.0..=100.0, 0.1);
            fields::prop_vec3(card, "Target Pos", &mut zone.target_position, 0.1, None);
            card.status_pill(
                "TriggerStatusPill",
                "TriggerStatusLbl",
                None,
                trigger_status_text(zone.is_triggered),
                trigger_status_color(card.theme(), zone.is_triggered),
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_trigger_zone_render_tag() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::TriggerZone::default(),));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_trigger_zone_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("TriggerZone"))
        );
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(section_menu_tag("TriggerZone"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_trigger_zone_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("TriggerZone"))
            );
        }

        let has_status = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("TriggerStatusLbl"));
        assert!(has_status, "TriggerStatusLbl must be rendered in tree");
    }

    #[test]
    fn test_draw_trigger_zone_card_direct_structure() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_plugin_api::TriggerZone::default(),));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_trigger_zone_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.has_node_named("TriggerZoneCard"),
            "TriggerZoneCard container must be rendered"
        );
        assert!(
            tree.has_node_named("TriggerStatusPill"),
            "TriggerStatusPill container must be present"
        );
        assert!(
            tree.has_node_named("TriggerStatusLbl"),
            "TriggerStatusLbl label must be present"
        );
    }

    #[test]
    fn test_draw_trigger_zone_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node");
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_trigger_zone_card(&mut scope, &world, entity, &mut bus);

        assert_eq!(
            tree.len(),
            1,
            "TriggerZone card must safely do nothing when component missing"
        );
    }
}
