// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Tests for Designer sizing modes, pseudo-state locks, DPI curves, overdraw heatmaps,
//! Locale/RTL overflow badges, and framed Live Device Push transport packets.

use crate::{
    LivePushTransport, LoopbackLivePushTransport, OverdrawHeatBucket, UiDpiScaleCurve,
    UiDpiScalePoint, UiLivePushPayload, UiPseudoStateLock, UiSizingMode, compute_overdraw_heatmap,
    decode_live_push_frame, encode_live_push_frame, evaluate_locale_overflow, resolve_axis_extent,
};
use ae_plugin_api::UiRect;
use ae_ui_reactive::localization::UiTextDirection;

#[test]
fn sizing_modes_and_dpi_curve_handle_normal_and_degenerate_inputs() {
    assert_eq!(
        resolve_axis_extent(UiSizingMode::Fixed(120.0), 40.0, 300.0),
        120.0
    );
    assert_eq!(
        resolve_axis_extent(UiSizingMode::Fixed(f32::NAN), 40.0, 300.0),
        0.0
    );
    assert_eq!(resolve_axis_extent(UiSizingMode::Hug, 64.0, 300.0), 64.0);
    assert_eq!(
        resolve_axis_extent(UiSizingMode::Fill { weight: 1.0 }, 20.0, 300.0),
        300.0
    );
    assert_eq!(
        resolve_axis_extent(UiSizingMode::Fill { weight: 0.0 }, 20.0, 300.0),
        0.0
    );
    assert_eq!(UiPseudoStateLock::default(), UiPseudoStateLock::None);

    let curve = UiDpiScaleCurve::from_points(&[
        UiDpiScalePoint {
            width_px: 1920.0,
            scale: 1.5,
        },
        UiDpiScalePoint {
            width_px: -10.0,
            scale: 9.0,
        },
        UiDpiScalePoint {
            width_px: 1280.0,
            scale: 1.0,
        },
    ]);
    assert_eq!(curve.evaluate(800.0), 1.0);
    assert!((curve.evaluate(1600.0) - 1.25).abs() < 1e-4);
    assert_eq!(curve.evaluate(3840.0), 1.5);
    assert_eq!(curve.evaluate(f32::NAN), 1.0);
}

#[test]
fn overdraw_heatmap_and_locale_rtl_overflow_badge_report_accurate_metrics() {
    let rects = [
        UiRect::new(0.0, 0.0, 100.0, 100.0),
        UiRect::new(0.0, 0.0, 50.0, 50.0),
        UiRect::new(0.0, 0.0, 50.0, 50.0),
        UiRect::new(10.0, 10.0, 40.0, 40.0),
    ];
    let map = compute_overdraw_heatmap([100.0, 100.0], 2, 2, &rects).expect("valid heatmap");
    assert_eq!(map.max_depth, 4);
    assert_eq!(
        OverdrawHeatBucket::from_depth(map.max_depth),
        OverdrawHeatBucket::Heavy
    );
    assert_eq!(
        OverdrawHeatBucket::from_depth(8),
        OverdrawHeatBucket::Critical
    );
    assert_eq!(map.counts, vec![4, 1, 1, 1]);
    assert!(compute_overdraw_heatmap([0.0, 100.0], 2, 2, &rects).is_none());

    let rtl = evaluate_locale_overflow("مرحبا بالعالم", 180.0, 120.0);
    assert_eq!(rtl.direction, UiTextDirection::Rtl);
    assert!(rtl.overflows);
    assert!((rtl.overflow_px - 60.0).abs() < 1e-4);

    let ltr = evaluate_locale_overflow("Hello", 40.0, 120.0);
    assert_eq!(ltr.direction, UiTextDirection::Ltr);
    assert!(!ltr.overflows);
    assert_eq!(ltr.overflow_px, 0.0);
}

#[test]
fn live_push_frame_round_trips_and_rejects_corruption() {
    let payload = UiLivePushPayload {
        revision: 7,
        virtual_path: "Content/ui/hud.aeuitree".to_string(),
        body_json: r#"{"nodes":[]}"#.to_string(),
    };
    let frame = encode_live_push_frame(&payload).expect("encode frame");
    let mut loopback = LoopbackLivePushTransport::default();
    loopback.send_frame(&frame).expect("send valid frame");
    assert_eq!(loopback.received_frames.len(), 1);
    assert_eq!(
        decode_live_push_frame(&loopback.received_frames[0]).expect("decode"),
        payload
    );

    let mut bad_crc = frame.clone();
    let last = bad_crc.len() - 1;
    bad_crc[last] ^= 0xFF;
    assert!(decode_live_push_frame(&bad_crc).is_err());
    assert!(loopback.send_frame(&bad_crc).is_err());

    let mut bad_magic = frame;
    bad_magic[0] = b'X';
    assert!(decode_live_push_frame(&bad_magic).is_err());
    assert!(decode_live_push_frame(&[0u8; 4]).is_err());
}
