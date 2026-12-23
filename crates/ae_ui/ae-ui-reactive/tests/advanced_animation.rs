// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Verification tests for scroll-driven animation tracks, arc-length motion-path sampling,
//! and additive animation blending with `ReduceMotion` and `NaN` resilience.

use ae_ui_core::ArcLengthPath;
use ae_ui_reactive::{
    ScrollDrivenAnimTrack, UiEasing, UiMotionPathSampler, compose_additive_scalar,
    compose_additive_vec4,
};

#[test]
fn scroll_driven_track_maps_clamped_progress_and_respects_reduce_motion() {
    let track = ScrollDrivenAnimTrack {
        start_offset: 100.0,
        end_offset: 300.0,
        easing: UiEasing::Linear,
        from_value: [0.0, 10.0, 0.0, 1.0],
        to_value: [100.0, 50.0, 0.0, 0.0],
    };

    assert_eq!(track.sample_vec4(0.0, false), [0.0, 10.0, 0.0, 1.0]);
    assert_eq!(track.sample_vec4(200.0, false), [50.0, 30.0, 0.0, 0.5]);
    assert_eq!(track.sample_vec4(450.0, false), [100.0, 50.0, 0.0, 0.0]);
    assert_eq!(track.sample_vec4(220.0, true), [100.0, 50.0, 0.0, 0.0]);
    assert_eq!(track.sample_vec4(180.0, true), [0.0, 10.0, 0.0, 1.0]);
    assert_eq!(track.sample_progress(f32::NAN), 0.0);

    let degenerate = ScrollDrivenAnimTrack {
        start_offset: 50.0,
        end_offset: 50.0,
        ..track
    };
    assert_eq!(degenerate.sample_progress(49.0), 0.0);
    assert_eq!(degenerate.sample_progress(50.0), 1.0);
}

#[test]
fn motion_path_sampler_reuses_arc_length_path_and_handles_empty_input() {
    let path = ArcLengthPath::from_polyline(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]]);
    let sampler = UiMotionPathSampler::new(path, UiEasing::Linear, true);

    let mid = sampler.sample(0.25, false).expect("first leg midpoint");
    assert!((mid.position[0] - 50.0).abs() < 1e-4);
    assert!(mid.position[1].abs() < 1e-4);
    assert!(mid.rotation_rad.abs() < 1e-4);

    let leg2 = sampler.sample(0.75, false).expect("second leg midpoint");
    assert!((leg2.position[0] - 100.0).abs() < 1e-4);
    assert!((leg2.position[1] - 50.0).abs() < 1e-4);
    assert!((leg2.rotation_rad - std::f32::consts::FRAC_PI_2).abs() < 1e-4);

    let snapped = sampler.sample(0.6, true).expect("reduce_motion snap");
    assert!((snapped.position[0] - 100.0).abs() < 1e-4);
    assert!((snapped.position[1] - 100.0).abs() < 1e-4);

    let empty = UiMotionPathSampler::new(ArcLengthPath::default(), UiEasing::Linear, false);
    assert!(empty.sample(0.5, false).is_none());
}

#[test]
fn additive_blending_clamps_weight_rejects_nan_and_disables_under_reduce_motion() {
    assert_eq!(compose_additive_scalar(10.0, 4.0, 0.5, false), 12.0);
    assert_eq!(compose_additive_scalar(10.0, 4.0, 3.0, false), 14.0);
    assert_eq!(compose_additive_scalar(10.0, 4.0, -1.0, false), 10.0);
    assert_eq!(compose_additive_scalar(10.0, 4.0, 1.0, true), 10.0);
    assert_eq!(compose_additive_scalar(10.0, f32::NAN, 1.0, false), 10.0);

    let vec_out = compose_additive_vec4(
        [1.0, 2.0, 3.0, 4.0],
        [10.0, f32::INFINITY, -2.0, 0.0],
        0.5,
        false,
    );
    assert_eq!(vec_out, [6.0, 2.0, 2.0, 4.0]);
}
