// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exit-Gate verification for all `U3.3d` data & device composite widgets (`VirtualList`,
//! `TreeView`, `Table`, `VirtualJoystick`, `UiActionBar`, `UiKeybindWidget`): row slot recycling,
//! multi-column sorting, live rebinding synchronization with `UiInputGlyphSet`, CSS cascade, and
//! `semantics()` tree checks.

use crate::{
    KeybindCapture, UiSemanticRole, UiWidgetContext, begin_keybind_listen, commit_keybind_capture,
    register_atomic_widgets, sort_table_column, spawn_action_bar_subtree, spawn_joystick_subtree,
    spawn_keybind_subtree, spawn_table_subtree, spawn_treeview_subtree, spawn_virtual_list_subtree,
    sync_action_bar_with_glyphs, sync_joystick_subtree, sync_virtual_list_pool,
    toggle_treeview_node,
};
use ae_ecs::World;
use ae_plugin_api::{
    EntityGuid, UiActionBar, UiActionBarSlot, UiButton, UiElement, UiKeybindWidget,
    UiLayoutDirection, UiTable, UiTableColumn, UiTableRow, UiText, UiTreeNode, UiTreeView,
    UiVirtualJoystick, UiVirtualList,
};
use ae_ui_core::dirty::UiDirtyTracker;
use ae_ui_core::input_glyphs::{UiInputDeviceFamily, UiInputGlyphSet};
use ae_ui_core::reflection::{UiPropertyValue, UiWidgetRegistry};
use ae_ui_reactive::style::{
    UiStyleDeclValue, UiStyleEngine, UiStyleProperty, UiStyleRuleDecl, UiStyleSheetAsset,
    UiThemeAsset, UiThemeMode, UiTokenValue,
};

#[test]
fn exit_gate_virtual_list_slot_recycling_treeview_and_table_column_sorting() {
    let mut registry = UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let mut world = World::new();
    let mut dirty = UiDirtyTracker::default();
    let mut events = Vec::new();

    // 1. VirtualList row recycling across 1,000 items using only 12 pooled slot entities!
    let mut vl = UiVirtualList::new("Inventory", 1_000, 36.0);
    vl.item_spacing = 4.0; // 40px stride
    vl.viewport_extent = 200.0; // 5 visible + overscan
    let vl_ent = world.spawn((EntityGuid(2001), UiElement::default(), vl));
    let vl_sub = spawn_virtual_list_subtree(&mut world, vl_ent, 12).expect("vl sub");
    assert_eq!(vl_sub.row_slots.len(), 12);

    let initial_bound: Vec<usize> = vl_sub
        .bound_item_indices
        .iter()
        .flatten()
        .copied()
        .collect();
    assert!(initial_bound.contains(&0));
    assert!(initial_bound.len() <= 12);

    // Scroll deep into list (offset 2000px -> ~items 48..57); pool recycles same 12 ECS entities!
    if let Ok(list) = world.get_mut::<UiVirtualList>(vl_ent) {
        list.scroll_offset = 2_000.0;
    }
    let stats = sync_virtual_list_pool(
        &mut world,
        vl_ent,
        |idx| format!("Potion #{idx}"),
        Some(&mut dirty),
    );
    assert!(stats.assigned_count >= 5);
    assert!(stats.recycled_slots >= 5);

    let sub_after = world
        .get_cloned::<crate::UiVirtualListSubtree>(vl_ent)
        .expect("sub");
    assert_eq!(sub_after.row_slots, vl_sub.row_slots);
    let has_item_50 = sub_after.row_slots.iter().any(|&slot_ent| {
        world
            .inspect::<UiButton, _>(slot_ent, |b| b.text == "Potion #50")
            .unwrap_or(false)
    });
    assert!(has_item_50, "recycled slot must display item #50");

    assert_eq!(
        registry
            .semantics(
                &world,
                &UiWidgetContext::new(vl_ent, &world),
                "UiVirtualList"
            )
            .expect("vl sem")
            .role,
        UiSemanticRole::List
    );

    // 2. TreeView expand/collapse updates visible indented rows and semantics.
    let tv_ent = world.spawn((
        EntityGuid(2002),
        UiElement::default(),
        UiTreeView::new(
            "Scene Tree",
            vec![
                UiTreeNode::new(1, None, "Root"),
                UiTreeNode::new(2, Some(1), "Child A"),
                UiTreeNode::new(3, Some(2), "Grandchild"),
            ],
        ),
    ));
    let tv_sub = spawn_treeview_subtree(&mut world, tv_ent).expect("tv sub");
    assert_eq!(tv_sub.row_entities.len(), 1);
    assert!(toggle_treeview_node(
        &mut world,
        tv_ent,
        1,
        Some(&mut dirty),
        &mut events
    ));
    let tv_sub_exp = world
        .get_cloned::<crate::UiTreeViewSubtree>(tv_ent)
        .expect("sub");
    assert_eq!(tv_sub_exp.row_entities.len(), 2);
    assert_eq!(
        world
            .inspect::<UiElement, _>(tv_sub_exp.row_entities[1], |e| e.anchored_position[0])
            .expect("indent"),
        16.0
    );
    assert_eq!(
        registry
            .semantics(&world, &UiWidgetContext::new(tv_ent, &world), "UiTreeView")
            .expect("tv sem")
            .role,
        UiSemanticRole::Tree
    );

    // 3. Multi-column Table column sorting + CSS cascade onto `.table-header` & `.table-cell`.
    let table_ent = world.spawn((
        EntityGuid(2003),
        UiElement::default(),
        UiTable::new(
            "Leaderboard",
            vec![
                UiTableColumn::new("name", "Player", 140.0),
                UiTableColumn::new("score", "Points", 90.0),
            ],
            vec![
                UiTableRow {
                    row_id: 10,
                    cells: vec!["Zed".to_string(), "42".to_string()],
                },
                UiTableRow {
                    row_id: 11,
                    cells: vec!["Ada".to_string(), "250".to_string()],
                },
                UiTableRow {
                    row_id: 12,
                    cells: vec!["Kira".to_string(), "7".to_string()],
                },
            ],
        ),
    ));
    let table_sub = spawn_table_subtree(&mut world, table_ent).expect("table sub");
    assert!(sort_table_column(
        &mut world,
        table_ent,
        1,
        Some(&mut dirty),
        &mut events
    ));
    // Ascending numeric sort puts 7 ("Kira") in row 0, cell 0.
    assert_eq!(
        world
            .inspect::<UiText, _>(table_sub.cell_labels[0], |t| t.text.clone())
            .expect("row0 cell0"),
        "Kira"
    );
    // Clicking column 1 again reverses to Descending: 250 ("Ada") in row 0!
    assert!(sort_table_column(
        &mut world,
        table_ent,
        1,
        Some(&mut dirty),
        &mut events
    ));
    assert_eq!(
        world
            .inspect::<UiText, _>(table_sub.cell_labels[0], |t| t.text.clone())
            .expect("row0 cell0 desc"),
        "Ada"
    );
    assert_eq!(
        registry
            .semantics(&world, &UiWidgetContext::new(table_ent, &world), "UiTable")
            .expect("table sem")
            .role,
        UiSemanticRole::Table
    );

    // CSS cascade styles inner `.table-header` & `.table-cell`.
    let mut theme = UiThemeAsset::new("data_theme", UiThemeMode::Dark);
    theme.insert_token("tbl.accent", UiTokenValue::Color([0.8, 0.3, 0.2, 1.0]));
    let mut sheet = UiStyleSheetAsset::new("data_sheet");
    sheet.add_rule(
        ".table-root .table-header",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::TokenRef("$tbl.accent".to_string()),
        }],
    );
    sheet.add_rule(
        ".table-root .table-cell",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::ForegroundColor,
            value: UiStyleDeclValue::TokenRef("$tbl.accent".to_string()),
        }],
    );
    let mut styles = UiStyleEngine::new();
    styles.set_theme(theme).expect("theme");
    styles.upsert_stylesheet(sheet).expect("sheet");
    let _ = styles.apply_cascade_to_world(
        &mut world,
        &registry,
        Some(&mut dirty),
        UiLayoutDirection::Ltr,
    );
    assert_eq!(
        world
            .inspect::<UiButton, _>(table_sub.header_buttons[0], |b| b.normal_color)
            .expect("header color"),
        [0.8, 0.3, 0.2, 1.0]
    );
    assert_eq!(
        world
            .inspect::<UiText, _>(table_sub.cell_labels[0], |t| t.color)
            .expect("cell color"),
        [0.8, 0.3, 0.2, 1.0]
    );
}

#[test]
fn exit_gate_action_bar_keybind_rebinding_flow_and_virtual_joystick() {
    let mut registry = UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let mut world = World::new();
    let mut dirty = UiDirtyTracker::default();
    let mut events = Vec::new();
    let mut glyph_set = UiInputGlyphSet::with_standard_ui_defaults();

    // 1. VirtualJoystick updates thumb knob position cleanly from analog delta.
    let stick_ent = world.spawn((
        EntityGuid(2010),
        UiElement::default(),
        UiVirtualJoystick::new("Movement", 80.0),
    ));
    let stick_sub = spawn_joystick_subtree(&mut world, stick_ent).expect("stick sub");
    if let Ok(stick) = world.get_mut::<UiVirtualJoystick>(stick_ent) {
        assert!(stick.update_from_delta([80.0, 0.0]));
    }
    assert!(sync_joystick_subtree(
        &mut world,
        stick_ent,
        Some(&mut dirty)
    ));
    let knob_x = world
        .inspect::<UiElement, _>(stick_sub.knob_panel, |e| e.anchored_position[0])
        .expect("knob x");
    assert!((knob_x - 80.0).abs() < 1e-3);
    assert_eq!(
        registry
            .semantics(
                &world,
                &UiWidgetContext::new(stick_ent, &world),
                "UiVirtualJoystick"
            )
            .expect("stick sem")
            .role,
        UiSemanticRole::Slider
    );

    // 2. ActionBar renders device-specific `[action:...]` prompts dynamically.
    let bar_ent = world.spawn((
        EntityGuid(2011),
        UiElement::default(),
        UiActionBar::new(
            "HUD Prompts",
            vec![
                UiActionBarSlot::new("interact", "Open"),
                UiActionBarSlot::new("cancel", "Close"),
            ],
        ),
    ));
    let bar_sub =
        spawn_action_bar_subtree(&mut world, bar_ent, UiInputDeviceFamily::Xbox, &glyph_set)
            .expect("bar sub");
    assert_eq!(
        world
            .inspect::<UiButton, _>(bar_sub.slot_buttons[0], |b| b.text.clone())
            .expect("xbox prompt"),
        "[X] Open"
    );

    // Switch ActionBar to KeyboardMouse -> `[E] Open`.
    assert!(sync_action_bar_with_glyphs(
        &mut world,
        bar_ent,
        UiInputDeviceFamily::KeyboardMouse,
        &glyph_set,
        Some(&mut dirty),
    ));
    assert_eq!(
        world
            .inspect::<UiButton, _>(bar_sub.slot_buttons[0], |b| b.text.clone())
            .expect("kbm prompt"),
        "[E] Open"
    );

    // 3. KeybindWidget rebind flow updates UiKeybindWidget -> UiInputGlyphSet -> live UiActionBar!
    let kb_ent = world.spawn((
        EntityGuid(2012),
        UiElement::default(),
        UiKeybindWidget::new("interact", "Interact", "E", "X"),
    ));
    let kb_sub = spawn_keybind_subtree(&mut world, kb_ent, UiInputDeviceFamily::KeyboardMouse)
        .expect("kb sub");
    assert!(begin_keybind_listen(&mut world, kb_ent, Some(&mut dirty)));
    assert_eq!(
        world
            .inspect::<UiButton, _>(kb_sub.rebind_button, |b| b.text.clone())
            .expect("listening btn"),
        "Press key..."
    );
    assert!(commit_keybind_capture(
        &mut world,
        kb_ent,
        KeybindCapture {
            device: UiInputDeviceFamily::KeyboardMouse,
            asset_key: "glyphs/kbm/key_f.png",
            captured_label: "F",
        },
        &mut glyph_set,
        Some(&mut dirty),
        &mut events,
    ));
    assert_eq!(
        world
            .inspect::<UiButton, _>(kb_sub.rebind_button, |b| b.text.clone())
            .expect("rebound btn"),
        "F"
    );
    assert!(sync_action_bar_with_glyphs(
        &mut world,
        bar_ent,
        UiInputDeviceFamily::KeyboardMouse,
        &glyph_set,
        Some(&mut dirty),
    ));
    assert_eq!(
        world
            .inspect::<UiButton, _>(bar_sub.slot_buttons[0], |b| b.text.clone())
            .expect("rebound bar prompt"),
        "[F] Open"
    );

    let kb_sem = registry
        .semantics(
            &world,
            &UiWidgetContext::new(kb_ent, &world),
            "UiKeybindWidget",
        )
        .expect("kb sem");
    assert_eq!(kb_sem.role, UiSemanticRole::Keybind);
    assert_eq!(kb_sem.value.as_deref(), Some("F / X"));

    // Negative reflection check on out-of-range joystick deadzone.
    assert!(
        registry
            .set_prop(
                &mut world,
                stick_ent,
                "UiVirtualJoystick",
                "deadzone_ratio",
                UiPropertyValue::Float(1.5),
            )
            .is_err()
    );
}
