// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! FPS-independent 3D `RootMotionDelta` extraction across clip timestamps/loops and dynamic
//! `MotionWarpSolver` steering across `ActiveWarpWindow` targets.

use crate::clip::safe_normalize_quat;
use crate::clip_asset::{AnimationClipAsset, RootMotionTrack};
use crate::pose::{POSE_WEIGHT_EPSILON, PoseBuffer};
use crate::sampler::normalize_sample_time;
use ae_animator::{ActiveWarpWindow, RootMotionMode};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};

const MIN_WARP_SPAN: f32 = 1e-4;
const MAX_WARP_SCALE: f32 = 8.0;

/// Local-space (or world-transformed) root displacement and rotation delta extracted over a
/// discrete simulation step `[prev_norm, cur_norm]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RootMotionDelta {
    /// Extracted root translation displacement in meters.
    pub translation: Vec3,
    /// Extracted root rotation quaternion delta.
    pub rotation: Quat,
}

impl Default for RootMotionDelta {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
        }
    }
}

impl RootMotionDelta {
    /// Returns `true` when non-negligible root translation or rotation is present.
    #[must_use]
    pub fn has_motion(&self) -> bool {
        self.translation.length_squared() > 1e-12 || (1.0 - self.rotation.w.abs()).abs() > 1e-6
    }

    /// Extracts signed yaw angular displacement in radians around `+Y`.
    #[must_use]
    pub fn yaw_delta_rad(&self) -> f32 {
        let q = safe_normalize_quat(self.rotation);
        let fwd = q * Vec3::Z;
        let angle = fwd.x.atan2(fwd.z);
        if angle.is_finite() { angle } else { 0.0 }
    }
}

/// World-space destination pose supplied to [`MotionWarpSolver`] for an active [`ActiveWarpWindow`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionWarpTarget {
    /// Desired world-space landing position in meters.
    pub position: Vec3,
    /// Desired world-space facing quaternion orientation.
    pub rotation: Quat,
    /// Whether `rotation` should steer character orientation when `warp_rotation` is enabled.
    pub has_rotation: bool,
}

impl Default for MotionWarpTarget {
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            has_rotation: false,
        }
    }
}

/// Evaluates continuous [`RootMotionDelta`] between normalized clip timestamps `prev_norm` and
/// `cur_norm`, preserving telescoping displacement invariance regardless of frame rate (`60` vs
/// `240 FPS`) and crossing loop boundaries .
///
/// Also supports left/right sagittal mirroring and selective [`RootMotionMode`] axis filtering.
#[must_use]
pub fn extract_root_motion_interval(
    track: &RootMotionTrack,
    duration_secs: f32,
    looping: bool,
    prev_norm: f32,
    cur_norm: f32,
    mode: RootMotionMode,
    mirror: bool,
) -> RootMotionDelta {
    let dur = if duration_secs.is_finite() && duration_secs > 1e-4 {
        duration_secs
    } else {
        1.0
    };
    let prev_n = if prev_norm.is_finite() {
        prev_norm.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cur_n = if cur_norm.is_finite() {
        cur_norm.clamp(0.0, 1.0)
    } else {
        prev_n
    };

    let (raw_trans, raw_rot) = if cur_n >= prev_n {
        segment_delta(track, prev_n * dur, cur_n * dur)
    } else if looping {
        let (t1, r1) = segment_delta(track, prev_n * dur, dur);
        let (t2, r2) = segment_delta(track, 0.0, cur_n * dur);
        (t1 + r1 * t2, safe_normalize_quat(r2 * r1))
    } else {
        (Vec3::ZERO, Quat::IDENTITY)
    };

    filter_and_mirror_delta(raw_trans, raw_rot, mode, mirror)
}

/// Strips extracted root-bone displacement from joint `root_joint_idx` inside `pose` according to
/// `mode` so characters translated by physics capsules do not double-translate visually.
pub fn cancel_extracted_root_in_pose(
    pose: &mut PoseBuffer,
    clip: Option<&AnimationClipAsset>,
    root_joint_idx: usize,
    time_secs: f32,
    mode: RootMotionMode,
) {
    let Some(root_pose) = pose.joints.get_mut(root_joint_idx) else {
        return;
    };
    let Some(clip_asset) = clip else {
        if !mode.bake_position_xz {
            root_pose.translation.x = 0.0;
            root_pose.translation.z = 0.0;
        }
        if !mode.bake_position_y {
            root_pose.translation.y = 0.0;
        }
        return;
    };
    let Some(ref rm) = clip_asset.root_motion_track else {
        return;
    };
    let t = normalize_sample_time(clip_asset.duration_secs, clip_asset.looping, time_secs);
    let cum_t = rm.translation.sample(t);
    if !mode.bake_position_xz && cum_t.x.is_finite() && cum_t.z.is_finite() {
        root_pose.translation.x -= cum_t.x;
        root_pose.translation.z -= cum_t.z;
    }
    if !mode.bake_position_y && cum_t.y.is_finite() {
        root_pose.translation.y -= cum_t.y;
    }
    if !mode.bake_rotation_y {
        let cum_r = safe_normalize_quat(rm.rotation.sample(t));
        let yaw_only = extract_yaw_quat(cum_r);
        root_pose.rotation =
            safe_normalize_quat(yaw_only.conjugate() * safe_normalize_quat(root_pose.rotation));
    }
}

/// Computes remaining cumulative root displacement magnitude in meters between `cur_norm` and
/// `end_norm` across `track` (used by [`MotionWarpSolver`] for exact analytical distance scaling).
#[must_use]
pub fn remaining_track_translation_len(
    track: &RootMotionTrack,
    duration_secs: f32,
    cur_norm: f32,
    end_norm: f32,
) -> f32 {
    let dur = if duration_secs.is_finite() && duration_secs > 1e-4 {
        duration_secs
    } else {
        1.0
    };
    let a = cur_norm.clamp(0.0, 1.0) * dur;
    let b = end_norm.clamp(0.0, 1.0) * dur;
    if b <= a + 1e-6 {
        return 0.0;
    }
    let pa = track.translation.sample(a);
    let pb = track.translation.sample(b);
    let len = (pb - pa).length();
    if len.is_finite() { len } else { 0.0 }
}

/// Dynamic motion-warping solver adjusting world-space root motion displacement and facing
/// rotation during an active [`ActiveWarpWindow`] to hit a target [`MotionWarpTarget`].
#[derive(Debug, Clone, Copy, Default)]
pub struct MotionWarpSolver;

impl MotionWarpSolver {
    /// Warps world-space `delta` toward `target` across `window`.
    ///
    /// When `prev_norm` and an optional [`RootMotionTrack`] + `clip_duration` are provided,
    /// scales the translation increment by the exact ratio of remaining world distance to remaining
    /// authored clip distance over `[prev_norm, end_norm]` so the character converges precisely on
    /// `target.position` when `window.cur_norm` reaches `window.end_norm`. Falls back cleanly to
    /// remaining window time fraction when lookahead track data is unavailable.
    #[must_use]
    pub fn solve_step(
        entity_pos: Vec3,
        entity_rot: Quat,
        world_delta: RootMotionDelta,
        window: ActiveWarpWindow,
        target: MotionWarpTarget,
        prev_norm: Option<f32>,
        track_info: Option<(&RootMotionTrack, f32)>,
    ) -> RootMotionDelta {
        let mut out = world_delta;
        let span = (window.end_norm - window.start_norm).max(MIN_WARP_SPAN);
        let cur_progress = ((window.cur_norm - window.start_norm) / span).clamp(0.0, 1.0);
        let prev_progress = prev_norm
            .map_or(cur_progress, |p| {
                ((p - window.start_norm) / span).clamp(0.0, 1.0)
            })
            .min(cur_progress);

        if window.warp_translation {
            let to_target = if target.position.is_finite() && entity_pos.is_finite() {
                target.position - entity_pos
            } else {
                Vec3::ZERO
            };
            let remaining_world = to_target.length();
            let raw_step_len = world_delta.translation.length();

            if remaining_world <= 1e-5 {
                out.translation = Vec3::ZERO;
            } else if raw_step_len > POSE_WEIGHT_EPSILON {
                let start_for_rem = prev_norm.unwrap_or(window.cur_norm);
                let step_len = if let Some((track, dur)) = track_info {
                    let rem_clip =
                        remaining_track_translation_len(track, dur, start_for_rem, window.end_norm);
                    if rem_clip > 1e-5 {
                        (remaining_world * (raw_step_len / rem_clip))
                            .clamp(0.0, raw_step_len * MAX_WARP_SCALE)
                            .min(remaining_world)
                    } else {
                        remaining_world
                    }
                } else {
                    let rem_frac = (1.0 - prev_progress).max(1e-3);
                    let d_prog = (cur_progress - prev_progress).max(0.0);
                    let frac = (d_prog / rem_frac).clamp(0.0, 1.0);
                    if frac > 0.0 {
                        (remaining_world * frac).min(remaining_world)
                    } else {
                        (raw_step_len / rem_frac)
                            .clamp(0.0, raw_step_len * MAX_WARP_SCALE)
                            .min(remaining_world)
                    }
                };
                out.translation = to_target.normalize() * step_len;
            } else if cur_progress >= 1.0 - 1e-4 {
                out.translation = to_target;
            }
        }

        if window.warp_rotation && target.has_rotation {
            let cur_q = safe_normalize_quat(entity_rot);
            let dst_q = safe_normalize_quat(target.rotation);
            let cur_fwd = Vec3::new((cur_q * Vec3::Z).x, 0.0, (cur_q * Vec3::Z).z);
            let dst_fwd = Vec3::new((dst_q * Vec3::Z).x, 0.0, (dst_q * Vec3::Z).z);
            if cur_fwd.length_squared() > 1e-6 && dst_fwd.length_squared() > 1e-6 {
                let a = cur_fwd.normalize();
                let b = dst_fwd.normalize();
                let angle = a.z.atan2(a.x) - b.z.atan2(b.x);
                let shortest = normalize_angle_pi(angle);
                let rem_frac = (1.0 - prev_progress).max(1e-3);
                let step_frac = if cur_progress >= 1.0 - 1e-4 {
                    1.0
                } else {
                    ((cur_progress - prev_progress).max(0.0) / rem_frac).clamp(0.0, 1.0)
                };
                let step_yaw = if step_frac > 0.0 {
                    shortest * step_frac
                } else {
                    shortest * (cur_progress + 0.15).clamp(0.0, 1.0)
                };
                out.rotation = Quat::from_rotation_y(step_yaw);
            }
        }

        out
    }
}

fn segment_delta(track: &RootMotionTrack, t0: f32, t1: f32) -> (Vec3, Quat) {
    let p0 = track.translation.sample(t0);
    let p1 = track.translation.sample(t1);
    let r0 = safe_normalize_quat(track.rotation.sample(t0));
    let r1 = safe_normalize_quat(track.rotation.sample(t1));
    let disp = p1 - p0;
    let safe_disp = if disp.is_finite() { disp } else { Vec3::ZERO };
    // Express world-clip delta in starting root frame `r0` so arbitrary rotation + movement curves
    // compose cleanly onto the character's current facing transform.
    let local_disp = r0.conjugate() * safe_disp;
    let delta_rot = safe_normalize_quat(r1 * r0.conjugate());
    (local_disp, delta_rot)
}

fn filter_and_mirror_delta(
    mut trans: Vec3,
    mut rot: Quat,
    mode: RootMotionMode,
    mirror: bool,
) -> RootMotionDelta {
    if mode.bake_position_xz {
        trans.x = 0.0;
        trans.z = 0.0;
    }
    if mode.bake_position_y {
        trans.y = 0.0;
    }
    if mode.bake_rotation_y {
        rot = Quat::IDENTITY;
    } else {
        rot = extract_yaw_quat(rot);
    }
    if mirror {
        trans.x = -trans.x;
        let q = rot;
        rot = safe_normalize_quat(Quat::from_xyzw(q.x, -q.y, -q.z, q.w));
    }
    RootMotionDelta {
        translation: trans,
        rotation: rot,
    }
}

#[inline]
fn extract_yaw_quat(q: Quat) -> Quat {
    let n = safe_normalize_quat(q);
    let fwd = n * Vec3::Z;
    let horiz = Vec3::new(fwd.x, 0.0, fwd.z);
    if horiz.length_squared() <= 1e-8 {
        return Quat::IDENTITY;
    }
    let h = horiz.normalize();
    let yaw = h.x.atan2(h.z);
    Quat::from_rotation_y(yaw)
}

#[inline]
fn normalize_angle_pi(mut angle: f32) -> f32 {
    if !angle.is_finite() {
        return 0.0;
    }
    let two_pi = std::f32::consts::TAU;
    angle = (angle + std::f32::consts::PI).rem_euclid(two_pi) - std::f32::consts::PI;
    angle
}
