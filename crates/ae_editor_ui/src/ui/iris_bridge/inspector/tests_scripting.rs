// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Unit Tests for Inspector `ScriptStack`, `ScriptTag`, Paused Snapshots & `.aedata` Editor

use super::components::{ScriptStackUiContext, draw_script_stack_card, draw_script_tag_card};
use super::script_data_editor::render_script_data_inspector;
use super::state::InspectorPanelState;
use crate::ui::scripting_types::{ScriptDataInspectorEntry, ScriptInspectorAction};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{
    EntityGuid, Name, ScriptAttachment, ScriptDataAsset, ScriptDataValue, ScriptLanguageKind,
    ScriptPropertyValue, ScriptStack, ScriptTag,
};
use ae_scripting::{
    EntityScriptAttachmentSnapshot, ScriptPropertyDescriptor, ScriptPropertyKind,
    ScriptRuntimeStatus,
};
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::path::{Path, PathBuf};

#[test]
fn test_script_stack_card_renders_groups_schema_fault_reset_and_paused_snapshots() {
    let mut world = ae_ecs::World::new();
    let target_guid = EntityGuid::from_raw(0xABCD_1234);
    let _target_ent = world.spawn((Name("DoorTarget".to_owned()), target_guid));

    let mut stack = ScriptStack::new();
    let mut att = ScriptAttachment::new(42, "Scripts/hero.rhai", ScriptLanguageKind::Rhai);
    att.execution_order = 5;
    att.parallel = false;
    stack.push(att);
    let hero = world.spawn((Name("Hero".to_owned()), stack, ScriptTag::new("player")));

    let snapshots = vec![EntityScriptAttachmentSnapshot {
        attachment_id: 42,
        status: ScriptRuntimeStatus::Faulted {
            message: "Division by zero".to_owned(),
            file: Some("Scripts/hero.rhai".to_owned()),
            line: Some(19),
        },
        reload_count: 1,
        properties: vec![
            ScriptPropertyDescriptor {
                name: "max_hp".to_owned(),
                group: Some("Combat".to_owned()),
                kind: ScriptPropertyKind::Int,
                default_value: ScriptPropertyValue::Int(100),
                range: Some([1.0, 999.0]),
                step: None,
                tooltip: None,
            },
            ScriptPropertyDescriptor {
                name: "faction".to_owned(),
                group: Some("Combat".to_owned()),
                kind: ScriptPropertyKind::Enum {
                    variants: vec!["Hero".to_owned(), "Enemy".to_owned()],
                },
                default_value: ScriptPropertyValue::Enum { selected: 0 },
                range: None,
                step: None,
                tooltip: None,
            },
            ScriptPropertyDescriptor {
                name: "tint".to_owned(),
                group: None,
                kind: ScriptPropertyKind::ColorRgba,
                default_value: ScriptPropertyValue::ColorRgba([1.0, 0.5, 0.25, 1.0]),
                range: None,
                step: None,
                tooltip: None,
            },
            ScriptPropertyDescriptor {
                name: "door".to_owned(),
                group: None,
                kind: ScriptPropertyKind::EntityGuid,
                default_value: ScriptPropertyValue::EntityGuid(target_guid),
                range: None,
                step: None,
                tooltip: None,
            },
            ScriptPropertyDescriptor {
                name: "loot_table".to_owned(),
                group: None,
                kind: ScriptPropertyKind::AssetPath,
                default_value: ScriptPropertyValue::AssetPath("Assets/loot.aedata".to_owned()),
                range: None,
                step: None,
                tooltip: None,
            },
        ],
        paused_fields: vec![("current_hp".to_owned(), ScriptPropertyValue::Int(80))],
    }];

    // First pass renders cards, grouped properties, fault banner, and ScriptTag.
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let mut bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_script_tag_card(&mut scope, &world, hero, &mut bus);
        draw_script_stack_card(
            &mut scope,
            &mut ScriptStackUiContext {
                world: &world,
                entity: hero,
                is_editing: false,
                is_play_paused: true,
                snapshots: &snapshots,
                action_bus: Some(&mut bus),
            },
        );
    }

    assert!(tree.find_node_by_name("ScriptTagCard").is_some());
    assert!(tree.find_node_by_name("ScriptStackCard").is_some());
    assert!(tree.find_node_by_name("ScriptFaultBanner").is_some());
    assert!(
        tree.iter()
            .any(|(_, n)| n.text.as_deref() == Some("Live Snapshot (Paused)"))
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.text.as_deref() == Some("Combat"))
    );

    // Clicking "↻ Reset Fault" emits ResetFault(hero, 42).
    let reset_tag = tree
        .iter()
        .find(|(_, n)| n.text.as_deref() == Some("↻ Reset Fault"))
        .map(|(_, n)| n.tag)
        .expect("Reset Fault button must be present");
    let click_reset = [(
        reset_tag,
        InteractionEvent::Click {
            button: MouseButton::Left,
        },
    )];
    let mut reset_bus = ActionBus::new();
    {
        let mut scope = UiScope::with_tagged_interactions(&mut tree, root, &click_reset, None);
        draw_script_stack_card(
            &mut scope,
            &mut ScriptStackUiContext {
                world: &world,
                entity: hero,
                is_editing: true,
                is_play_paused: false,
                snapshots: &snapshots,
                action_bus: Some(&mut reset_bus),
            },
        );
    }
    let actions: Vec<_> = reset_bus.drain().collect();
    assert!(actions.iter().any(|a| matches!(
        a,
        EngineUiAction::ScriptInspector(ScriptInspectorAction::ResetFault {
            entity,
            attachment_id: 42
        }) if *entity == hero
    )));

    // Paused snapshot numeric drag emits UpdatePausedField with updated Int value.
    let hp_tag = tree
        .iter()
        .find(|(_, n)| n.role == WidgetRole::NumericInput && n.text.as_deref() == Some("80.0"))
        .map(|(_, n)| n.tag)
        .expect("paused numeric input must be tagged");
    let mut paused_tree = UiTree::new();
    let paused_root = paused_tree.create_root().expect("paused_root");
    paused_tree
        .tag_rects
        .insert(hp_tag, Rect::new(0.0, 0.0, 90.0, 22.0));
    let drag_paused = [(
        hp_tag,
        InteractionEvent::Drag {
            delta: Point::new(50.0, 0.0),
        },
    )];
    let mut paused_bus = ActionBus::new();
    {
        let mut scope =
            UiScope::with_tagged_interactions(&mut paused_tree, paused_root, &drag_paused, None);
        draw_script_stack_card(
            &mut scope,
            &mut ScriptStackUiContext {
                world: &world,
                entity: hero,
                is_editing: false,
                is_play_paused: true,
                snapshots: &snapshots,
                action_bus: Some(&mut paused_bus),
            },
        );
    }
    assert!(paused_bus.drain().any(|a| matches!(
        a,
        EngineUiAction::ScriptInspector(ScriptInspectorAction::UpdatePausedField {
            entity,
            attachment_id: 42,
            ..
        }) if entity == hero
    )));
}

#[test]
fn test_script_data_inspector_renders_edits_validates_and_emits_save() {
    let world = ae_ecs::World::new();
    let mut asset = ScriptDataAsset::new("weapon_stats");
    asset
        .fields
        .insert("damage".to_owned(), ScriptDataValue::Int(25));
    asset
        .fields
        .insert("crit_chance".to_owned(), ScriptDataValue::Float(0.15));

    let entry = ScriptDataInspectorEntry {
        path: PathBuf::from("Assets/Data/weapon_stats.aedata"),
        asset: Ok(asset),
    };

    let mut state = InspectorPanelState::default();
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let mut bus = ActionBus::new();

    {
        let mut scope = UiScope::new(&mut tree, root);
        render_script_data_inspector(&mut scope, &mut state, &entry, &world, true, &mut bus);
    }

    assert!(tree.find_node_by_name("ScriptDataValidPill").is_some());
    assert!(
        tree.iter()
            .any(|(_, n)| n.texture_uv == Some(crate::ui::iris_bridge::icons::ICON_CHECK)),
        "Valid schema pill must render ICON_CHECK"
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.texture_uv == Some(crate::ui::iris_bridge::icons::ICON_LAYERS)),
        "Fields card header must render ICON_LAYERS"
    );
    let save_tag = tree
        .iter()
        .find(|(_, n)| n.text.as_deref() == Some("Save .aedata"))
        .and_then(|(id, _)| tree.get(id).and_then(|n| n.parent))
        .and_then(|pid| tree.get(pid))
        .map(|n| n.tag)
        .expect("Save button must appear when schema is valid");

    // Click save emits SaveScriptDataAsset.
    let click_save = [(
        save_tag,
        InteractionEvent::Click {
            button: MouseButton::Left,
        },
    )];
    let mut save_bus = ActionBus::new();
    {
        let mut scope = UiScope::with_tagged_interactions(&mut tree, root, &click_save, None);
        render_script_data_inspector(&mut scope, &mut state, &entry, &world, true, &mut save_bus);
    }
    assert!(save_bus.drain().any(|a| matches!(
        a,
        EngineUiAction::ScriptInspector(ScriptInspectorAction::SaveScriptDataAsset { path, .. })
            if path == Path::new("Assets/Data/weapon_stats.aedata")
    )));

    // Negative case: invalid NaN float suppresses Save button and shows ScriptDataInvalidPill.
    let mut invalid_tree = UiTree::new();
    let invalid_root = invalid_tree.create_root().expect("root");
    if let Some((_, ref mut draft)) = state.aedata_draft {
        draft
            .fields
            .insert("bad_float".to_owned(), ScriptDataValue::Float(f32::NAN));
    }
    let mut invalid_bus = ActionBus::new();
    {
        let mut scope = UiScope::new(&mut invalid_tree, invalid_root);
        render_script_data_inspector(
            &mut scope,
            &mut state,
            &entry,
            &world,
            false,
            &mut invalid_bus,
        );
    }
    assert!(
        invalid_tree
            .find_node_by_name("ScriptDataInvalidPill")
            .is_some()
    );
    assert!(
        !invalid_tree
            .iter()
            .any(|(_, n)| n.text.as_deref() == Some("Save .aedata")),
        "Save button must be hidden while .aedata schema is invalid"
    );
}
