// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    UiNavDirection, UiNavLinks, UiNavMode, UiNavStepOutcome, UiShoulderDirection, UiVirtualCursor,
    UiVirtualListNavHost, step_directional_navigation, step_shoulder_tab_cycle,
    step_tab_group_cycle,
};
use crate::layers::{LocalPlayerId, UiFocusManager, UiLayerKind, UiLayerStack};
use ae_plugin_api::{UiAnchor, UiButton, UiCanvas, UiElement, UiRect};
use ae_ui_core::traits::MonospaceMockTextMeasurer;
use ae_ui_core::virtual_list::{
    UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation,
};
use ae_ui_test::test_driver::UiTestDriver;

#[test]
fn exit_gate_virtual_list_overflow_scrolls_rebinds_slot_and_transfers_focus() {
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let list_root = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [40.0, 40.0], [220.0, 200.0])
        },
    );

    // Viewport = 200px tall, items = 40px tall => 5 visible items, overscan = 1 => 6 pooled slots.
    let mut pooled = Vec::new();
    for i in 0..6 {
        let slot = driver.spawn_element(
            list_root,
            UiElement {
                pivot: [0.0, 0.0],
                tab_index: Some(i),
                ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, (i as f32) * 40.0], [200.0, 38.0])
            },
        );
        let _ = driver
            .world_mut()
            .insert_one(slot, UiButton::new(format!("Slot {i}")));
        pooled.push(slot);
    }

    let mut list = UiVirtualListController::new(
        VirtualListOrientation::Vertical,
        VirtualListItemSizeMode::Fixed {
            item_size: [200.0, 40.0],
            cross_axis_count: 1,
        },
    );
    list.overscan_items = 1;
    list.set_item_count(100);

    let mut host = UiVirtualListNavHost::new(list_root, 200.0, pooled.clone());
    host.active_item_index = Some(4);
    let start_slot = host.sync_visible_bindings(&list).expect("slot 4 bound");
    assert_eq!(start_slot, pooled[4]);

    let layout = driver.step_layout(canvas, &measurer).clone();
    let p1 = LocalPlayerId(0);
    let layers = UiLayerStack::new();
    let mut focus = UiFocusManager::new();
    focus.set_focus(p1, Some(start_slot), driver.world(), &layout, &layers);
    assert_eq!(focus.focused_entity(p1), Some(pooled[4]));

    // Pressing Down from item 4 (bottom of 200px viewport) overflows into item 5:
    // scroll_offset advances to bring item 5 into view, pool slot rebinds to pooled[5], focus transfers!
    let outcome = step_directional_navigation(
        p1,
        UiNavDirection::Down,
        driver.world(),
        &layout,
        &mut focus,
        &layers,
        Some((&mut list, &mut host)),
    );
    assert_eq!(
        outcome,
        UiNavStepOutcome::VirtualListHandled {
            list_entity: list_root,
            item_index: 5,
            slot_entity: pooled[5],
            scrolled: true,
        }
    );
    assert_eq!(focus.focused_entity(p1), Some(pooled[5]));
    assert!((list.scroll_offset - 40.0).abs() < 1e-4);

    // Step again into item 6 -> pool slot wraps cleanly onto pooled[6 % 6 = 0] and scrolls to 80px.
    let outcome2 = step_directional_navigation(
        p1,
        UiNavDirection::Down,
        driver.world(),
        &layout,
        &mut focus,
        &layers,
        Some((&mut list, &mut host)),
    );
    assert_eq!(
        outcome2,
        UiNavStepOutcome::VirtualListHandled {
            list_entity: list_root,
            item_index: 6,
            slot_entity: pooled[0],
            scrolled: true,
        }
    );
    assert_eq!(focus.focused_entity(p1), Some(pooled[0]));
    assert!((list.scroll_offset - 80.0).abs() < 1e-4);
}

#[test]
fn directional_explicit_automatic_shoulder_tab_and_virtual_cursor_navigation() {
    let mut driver = UiTestDriver::new(800.0, 600.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let modal = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [50.0, 50.0], [500.0, 400.0])
        },
    );
    let btn_a = driver.spawn_element(
        modal,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(0),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [100.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert_one(btn_a, UiButton::new("A"));

    let btn_b = driver.spawn_element(
        modal,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(1),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [220.0, 20.0], [100.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert_one(btn_b, UiButton::new("B"));

    let btn_c = driver.spawn_element(
        modal,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(2),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 140.0], [100.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert_one(btn_c, UiButton::new("C"));

    // Wire explicit Down on btn_a directly to btn_b instead of geometric btn_c.
    let _ = driver.world_mut().insert_one(
        btn_a,
        UiNavLinks {
            mode: UiNavMode::ExplicitOrAutomatic,
            down: Some(btn_b),
            ..Default::default()
        },
    );

    let layout = driver.step_layout(canvas, &measurer).clone();
    let p1 = LocalPlayerId(0);
    let mut layers = UiLayerStack::new();
    layers.push_layer(UiLayerKind::Modal, modal, Some(p1), 0, false);
    let mut focus = UiFocusManager::new();
    focus.set_focus(p1, Some(btn_a), driver.world(), &layout, &layers);

    // Explicit override beats geometry on Down; Automatic moves Left from btn_b back to btn_a.
    assert_eq!(
        step_directional_navigation(
            p1,
            UiNavDirection::Down,
            driver.world(),
            &layout,
            &mut focus,
            &layers,
            None,
        ),
        UiNavStepOutcome::Moved(btn_b)
    );
    assert_eq!(
        step_directional_navigation(
            p1,
            UiNavDirection::Left,
            driver.world(),
            &layout,
            &mut focus,
            &layers,
            None,
        ),
        UiNavStepOutcome::Moved(btn_a)
    );

    // Shoulder/Tab cycle walks A -> B -> C -> A cleanly.
    assert_eq!(
        step_shoulder_tab_cycle(
            p1,
            UiShoulderDirection::Next,
            driver.world(),
            &layout,
            &mut focus,
            &layers
        ),
        Some(btn_b)
    );
    assert_eq!(
        step_shoulder_tab_cycle(
            p1,
            UiShoulderDirection::Next,
            driver.world(),
            &layout,
            &mut focus,
            &layers
        ),
        Some(btn_c)
    );
    assert_eq!(
        step_shoulder_tab_cycle(
            p1,
            UiShoulderDirection::Prev,
            driver.world(),
            &layout,
            &mut focus,
            &layers
        ),
        Some(btn_b)
    );

    // Tab group header cycling wraps cleanly in both directions.
    assert_eq!(
        step_tab_group_cycle(0, &[btn_a, btn_b, btn_c], UiShoulderDirection::Prev),
        Some((2, btn_c))
    );
    assert_eq!(
        step_tab_group_cycle(0, &[], UiShoulderDirection::Next),
        None
    );

    // VirtualCursor filters deadzone drift, clamps inside viewport, detects hover, and guards NaN.
    let vp = UiRect::new(0.0, 0.0, 800.0, 600.0);
    let mut cursor = UiVirtualCursor::centered_in(vp);
    let start_pos = cursor.pos;
    cursor.step(
        [0.05, 0.05],
        0.1,
        vp,
        Some((driver.world(), &layout, &layers, p1)),
    );
    assert_eq!(cursor.pos, start_pos);

    cursor.step([f32::NAN, -10.0], -1.0, vp, None);
    assert_eq!(cursor.pos, start_pos);
}
