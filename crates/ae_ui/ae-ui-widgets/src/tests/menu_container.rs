// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exit-Gate verification for all 9 `U3.3c` composite widgets (`Dropdown`, `Tabs`, `Tooltip`,
//! `ContextMenu`, `ScrollBar`, `ScrollView`, `Splitter`, `Toast`, `RadialMenu`): inner template CSS
//! selector cascades, `dismiss_on_outside_click`, and `semantics()` hierarchy projections.

use crate::{
    UiSemanticChecked, UiSemanticRole, UiWidgetContext, dismiss_popups_on_outside_click,
    open_context_menu, open_radial_menu, register_atomic_widgets, select_dropdown_option,
    select_tab_index, set_dropdown_open, spawn_context_menu_subtree, spawn_dropdown_subtree,
    spawn_radial_menu_subtree, spawn_scrollbar_subtree, spawn_scrollview_subtree,
    spawn_splitter_subtree, spawn_tabs_subtree, spawn_toast_subtree, spawn_tooltip_subtree,
    step_toast_lifetime, step_tooltip_hover, sync_scrollview_subtree, sync_splitter_subtree,
};
use ae_ecs::World;
use ae_plugin_api::{
    EntityGuid, UiButton, UiContextMenu, UiDropdown, UiElement, UiLayoutDirection, UiPanel,
    UiRadialMenu, UiRadioOption, UiScrollBar, UiScrollView, UiSplitter, UiSplitterOrientation,
    UiTabs, UiToast, UiToastSeverity, UiTooltip,
};
use ae_ui_core::dirty::UiDirtyTracker;
use ae_ui_core::reflection::{UiPropertyValue, UiWidgetRegistry};
use ae_ui_flow::layers::{LocalPlayerId, UiLayerKind, UiLayerStack};
use ae_ui_reactive::style::{
    UiStyleDeclValue, UiStyleEngine, UiStyleProperty, UiStyleRuleDecl, UiStyleSheetAsset,
    UiThemeAsset, UiThemeMode, UiTokenValue,
};

#[test]
fn exit_gate_menu_overlays_project_semantics_and_dismiss_on_outside_click() {
    let mut registry = UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let mut world = World::new();
    let mut layers = UiLayerStack::new();
    let mut dirty = UiDirtyTracker::default();
    let mut events = Vec::new();
    let p1 = LocalPlayerId(0);

    let outside_backdrop = world.spawn((UiElement::default(), UiPanel::default()));

    // 1. Dropdown
    let dd_ent = world.spawn((
        EntityGuid(1001),
        UiElement::default(),
        UiDropdown::new("Quality", vec!["Low".to_string(), "Ultra".to_string()]),
    ));
    let dd_sub = spawn_dropdown_subtree(&mut world, dd_ent).expect("dd subtree");
    assert!(set_dropdown_open(
        &mut world,
        dd_ent,
        true,
        &mut layers,
        p1,
        Some(&mut dirty)
    ));
    assert!(
        world
            .inspect::<UiElement, _>(dd_sub.popup_panel, |e| e.visible)
            .expect("popup")
    );
    let dd_sem = registry
        .semantics(&world, &UiWidgetContext::new(dd_ent, &world), "UiDropdown")
        .expect("dd sem");
    assert_eq!(dd_sem.role, UiSemanticRole::ComboBox);
    assert_eq!(dd_sem.expanded, Some(true));
    assert_eq!(dd_sem.value.as_deref(), Some("Low"));

    // Select option -> closes popup cleanly & emits event.
    assert!(select_dropdown_option(
        &mut world,
        dd_ent,
        1,
        &mut layers,
        p1,
        Some(&mut dirty),
        &mut events
    ));
    assert_eq!(events.len(), 1);

    // Re-open dropdown, open context menu & radial menu, then click outside -> all dismiss!
    assert!(set_dropdown_open(
        &mut world,
        dd_ent,
        true,
        &mut layers,
        p1,
        Some(&mut dirty)
    ));

    let cm_ent = world.spawn((
        EntityGuid(1002),
        UiElement::default(),
        UiContextMenu::default(),
    ));
    let cm_sub = spawn_context_menu_subtree(&mut world, cm_ent).expect("cm subtree");
    assert!(open_context_menu(
        &mut world,
        cm_ent,
        [240.0, 180.0],
        &mut layers,
        p1,
        Some(&mut dirty)
    ));
    let cm_sem = registry
        .semantics(
            &world,
            &UiWidgetContext::new(cm_ent, &world),
            "UiContextMenu",
        )
        .expect("cm sem");
    assert_eq!(cm_sem.role, UiSemanticRole::Menu);
    assert_eq!(cm_sem.expanded, Some(true));

    let rm_ent = world.spawn((
        EntityGuid(1003),
        UiElement::default(),
        UiRadialMenu::default(),
    ));
    let rm_sub = spawn_radial_menu_subtree(&mut world, rm_ent).expect("rm subtree");
    assert!(open_radial_menu(
        &mut world,
        rm_ent,
        &mut layers,
        p1,
        Some(&mut dirty)
    ));

    // Clicking inside radial menu ring dismisses nothing above radial, wait - clicking outside all
    // non-blocking Popups dismisses every open dismissible popup layer cleanly!
    let dismissed_count = dismiss_popups_on_outside_click(
        &mut world,
        &mut layers,
        p1,
        Some(outside_backdrop),
        Some(&mut dirty),
    );
    assert_eq!(dismissed_count, 3);
    assert!(
        !world
            .inspect::<UiDropdown, _>(dd_ent, |d| d.is_open)
            .expect("dd")
    );
    assert!(
        !world
            .inspect::<UiContextMenu, _>(cm_ent, |m| m.is_open)
            .expect("cm")
    );
    assert!(
        !world
            .inspect::<UiRadialMenu, _>(rm_ent, |r| r.is_open)
            .expect("rm")
    );
    assert!(
        !world
            .inspect::<UiElement, _>(cm_sub.popup_panel, |e| e.visible)
            .expect("cm hidden")
    );
    assert!(
        !world
            .inspect::<UiElement, _>(rm_sub.ring_panel, |e| e.visible)
            .expect("rm hidden")
    );

    // 2. Tabs + Tooltip + Radial sector semantics & CSS cascade across inner template children.
    let tabs_ent = world.spawn((
        EntityGuid(1004),
        UiElement::default(),
        UiTabs::new("Prefs", vec!["Audio".to_string(), "Video".to_string()]),
    ));
    let tabs_sub = spawn_tabs_subtree(&mut world, tabs_ent).expect("tabs subtree");
    assert!(select_tab_index(
        &mut world,
        tabs_ent,
        1,
        Some(&mut dirty),
        &mut events
    ));
    let tabs_sem = registry
        .semantics(&world, &UiWidgetContext::new(tabs_ent, &world), "UiTabs")
        .expect("tabs sem");
    assert_eq!(tabs_sem.role, UiSemanticRole::TabList);
    assert_eq!(tabs_sem.value.as_deref(), Some("Video"));
    let tab1_sem = registry
        .semantics(
            &world,
            &UiWidgetContext::new(tabs_sub.tab_buttons[1], &world),
            "UiRadioOption",
        )
        .expect("tab1 sem");
    assert_eq!(tab1_sem.checked, Some(UiSemanticChecked::True));
    assert!(
        world
            .inspect::<UiElement, _>(tabs_sub.content_panels[1], |e| e.visible)
            .expect("page 1 visible")
    );
    assert!(
        !world
            .inspect::<UiElement, _>(tabs_sub.content_panels[0], |e| e.visible)
            .expect("page 0 hidden")
    );

    let tip_ent = world.spawn((
        EntityGuid(1005),
        UiElement::default(),
        UiTooltip::new("Tip!"),
    ));
    let tip_sub = spawn_tooltip_subtree(&mut world, tip_ent).expect("tip subtree");
    assert!(step_tooltip_hover(
        &mut world,
        tip_ent,
        true,
        0.5,
        &mut layers,
        p1,
        Some(&mut dirty)
    ));
    let tip_sem = registry
        .semantics(&world, &UiWidgetContext::new(tip_ent, &world), "UiTooltip")
        .expect("tip sem");
    assert_eq!(tip_sem.role, UiSemanticRole::Tooltip);
    assert_eq!(tip_sem.expanded, Some(true));
    assert!(
        world
            .inspect::<UiElement, _>(tip_sub.bubble_panel, |e| e.visible)
            .expect("tip visible")
    );

    // Inner template CSS cascade selectors reach `.dropdown-trigger`, `.tab-item`, `.radial-sector`.
    let mut theme = UiThemeAsset::new("overlay_theme", UiThemeMode::Dark);
    theme.insert_token("menu.bg", UiTokenValue::Color([0.11, 0.22, 0.33, 1.0]));
    let mut sheet = UiStyleSheetAsset::new("overlay_sheet");
    sheet.add_rule(
        ".dropdown-root > .dropdown-trigger",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::TokenRef("$menu.bg".to_string()),
        }],
    );
    sheet.add_rule(
        ".tabs-root .tab-item",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::TokenRef("$menu.bg".to_string()),
        }],
    );
    sheet.add_rule(
        ".radial-menu > .radial-sector",
        vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::TokenRef("$menu.bg".to_string()),
        }],
    );

    let mut styles = UiStyleEngine::new();
    styles.set_theme(theme).expect("theme");
    styles.upsert_stylesheet(sheet).expect("sheet");
    let report = styles.apply_cascade_to_world(
        &mut world,
        &registry,
        Some(&mut dirty),
        UiLayoutDirection::Ltr,
    );
    assert!(report.entities_updated >= 5);
    assert_eq!(
        world
            .inspect::<UiButton, _>(dd_sub.trigger_button, |b| b.normal_color)
            .expect("dd btn"),
        [0.11, 0.22, 0.33, 1.0]
    );
    assert_eq!(
        world
            .inspect::<UiRadioOption, _>(tabs_sub.tab_buttons[0], |o| o.normal_color)
            .expect("tab btn"),
        [0.11, 0.22, 0.33, 1.0]
    );
    assert_eq!(
        world
            .inspect::<UiButton, _>(rm_sub.sector_buttons[0], |b| b.normal_color)
            .expect("radial btn"),
        [0.11, 0.22, 0.33, 1.0]
    );
}

#[test]
fn exit_gate_containers_sync_subtrees_project_semantics_and_apply_cascade() {
    let mut registry = UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let mut world = World::new();
    let mut layers = UiLayerStack::new();
    let mut dirty = UiDirtyTracker::default();
    let p1 = LocalPlayerId(0);

    let sb_ent = world.spawn((UiElement::default(), UiScrollBar::default()));
    let sb_sub = spawn_scrollbar_subtree(&mut world, sb_ent).expect("sb subtree");
    assert_eq!(
        registry
            .semantics(&world, &UiWidgetContext::new(sb_ent, &world), "UiScrollBar")
            .expect("sb sem")
            .role,
        UiSemanticRole::Slider
    );
    let _ = sb_sub;

    let sv_ent = world.spawn((
        UiElement::default(),
        UiScrollView::new([300.0, 200.0], [300.0, 800.0]),
    ));
    let sv_sub = spawn_scrollview_subtree(&mut world, sv_ent).expect("sv subtree");
    if let Ok(sv) = world.get_mut::<UiScrollView>(sv_ent) {
        assert!(sv.scroll_by([0.0, 150.0]));
    }
    assert!(sync_scrollview_subtree(
        &mut world,
        sv_ent,
        Some(&mut dirty)
    ));
    assert_eq!(
        world
            .inspect::<UiElement, _>(sv_sub.content_root, |e| e.anchored_position)
            .expect("content offset"),
        [0.0, -150.0]
    );
    assert!(
        world
            .inspect::<UiElement, _>(sv_sub.vertical_bar, |e| e.visible)
            .expect("vbar visible")
    );
    assert!(
        !world
            .inspect::<UiElement, _>(sv_sub.horizontal_bar, |e| e.visible)
            .expect("hbar hidden when no overflow")
    );
    assert_eq!(
        registry
            .semantics(
                &world,
                &UiWidgetContext::new(sv_ent, &world),
                "UiScrollView"
            )
            .expect("sv sem")
            .role,
        UiSemanticRole::ScrollView
    );

    let sp_ent = world.spawn((
        UiElement::default(),
        UiSplitter::new(UiSplitterOrientation::Horizontal, 0.25),
    ));
    let sp_sub = spawn_splitter_subtree(&mut world, sp_ent, [406.0, 300.0]).expect("sp subtree");
    assert!(sync_splitter_subtree(
        &mut world,
        sp_ent,
        [406.0, 300.0],
        Some(&mut dirty)
    ));
    assert_eq!(
        world
            .inspect::<UiElement, _>(sp_sub.first_pane, |e| e.size_delta[0])
            .expect("first pane width"),
        100.0
    );
    assert_eq!(
        registry
            .semantics(&world, &UiWidgetContext::new(sp_ent, &world), "UiSplitter")
            .expect("sp sem")
            .role,
        UiSemanticRole::Group
    );

    let toast_ent = world.spawn((
        UiElement::default(),
        UiToast::new("Upload", "Bundle built.", UiToastSeverity::Info),
    ));
    let toast_sub =
        spawn_toast_subtree(&mut world, toast_ent, Some(&mut layers), p1).expect("toast");
    assert_eq!(
        layers.top_layer_for_player(p1).map(|l| l.kind),
        Some(UiLayerKind::Toast)
    );
    assert_eq!(
        registry
            .semantics(&world, &UiWidgetContext::new(toast_ent, &world), "UiToast")
            .expect("toast sem")
            .role,
        UiSemanticRole::Region
    );
    assert!(step_toast_lifetime(
        &mut world,
        toast_ent,
        5.0,
        &mut layers,
        Some(&mut dirty)
    ));
    assert!(
        !world
            .inspect::<UiElement, _>(toast_sub.banner_panel, |e| e.visible)
            .expect("toast hidden after expiration")
    );
    assert!(layers.is_empty());

    // Negative reflection check on out-of-range splitter ratio.
    assert!(
        registry
            .set_prop(
                &mut world,
                sp_ent,
                "UiSplitter",
                "split_ratio",
                UiPropertyValue::Float(2.5),
            )
            .is_err()
    );
}
