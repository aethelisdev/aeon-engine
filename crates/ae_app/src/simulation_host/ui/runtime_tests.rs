// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::runtime::UiRuntimeState;
use ae_ecs::World;
use ae_plugin_api::{UiAnchor, UiCanvas, UiElement, UiRect};
use ae_ui::core::text_edit::UiImeEvent;

#[test]
fn play_viewport_safe_area_dpi_and_ime_isolation_across_reset() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas {
        scale_mode: ae_plugin_api::UiCanvasScaleMode::ConstantPhysicalSize { fallback_dpi: 96.0 },
        ..UiCanvas::default()
    },));
    let _child = world.spawn((
        ae_plugin_api::Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 20.0], [100.0, 40.0]),
    ));

    let mut rt = UiRuntimeState::new();
    rt.sync_viewport_and_dpi(UiRect::new(100.0, 50.0, 900.0, 550.0), 1.5);
    rt.display.set_soft_keyboard(true, 180.0);
    rt.push_ime_event(UiImeEvent::Enabled);
    rt.push_ime_event(UiImeEvent::Commit("ok".to_string()));
    assert!(rt.ime_active);
    assert_eq!(rt.pending_ime_events.len(), 2);
    assert!((rt.display.effective_scale_factor() - 1.5).abs() < 1e-5);
    assert!((rt.display.effective_safe_area().bottom - 180.0).abs() < 1e-4);

    rt.solve_primary_canvas(&world);
    assert!((rt.layout.canvas_scale_factor - 1.5).abs() < 1e-5);
    assert!(!rt.layout_dirty);

    rt.sync_viewport_and_dpi(UiRect::new(10.0, 10.0, 10.0, 50.0), f32::NAN);
    assert_eq!(rt.default_viewport_rect.width(), 800.0);

    rt.reset();
    assert!(!rt.ime_active);
    assert!(rt.pending_ime_events.is_empty());
    assert!(!rt.display.soft_keyboard_open);
    assert_eq!(rt.display.soft_keyboard_height_px, 0.0);
    assert!(rt.layout_dirty);
}

#[test]
fn split_screen_two_player_focus_isolation_and_foldable_profile() {
    use crate::platform_display::{FoldableHingeRegion, PlatformUiProfile};
    use ae_ui::core::UiSplitScreenLayout;
    use ae_ui::flow::LocalPlayerId;

    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let p0_btn = world.spawn((
        ae_plugin_api::Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [20.0, 20.0], [100.0, 40.0]),
        ae_plugin_api::UiButton::default(),
    ));
    let p1_btn = world.spawn((
        ae_plugin_api::Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopRight, [-20.0, 20.0], [100.0, 40.0]),
        ae_plugin_api::UiButton::default(),
    ));

    let mut rt = UiRuntimeState::new();
    rt.set_split_layout(UiSplitScreenLayout::Horizontal2);
    rt.solve_primary_canvas(&world);
    rt.sync_focus_for_player(&mut world, LocalPlayerId(0), Some(p0_btn));
    rt.sync_focus_for_player(&mut world, LocalPlayerId(1), Some(p1_btn));
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(0)), Some(p0_btn));
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(1)), Some(p1_btn));

    rt.sync_focus_for_player(&mut world, LocalPlayerId(0), None);
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(0)), None);
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(1)), Some(p1_btn));
    rt.sync_focus_for_player(&mut world, LocalPlayerId(4), Some(p0_btn));
    assert_eq!(rt.focus.focused_entity(LocalPlayerId(4)), None);

    let mut display = crate::platform_display::PlatformDisplayState::new(
        PlatformUiProfile::Foldable,
        [1800, 1200],
        1.0,
    );
    display.foldable_hinge = Some(FoldableHingeRegion {
        rect: UiRect::new(880.0, 0.0, 920.0, 1200.0),
        vertical: true,
        occluding: true,
    });
    assert_eq!(
        display.recommended_foldable_split(),
        Some(UiSplitScreenLayout::Horizontal2)
    );
    display.foldable_hinge = Some(FoldableHingeRegion {
        rect: UiRect::new(0.0, 580.0, 1800.0, 620.0),
        vertical: false,
        occluding: true,
    });
    assert_eq!(
        display.recommended_foldable_split(),
        Some(UiSplitScreenLayout::Vertical2)
    );
    display.profile = PlatformUiProfile::Desktop;
    assert_eq!(display.recommended_foldable_split(), None);
}
