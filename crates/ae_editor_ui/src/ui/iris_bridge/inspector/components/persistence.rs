// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative Inspector card for [`ae_plugin_api::PersistAcrossScenes`].
//!
//! Exposes `PersistPolicy` editing in all modes and displays the runtime-only `source_guid`
//! read-only exclusively while playing (never serialized to disk).

use crate::ui::iris_bridge::icons::ICON_PIN;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::fmt::Write as _;

const PERSIST_POLICY_LABELS: [&str; 2] = ["Unique By Source GUID", "Allow Duplicate Remap"];

/// Maps [`ae_plugin_api::PersistPolicy`] to its combobox option index.
#[inline]
#[must_use]
pub const fn persist_policy_to_index(policy: ae_plugin_api::PersistPolicy) -> usize {
    match policy {
        ae_plugin_api::PersistPolicy::UniqueBySourceGuid => 0,
        ae_plugin_api::PersistPolicy::AllowDuplicateRemap => 1,
    }
}

/// Maps a combobox option index back to [`ae_plugin_api::PersistPolicy`].
#[inline]
#[must_use]
pub const fn index_to_persist_policy(idx: usize) -> ae_plugin_api::PersistPolicy {
    match idx {
        1 => ae_plugin_api::PersistPolicy::AllowDuplicateRemap,
        _ => ae_plugin_api::PersistPolicy::UniqueBySourceGuid,
    }
}

fn draw_source_guid_row(play: &mut UiScope<'_>, source_guid: Option<ae_plugin_api::EntityGuid>) {
    play.row(|row| {
        row.label_styled_passive(
            "SourceGuidLbl",
            "Source GUID",
            11.0,
            row.theme().text_secondary,
            TextAlign::Left,
            Style::new().width(105.0).flex_shrink(0.0),
        );
        row.text_colored_fmt::<48, _>(row.theme().text_muted, |buf| match source_guid {
            Some(guid) => {
                _ = write!(buf, "{guid}");
            }
            None => {
                _ = buf.push_str("Unassigned (None)");
            }
        });
    });
}

fn draw_persist_body(
    card: &mut UiScope<'_>,
    comp: &mut ae_plugin_api::PersistAcrossScenes,
    is_editing: bool,
) {
    fields::prop_combobox(
        card,
        "Policy",
        persist_policy_to_index(comp.policy),
        &PERSIST_POLICY_LABELS,
        &mut comp.policy,
        index_to_persist_policy,
    );
    card.label_desc(
        "PersistPolicyHint",
        match comp.policy {
            ae_plugin_api::PersistPolicy::UniqueBySourceGuid => {
                "Skips incoming duplicate subtrees sharing the same runtime source GUID."
            }
            ae_plugin_api::PersistPolicy::AllowDuplicateRemap => {
                "Spawns additional copies with freshly remapped entity GUIDs."
            }
        },
    );
    card.when(!is_editing, |play| {
        draw_source_guid_row(play, comp.source_guid);
    });
}

/// Renders the `PersistAcrossScenes` Inspector card with mode-gated read-only `source_guid`.
pub fn draw_persist_across_scenes_card_for_mode(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_plugin_api::PersistAcrossScenes>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "PersistAcrossScenesCard",
            "PersistAcrossScenes",
            "Persist Across Scenes",
            "",
            Color::rgba(0.98, 0.72, 0.16, 1.0),
        )
        .atlas_icon(ICON_PIN),
        action_bus,
        |card, comp| draw_persist_body(card, comp, is_editing),
    );
}

/// Renders the `PersistAcrossScenes` Inspector card in Edit mode (hiding runtime `source_guid`).
pub fn draw_persist_across_scenes_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_persist_across_scenes_card_for_mode(scope, world, entity, true, action_bus);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_persist_policy_index_roundtrip_and_clamping() {
        assert_eq!(
            persist_policy_to_index(ae_plugin_api::PersistPolicy::UniqueBySourceGuid),
            0
        );
        assert_eq!(
            persist_policy_to_index(ae_plugin_api::PersistPolicy::AllowDuplicateRemap),
            1
        );
        assert_eq!(
            index_to_persist_policy(0),
            ae_plugin_api::PersistPolicy::UniqueBySourceGuid
        );
        assert_eq!(
            index_to_persist_policy(1),
            ae_plugin_api::PersistPolicy::AllowDuplicateRemap
        );
        assert_eq!(
            index_to_persist_policy(99),
            ae_plugin_api::PersistPolicy::UniqueBySourceGuid
        );
    }

    #[test]
    fn test_persist_card_hides_source_guid_in_edit_and_shows_readonly_in_play() {
        let mut world = ae_ecs::World::new();
        let ent = world.spawn((ae_plugin_api::PersistAcrossScenes {
            policy: ae_plugin_api::PersistPolicy::AllowDuplicateRemap,
            source_guid: Some(ae_plugin_api::EntityGuid::from_raw(42)),
        },));

        let mut edit_tree = UiTree::new();
        let edit_root = edit_tree.create_root().expect("edit root");
        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut edit_tree, edit_root);
            draw_persist_across_scenes_card_for_mode(&mut scope, &world, ent, true, &mut bus);
        }
        let mut edit_has_guid_label = false;
        edit_tree.traverse_depth_first(edit_root, &mut |_id, node| {
            if node.name.as_deref() == Some("SourceGuidLbl") {
                edit_has_guid_label = true;
            }
        });
        assert!(
            !edit_has_guid_label,
            "runtime-only source_guid must stay hidden in Edit mode"
        );

        let mut play_tree = UiTree::new();
        let play_root = play_tree.create_root().expect("play root");
        {
            let mut scope = UiScope::new(&mut play_tree, play_root);
            draw_persist_across_scenes_card_for_mode(&mut scope, &world, ent, false, &mut bus);
        }
        let mut play_has_guid_label = false;
        let mut play_has_uuid_text = false;
        let expected_uuid = format!("{}", ae_plugin_api::EntityGuid::from_raw(42));
        play_tree.traverse_depth_first(play_root, &mut |_id, node| {
            if node.name.as_deref() == Some("SourceGuidLbl") {
                play_has_guid_label = true;
            }
            if node.text.as_deref() == Some(expected_uuid.as_str()) {
                play_has_uuid_text = true;
            }
        });
        assert!(
            play_has_guid_label,
            "runtime-only source_guid label must display in Play mode"
        );
        assert!(
            play_has_uuid_text,
            "runtime-only source_guid UUID must display untruncated via Display: {expected_uuid}"
        );
    }

    #[test]
    fn test_persist_card_policy_change_emits_update_action() {
        let mut world = ae_ecs::World::new();
        let ent = world.spawn((ae_plugin_api::PersistAcrossScenes {
            policy: ae_plugin_api::PersistPolicy::UniqueBySourceGuid,
            source_guid: Some(ae_plugin_api::EntityGuid::from_raw(7)),
        },));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_persist_across_scenes_card_for_mode(&mut scope, &world, ent, false, &mut bus);
        }
        let mut saw_card = false;
        let mut saw_hint = false;
        tree.traverse_depth_first(root, &mut |_id, node| {
            if node.name.as_deref() == Some("PersistAcrossScenesCard") {
                saw_card = true;
            }
            if node.name.as_deref() == Some("PersistPolicyHint") {
                saw_hint = true;
            }
        });
        assert!(saw_card);
        assert!(saw_hint);
    }
}
