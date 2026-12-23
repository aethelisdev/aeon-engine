// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Scroll-driven timeline evaluation, arc-length motion-path sampling (reusing
//! [`ae_ui_core::ArcLengthPath`]), and additive animation blending with strict `ReduceMotion`
//! and `NaN` guards.

use crate::animation::easing::{UiEasing, eval_easing};
use ae_ui_core::ArcLengthPath;
use serde::{Deserialize, Serialize};

/// Maps a scroll offset range `[start_offset, end_offset]` onto an eased `[f32; 4]` value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ScrollDrivenAnimTrack {
    /// Scroll offset (`px`) producing `from_value`.
    pub start_offset: f32,
    /// Scroll offset (`px`) producing `to_value`.
    pub end_offset: f32,
    /// Easing curve applied to normalized scroll progress.
    pub easing: UiEasing,
    /// Start value sampled at or before `start_offset`.
    pub from_value: [f32; 4],
    /// End value sampled at or after `end_offset`.
    pub to_value: [f32; 4],
}

impl ScrollDrivenAnimTrack {
    /// Evaluates normalized eased progress in `[0.0, 1.0]` for `scroll_offset`.
    ///
    /// Returns `0.0` when `scroll_offset` is non-finite or the range is degenerate.
    #[must_use]
    pub fn sample_progress(&self, scroll_offset: f32) -> f32 {
        if !scroll_offset.is_finite()
            || !self.start_offset.is_finite()
            || !self.end_offset.is_finite()
        {
            return 0.0;
        }
        let span = self.end_offset - self.start_offset;
        if span.abs() <= 1e-6 {
            return if scroll_offset >= self.end_offset {
                1.0
            } else {
                0.0
            };
        }
        let raw_t = ((scroll_offset - self.start_offset) / span).clamp(0.0, 1.0);
        eval_easing(self.easing, raw_t)
    }

    /// Evaluates the interpolated `[f32; 4]` property value for `scroll_offset`.
    ///
    /// When `reduce_motion` is `true`, snaps cleanly to the closer endpoint (`0.0` or `1.0`).
    #[must_use]
    pub fn sample_vec4(&self, scroll_offset: f32, reduce_motion: bool) -> [f32; 4] {
        let t = if reduce_motion {
            if self.sample_progress(scroll_offset) >= 0.5 {
                1.0
            } else {
                0.0
            }
        } else {
            self.sample_progress(scroll_offset)
        };
        [
            lerp_clean(self.from_value[0], self.to_value[0], t),
            lerp_clean(self.from_value[1], self.to_value[1], t),
            lerp_clean(self.from_value[2], self.to_value[2], t),
            lerp_clean(self.from_value[3], self.to_value[3], t),
        ]
    }
}

/// Output sample produced by [`UiMotionPathSampler::sample`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiMotionPathPose {
    /// Local 2D position along the curve.
    pub position: [f32; 2],
    /// Optional tangent rotation in radians (`0.0` when `orient_to_path` is disabled).
    pub rotation_rad: f32,
}

/// Drives UI element motion along a shared [`ArcLengthPath`] at constant perceived speed.
#[derive(Debug, Clone, PartialEq)]
pub struct UiMotionPathSampler {
    path: ArcLengthPath,
    /// Easing curve applied to normalized travel progress `t ∈ [0.0, 1.0]`.
    pub easing: UiEasing,
    /// When `true`, reports tangent angle in radians alongside position.
    pub orient_to_path: bool,
}

impl UiMotionPathSampler {
    /// Wraps an indexed [`ArcLengthPath`] with easing and tangent-orientation settings.
    #[must_use]
    pub const fn new(path: ArcLengthPath, easing: UiEasing, orient_to_path: bool) -> Self {
        Self {
            path,
            easing,
            orient_to_path,
        }
    }

    /// Samples pose at normalized progress `t` (clamped to `[0.0, 1.0]`).
    ///
    /// When `reduce_motion` is `true`, snaps cleanly to path endpoints (`0.0` or `1.0`).
    #[must_use]
    pub fn sample(&self, t: f32, reduce_motion: bool) -> Option<UiMotionPathPose> {
        let total = self.path.total_length();
        if total <= 0.0 {
            return None;
        }
        let clamped = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let eased = if reduce_motion {
            if clamped >= 0.5 { 1.0 } else { 0.0 }
        } else {
            eval_easing(self.easing, clamped)
        };
        let sample = self.path.sample_at_distance(eased * total)?;
        Some(UiMotionPathPose {
            position: sample.position,
            rotation_rad: if self.orient_to_path {
                sample.angle_rad
            } else {
                0.0
            },
        })
    }
}

/// Blends an additive scalar offset onto `base` scaled by clamped `weight ∈ [0.0, 1.0]`.
///
/// Returns sanitized `base` unchanged when `reduce_motion` is `true` or `delta` is non-finite.
#[must_use]
pub fn compose_additive_scalar(base: f32, delta: f32, weight: f32, reduce_motion: bool) -> f32 {
    let b = if base.is_finite() { base } else { 0.0 };
    if reduce_motion || !delta.is_finite() || !weight.is_finite() {
        return b;
    }
    b + delta * weight.clamp(0.0, 1.0)
}

/// Blends an additive `[f32; 4]` vector offset onto `base` scaled by clamped `weight ∈ [0.0, 1.0]`.
///
/// Performs zero heap allocations and ignores non-finite additive components cleanly.
#[must_use]
pub fn compose_additive_vec4(
    base: [f32; 4],
    delta: [f32; 4],
    weight: f32,
    reduce_motion: bool,
) -> [f32; 4] {
    [
        compose_additive_scalar(base[0], delta[0], weight, reduce_motion),
        compose_additive_scalar(base[1], delta[1], weight, reduce_motion),
        compose_additive_scalar(base[2], delta[2], weight, reduce_motion),
        compose_additive_scalar(base[3], delta[3], weight, reduce_motion),
    ]
}

fn lerp_clean(a: f32, b: f32, t: f32) -> f32 {
    let ca = if a.is_finite() { a } else { 0.0 };
    let cb = if b.is_finite() { b } else { 0.0 };
    ca + (cb - ca) * t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::timeline::UiAnimPlayer;
    use ae_ecs::World;
    use ae_plugin_api::{UiElement, UiRenderTransform};

    #[test]
    fn test_player_scroll_motion_path_and_additive_helpers() {
        let mut world = World::new();
        let ent = world.spawn((UiElement::default(), UiRenderTransform::default()));
        let scroll = ScrollDrivenAnimTrack {
            start_offset: 0.0,
            end_offset: 100.0,
            easing: UiEasing::Linear,
            from_value: [0.2, 0.0, 0.0, 0.0],
            to_value: [1.0, 0.0, 0.0, 0.0],
        };
        assert!(UiAnimPlayer::apply_scroll_driven_alpha(
            &mut world, ent, &scroll, 50.0, false
        ));
        assert!((world.get_copied::<UiElement>(ent).expect("el").alpha - 0.6).abs() < 1e-4);
        assert!(UiAnimPlayer::apply_scroll_driven_alpha(
            &mut world, ent, &scroll, 60.0, true
        ));
        assert!((world.get_copied::<UiElement>(ent).expect("el").alpha - 1.0).abs() < 1e-4);
        assert!(UiAnimPlayer::apply_scroll_driven_alpha(
            &mut world,
            ent,
            &scroll,
            f32::NAN,
            false
        ));
        assert!((world.get_copied::<UiElement>(ent).expect("el").alpha - 0.2).abs() < 1e-4);

        let sampler = UiMotionPathSampler::new(
            ArcLengthPath::from_polyline(&[[0.0, 0.0], [100.0, 0.0]]),
            UiEasing::Linear,
            true,
        );
        let pose = UiAnimPlayer::apply_motion_path_transform(&mut world, ent, &sampler, 0.5, false)
            .expect("pose");
        assert!((pose.position[0] - 50.0).abs() < 1e-3);
        let rt = world.get_copied::<UiRenderTransform>(ent).expect("rt");
        assert!((rt.translation[0] - 50.0).abs() < 1e-3);
        assert!(UiAnimPlayer::apply_additive_alpha(
            &mut world, ent, 0.5, 1.0, false
        ));
        assert!((world.get_copied::<UiElement>(ent).expect("el").alpha - 0.7).abs() < 1e-4);
        assert_eq!(
            UiAnimPlayer::eval_additive_color(
                [0.8, 0.1, 0.0, 1.0],
                [0.5, -0.5, 0.2, 0.0],
                1.0,
                true
            ),
            [0.8, 0.1, 0.0, 1.0]
        );
        assert_eq!(
            UiAnimPlayer::eval_additive_color(
                [0.8, 0.1, 0.0, 1.0],
                [0.5, -0.5, 0.2, 0.0],
                1.0,
                false
            ),
            [1.0, 0.0, 0.2, 1.0]
        );
    }
}
