// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Verification tests for inertial/rubber-band/snap/pull-to-refresh scrolling, stylus pressure
//! telemetry, custom cursor descriptors, and conflict-checked keyboard shortcuts.

use ae_ui_core::{
    ScrollAxisState, ScrollFeelConfig, ScrollRefreshState, StylusInputState, StylusPointerKind,
    UiCursorShape, UiCustomCursorSpec, UiShortcutChord, UiShortcutManager, UiShortcutModifiers,
};

#[test]
fn scroll_inertia_rubber_band_snap_and_pull_to_refresh_lifecycle() {
    let cfg = ScrollFeelConfig {
        refresh_threshold: 40.0,
        max_overscroll: 80.0,
        rubber_band_factor: 0.8,
        snap_interval: Some(100.0),
        ..ScrollFeelConfig::default()
    };
    let mut axis = ScrollAxisState::new(300.0);

    // Pull past top edge until refresh arms.
    axis.drag_by(30.0, &cfg);
    assert_eq!(axis.refresh, ScrollRefreshState::Pulling);
    assert!(axis.overscroll() < 0.0 && axis.overscroll() > -cfg.max_overscroll);

    axis.drag_by(120.0, &cfg);
    assert_eq!(axis.refresh, ScrollRefreshState::ReadyToRefresh);
    assert!(axis.overscroll() > -cfg.max_overscroll);

    assert!(axis.release(500.0, &cfg));
    assert_eq!(axis.refresh, ScrollRefreshState::Refreshing);
    assert_eq!(axis.velocity, 0.0);

    // Complete refresh and verify spring-back + snap.
    axis.finish_refresh();
    for _ in 0..120 {
        let _ = axis.step(1.0 / 60.0, &cfg, &[], false);
    }
    assert!(axis.offset.abs() < 0.1);

    // Fling into middle then settle onto nearest 100px snap point.
    axis.offset = 140.0;
    let _ = axis.release(320.0, &cfg);
    for _ in 0..180 {
        let _ = axis.step(1.0 / 60.0, &cfg, &[], false);
    }
    assert!((axis.offset % 100.0).abs() < 0.1 || (100.0 - (axis.offset % 100.0)).abs() < 0.1);

    // Reduce motion snaps instantaneously with zero residual velocity.
    axis.offset = 249.0;
    axis.velocity = 900.0;
    let outcome = axis.step(0.016, &cfg, &[50.0, 220.0], true);
    assert!(outcome.changed);
    assert_eq!(axis.offset, 220.0);
    assert_eq!(axis.velocity, 0.0);

    // Malformed NaN/negative inputs remain finite and clamped.
    axis.set_max_scroll(-50.0);
    assert_eq!(axis.max_scroll, 0.0);
    axis.drag_by(f32::NAN, &cfg);
    let _ = axis.release(f32::INFINITY, &cfg);
    assert!(axis.velocity.is_finite());
    axis.offset = f32::NAN;
    let _ = axis.step(f32::NAN, &cfg, &[f32::NAN], false);
    assert_eq!(axis.offset, 0.0);
}

#[test]
fn stylus_telemetry_and_custom_cursor_sanitize_extreme_values() {
    let sample = StylusInputState::sanitized(StylusPointerKind::PenTip, 1.5, -140.0, 120.0, -30.0);
    assert_eq!(sample.pressure, 1.0);
    assert_eq!(sample.tilt_x_deg, -90.0);
    assert_eq!(sample.tilt_y_deg, 90.0);
    assert_eq!(sample.twist_deg, 330.0);

    let mid = StylusInputState::sanitized(StylusPointerKind::PenTip, 0.5, 0.0, 0.0, 0.0);
    assert!((mid.pressure_curve(2.0) - 0.25).abs() < 1e-6);
    assert!((mid.pressure_curve(f32::NAN) - 0.5).abs() < 1e-6);

    let nan_sample = StylusInputState::sanitized(
        StylusPointerKind::PenEraser,
        f32::NAN,
        f32::NAN,
        0.0,
        f32::INFINITY,
    );
    assert_eq!(nan_sample.pressure, 0.0);
    assert_eq!(nan_sample.tilt_x_deg, 0.0);
    assert_eq!(nan_sample.twist_deg, 0.0);

    let cursor = UiCustomCursorSpec::new(UiCursorShape::Custom(7), [-4.0, f32::NAN]);
    assert_eq!(cursor.hotspot_px, [0.0, 0.0]);
    assert!(cursor.visible);
}

#[test]
fn shortcut_manager_detects_conflicts_and_prefers_scoped_bindings() {
    let mut mgr = UiShortcutManager::new();
    let ctrl_shift = UiShortcutModifiers::CTRL.union(UiShortcutModifiers::SHIFT);
    let shift_ctrl = UiShortcutModifiers::SHIFT.union(UiShortcutModifiers::CTRL);

    let global_save = UiShortcutChord {
        context_id: 0,
        modifiers: ctrl_shift,
        key_code: 83,
    };
    assert!(mgr.register(global_save, 1).is_ok());

    // Duplicate registration with same action is idempotent; different action conflicts.
    assert!(mgr.register(global_save, 1).is_ok());
    let conflict = mgr
        .register(
            UiShortcutChord {
                context_id: 0,
                modifiers: shift_ctrl,
                key_code: 83,
            },
            2,
        )
        .expect_err("must reject conflicting chord");
    assert_eq!(conflict.existing_action_id, 1);
    assert_eq!(conflict.requested_action_id, 2);

    // Scoped binding overrides global binding cleanly.
    let scoped = UiShortcutChord {
        context_id: 10,
        modifiers: ctrl_shift,
        key_code: 83,
    };
    assert!(mgr.register(scoped, 99).is_ok());
    assert_eq!(mgr.dispatch(10, shift_ctrl, 83), Some(99));
    assert_eq!(mgr.dispatch(42, shift_ctrl, 83), Some(1));
    assert_eq!(mgr.unregister(scoped), Some(99));
    assert_eq!(mgr.dispatch(10, shift_ctrl, 83), Some(1));
    assert_eq!(mgr.len(), 1);
}
