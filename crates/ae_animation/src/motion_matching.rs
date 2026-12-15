// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 3D Motion Matching Feature Extraction & Candidate Database (`PoseDatabase`)
//!
//! Pre-bakes dense candidate animation frames across `.aeanim` clips with normalized future
//! character-space trajectories and limb positions/velocities, then performs hysteresis-guarded
//! nearest-neighbor search with bitmask tag filtering and `Inertialization` transition hints.

use crate::clip::safe_normalize_quat;
use crate::clip_asset::AnimationClipAsset;
use crate::pose::PoseBuffer;
use crate::sampler::{normalize_sample_time, sample_clip_stateless_into, sample_root_motion_track};
use crate::skeleton::Skeleton;
use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};

/// Number of future character trajectory horizon points encoded per [`PoseFeatureVector`].
pub const TRAJECTORY_POINT_COUNT: usize = 3;

/// Number of tracked character-space skeletal feature joints per [`PoseFeatureVector`].
pub const FEATURE_BONE_COUNT: usize = 3;

/// Single future root trajectory point expressed in the evaluated frame's local horizontal plane.
///
/// `+Z` represents forward along the character's current horizontal facing direction and `+X`
/// represents lateral right offset in meters.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct TrajectorySamplePoint {
    /// Future horizontal `[right_x, forward_z]` displacement in meters.
    pub offset_xz: [f32; 2],
    /// Future unit horizontal facing direction `[right_x, forward_z]`.
    pub facing_xz: [f32; 2],
}

/// Character-space joint position and velocity feature captured for phase/foot-lock matching.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct MotionBoneFeature {
    /// Joint position relative to root in character local space (meters).
    pub pos: Vec3,
    /// Joint linear velocity relative to root in character local space (meters/second).
    pub vel: Vec3,
}

/// Complete compact Motion Matching feature descriptor baked per candidate database frame.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct PoseFeatureVector {
    /// Character-local future trajectory horizons (e.g., `+0.2s`, `+0.4s`, `+0.6s`).
    pub trajectory: [TrajectorySamplePoint; TRAJECTORY_POINT_COUNT],
    /// Character-local tracked joint positions and velocities (e.g., Pelvis, LeftFoot, RightFoot).
    pub bones: [MotionBoneFeature; FEATURE_BONE_COUNT],
}

/// Tunable cost weights and transition hysteresis parameters controlling Motion Matching search.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionMatchingWeights {
    /// Weight applied to future XZ trajectory displacement error.
    pub trajectory_pos: f32,
    /// Weight applied to future XZ facing direction error.
    pub trajectory_dir: f32,
    /// Weight applied to normalized joint offset error.
    pub bone_pos: f32,
    /// Weight applied to normalized joint velocity error.
    pub bone_vel: f32,
    /// Cost reduction granted to staying smoothly near the currently playing clip/time.
    pub continuity_bias: f32,
    /// Minimum normalized cost advantage required to jump to a different clip/timestamp.
    pub min_cost_improvement: f32,
    /// Minimum wall time in seconds between database re-queries (`0.0` queries every step).
    pub search_interval_secs: f32,
    /// Default quintic inertialization blend duration when switching clips or timestamps.
    pub inertial_duration_secs: f32,
}

impl Default for MotionMatchingWeights {
    fn default() -> Self {
        Self {
            trajectory_pos: 1.5,
            trajectory_dir: 1.0,
            bone_pos: 1.0,
            bone_vel: 0.75,
            continuity_bias: 0.12,
            min_cost_improvement: 0.05,
            search_interval_secs: 0.1,
            inertial_duration_secs: 0.18,
        }
    }
}

/// Configuration controlling feature extraction during [`PoseDatabase::build`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionFeatureConfig {
    /// Explicit joint indices in `Skeleton` tracked for stride/contact matching (data-driven).
    pub feature_joints: [Option<usize>; FEATURE_BONE_COUNT],
    /// Future trajectory lookahead offsets in seconds relative to candidate frame `t`.
    pub horizons_secs: [f32; TRAJECTORY_POINT_COUNT],
    /// Candidate slice spacing in seconds (`1/30` = 30 Hz database density).
    pub sample_stride_secs: f32,
    /// Cost weighting and switch hysteresis settings.
    pub weights: MotionMatchingWeights,
}

impl Default for MotionFeatureConfig {
    fn default() -> Self {
        Self {
            feature_joints: [Some(0), None, None],
            horizons_secs: [0.2, 0.4, 0.6],
            sample_stride_secs: 1.0 / 30.0,
            weights: MotionMatchingWeights::default(),
        }
    }
}

/// Single searchable candidate frame stored inside [`PoseDatabase`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MotionDatabaseEntry {
    /// Source `.aeanim` asset GUID.
    pub clip_guid: u64,
    /// Timestamp within the clip in seconds (`[0.0, clip_duration]`).
    pub time_secs: f32,
    /// Source clip duration in seconds.
    pub clip_duration: f32,
    /// Whether playback wraps continuously at `clip_duration`.
    pub looping: bool,
    /// Bitmask locomotion/stance flags (e.g., idle, walk, sprint, crouch).
    pub tags_mask: u64,
    /// Normalized-ready extracted feature descriptor.
    pub features: PoseFeatureVector,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct FeatureNormalization {
    inv_traj_pos: f32,
    inv_traj_dir: f32,
    inv_bone_pos: f32,
    inv_bone_vel: f32,
}

impl Default for FeatureNormalization {
    fn default() -> Self {
        Self {
            inv_traj_pos: 1.0,
            inv_traj_dir: 1.0,
            inv_bone_pos: 1.0,
            inv_bone_vel: 1.0,
        }
    }
}

/// Runtime query submitted to [`PoseDatabase::search`] from desired movement + current pose.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct MotionQuery {
    /// Desired character-local future XZ displacements and facing vectors.
    pub desired_trajectory: [TrajectorySamplePoint; TRAJECTORY_POINT_COUNT],
    /// Current character-local tracked bone positions & velocities.
    pub current_bones: [MotionBoneFeature; FEATURE_BONE_COUNT],
    /// Multiplier on bone feature cost (`0.0` matches purely on trajectory).
    pub bone_feature_weight_scale: f32,
    /// Candidate entries must contain all bits in `required_tags_mask`.
    pub required_tags_mask: u64,
    /// Candidate entries containing any bit in `excluded_tags_mask` are skipped.
    pub excluded_tags_mask: u64,
    /// Currently active clip GUID for continuity hysteresis.
    pub active_clip_guid: Option<u64>,
    /// Current playback cursor inside `active_clip_guid` in seconds.
    pub active_time_secs: f32,
}

/// Best candidate frame returned by [`PoseDatabase::search`].
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct MotionMatchResult {
    /// Selected clip asset GUID.
    pub clip_guid: u64,
    /// Matched timestamp within `clip_guid` in seconds.
    pub time_secs: f32,
    /// Source clip duration in seconds.
    pub clip_duration: f32,
    /// True if source clip loops .
    pub looping: bool,
    /// Weighted normalized feature distance score (lower is better).
    pub cost: f32,
    /// True when the query triggered a transition away from the ongoing cursor.
    pub switched: bool,
    /// Recommended inertialization blend duration when `switched == true`.
    pub inertial_duration_secs: f32,
}

/// Pre-baked, normalized Motion Matching database built across `.aeanim` clip assets.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PoseDatabase {
    config: MotionFeatureConfig,
    entries: Vec<MotionDatabaseEntry>,
    norm: FeatureNormalization,
}

impl PoseDatabase {
    /// Constructs a normalized [`PoseDatabase`] by sampling `clips` `(guid, asset, tags_mask)`
    /// against `skeleton` using `config`.
    ///
    /// Invalid or non-finite durations/strides are safely clamped (`>= 1e-3`). Empty inputs
    /// produce an empty database whose [`Self::search`] cleanly returns `None`.
    #[must_use]
    pub fn build(
        skeleton: &Skeleton,
        clips: &[(u64, &AnimationClipAsset, u64)],
        mut config: MotionFeatureConfig,
    ) -> Self {
        config.sample_stride_secs = sanitize_pos(config.sample_stride_secs, 1.0 / 30.0).max(1e-3);
        let fd_dt = 1.0 / 60.0_f32;
        let j_count = skeleton.len();
        let mut joints_now = Vec::new();
        let mut joints_next = Vec::new();
        let mut local_mats = vec![Mat4::IDENTITY; j_count];
        let mut globals_now = vec![Mat4::IDENTITY; j_count];
        let mut globals_next = vec![Mat4::IDENTITY; j_count];
        let mut eval_flags = vec![false; j_count];
        let mut entries = Vec::new();

        for &(clip_guid, clip, tags_mask) in clips {
            if !clip.duration_secs.is_finite() || clip.duration_secs <= 1e-4 {
                continue;
            }
            let dur = clip.duration_secs;
            let step_count = ((dur / config.sample_stride_secs).floor() as usize).max(1);
            for k in 0..step_count {
                let t = (k as f32) * config.sample_stride_secs;
                if t >= dur {
                    break;
                }
                let t_next = normalize_sample_time(dur, clip.looping, t + fd_dt);

                sample_clip_stateless_into(clip, Some(skeleton), t, &mut joints_now, None);
                sample_clip_stateless_into(clip, Some(skeleton), t_next, &mut joints_next, None);

                let bones = compute_bone_features_fd(
                    skeleton,
                    &config.feature_joints,
                    &joints_now,
                    &joints_next,
                    fd_dt,
                    &mut BoneFdScratch {
                        local_mats: &mut local_mats,
                        globals_now: &mut globals_now,
                        globals_next: &mut globals_next,
                        eval_flags: &mut eval_flags,
                    },
                );
                let trajectory = extract_local_trajectory(clip, t, config.horizons_secs);

                entries.push(MotionDatabaseEntry {
                    clip_guid,
                    time_secs: t,
                    clip_duration: dur,
                    looping: clip.looping,
                    tags_mask,
                    features: PoseFeatureVector { trajectory, bones },
                });
            }
        }

        let norm = compute_normalization(&entries);
        Self {
            config,
            entries,
            norm,
        }
    }

    /// Returns all baked candidate frames in deterministic insertion order.
    #[must_use]
    pub fn entries(&self) -> &[MotionDatabaseEntry] {
        &self.entries
    }

    /// Returns the active [`MotionFeatureConfig`].
    #[must_use]
    pub const fn config(&self) -> &MotionFeatureConfig {
        &self.config
    }

    /// Searches for the best matching frame matching tag filters, weighting trajectory, limb
    /// positions/velocities, and switch hysteresis. Zero heap allocations.
    #[must_use]
    pub fn search(&self, query: &MotionQuery) -> Option<MotionMatchResult> {
        if self.entries.is_empty() {
            return None;
        }
        let bone_scale = if query.bone_feature_weight_scale.is_finite() {
            query.bone_feature_weight_scale.max(0.0)
        } else {
            1.0
        };

        let mut best_idx: Option<usize> = None;
        let mut best_cost = f32::INFINITY;
        let mut active_idx: Option<usize> = None;
        let mut active_cost = f32::INFINITY;
        let mut active_time_err = f32::INFINITY;

        for (idx, entry) in self.entries.iter().enumerate() {
            if (entry.tags_mask & query.required_tags_mask) != query.required_tags_mask {
                continue;
            }
            if (entry.tags_mask & query.excluded_tags_mask) != 0 {
                continue;
            }

            let mut cost = score_entry(entry, query, &self.config.weights, &self.norm, bone_scale);
            let is_near_current = query.active_clip_guid == Some(entry.clip_guid) && {
                let dt = (entry.time_secs - query.active_time_secs).abs();
                dt <= self.config.sample_stride_secs * 1.5
            };
            if is_near_current {
                let dt = (entry.time_secs - query.active_time_secs).abs();
                cost = (cost - self.config.weights.continuity_bias).max(0.0);
                if dt < active_time_err {
                    active_time_err = dt;
                    active_idx = Some(idx);
                    active_cost = cost;
                }
            }

            if cost < best_cost {
                best_cost = cost;
                best_idx = Some(idx);
            }
        }

        let b_idx = best_idx?;
        if let Some(a_idx) = active_idx {
            let threshold = self.config.weights.min_cost_improvement.max(0.0);
            if best_cost + threshold >= active_cost {
                let active_e = self.entries[a_idx];
                return Some(MotionMatchResult {
                    clip_guid: active_e.clip_guid,
                    time_secs: active_e.time_secs,
                    clip_duration: active_e.clip_duration,
                    looping: active_e.looping,
                    cost: active_cost,
                    switched: false,
                    inertial_duration_secs: 0.0,
                });
            }
        }

        let chosen = self.entries[b_idx];
        let same_clip = query.active_clip_guid == Some(chosen.clip_guid);
        let small_jump = same_clip && (chosen.time_secs - query.active_time_secs).abs() <= 0.12_f32;
        Some(MotionMatchResult {
            clip_guid: chosen.clip_guid,
            time_secs: chosen.time_secs,
            clip_duration: chosen.clip_duration,
            looping: chosen.looping,
            cost: best_cost,
            switched: !small_jump,
            inertial_duration_secs: if small_jump {
                0.0
            } else {
                self.config.weights.inertial_duration_secs.max(0.0)
            },
        })
    }
}

/// Stateful per-node Motion Matching playback cursor & bone velocity observer.
#[derive(Debug, Clone, Default)]
pub struct MotionMatcherState {
    /// Currently active `.aeanim` clip GUID (`None` until first match).
    pub active_clip_guid: Option<u64>,
    /// Current playback cursor inside `active_clip_guid` in seconds.
    pub active_time_secs: f32,
    /// Duration of `active_clip_guid`.
    pub active_duration_secs: f32,
    /// Loop policy of `active_clip_guid`.
    pub active_looping: bool,
    /// Cooldown accumulator until the next database query.
    pub search_timer_secs: f32,
    /// Latest observed character-local tracked bone positions & finite-diff velocities.
    pub observed_bones: [MotionBoneFeature; FEATURE_BONE_COUNT],
    has_prev_bones: bool,
    prev_bone_pos: [Vec3; FEATURE_BONE_COUNT],
    local_mats_scratch: Vec<Mat4>,
    globals_scratch: Vec<Mat4>,
    flags_scratch: Vec<bool>,
}

impl MotionMatcherState {
    /// Advances playback time, periodically queries `db` using `query` enriched with observed
    /// skeleton bone features, and returns an optional inert duration when a jump occurred.
    pub fn step(
        &mut self,
        db: &PoseDatabase,
        dt: f32,
        mut query: MotionQuery,
    ) -> Option<MotionMatchResult> {
        let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        if self.active_clip_guid.is_some() && self.active_duration_secs > 1e-5 {
            self.active_time_secs = normalize_sample_time(
                self.active_duration_secs,
                self.active_looping,
                self.active_time_secs + safe_dt,
            );
        }
        self.search_timer_secs -= safe_dt;

        let needs_initial = self.active_clip_guid.is_none();
        let interval = db.config().weights.search_interval_secs.max(0.0);
        if needs_initial || self.search_timer_secs <= 0.0 || interval <= 1e-6 {
            self.search_timer_secs = interval;
            query.active_clip_guid = self.active_clip_guid;
            query.active_time_secs = self.active_time_secs;
            if self.has_prev_bones {
                query.current_bones = self.observed_bones;
            }
            if let Some(res) = db.search(&query) {
                if res.switched || needs_initial {
                    self.active_clip_guid = Some(res.clip_guid);
                    self.active_time_secs = res.time_secs;
                    self.active_duration_secs = res.clip_duration;
                    self.active_looping = res.looping;
                }
                return Some(res);
            }
        }

        let guid = self.active_clip_guid?;
        Some(MotionMatchResult {
            clip_guid: guid,
            time_secs: self.active_time_secs,
            clip_duration: self.active_duration_secs,
            looping: self.active_looping,
            cost: 0.0,
            switched: false,
            inertial_duration_secs: 0.0,
        })
    }

    /// Updates character-local tracked bone positions & velocities from the freshly sampled pose.
    pub fn observe_pose(
        &mut self,
        skeleton: &Skeleton,
        pose: &PoseBuffer,
        feature_joints: &[Option<usize>; FEATURE_BONE_COUNT],
        dt: f32,
    ) {
        let count = skeleton.len().min(pose.joints.len());
        if count == 0 {
            return;
        }
        self.local_mats_scratch.resize(count, Mat4::IDENTITY);
        for (i, j) in pose.joints.iter().take(count).enumerate() {
            self.local_mats_scratch[i] = j.to_mat4();
        }
        skeleton.evaluate_global_transforms_into(
            &self.local_mats_scratch[..count],
            &mut self.globals_scratch,
            &mut self.flags_scratch,
        );

        let inv_dt = if dt.is_finite() && dt > 1e-5 {
            1.0 / dt
        } else {
            0.0
        };
        for ((joint_idx, prev_pos), observed) in feature_joints
            .iter()
            .zip(self.prev_bone_pos.iter_mut())
            .zip(self.observed_bones.iter_mut())
            .take(FEATURE_BONE_COUNT)
        {
            let pos = (*joint_idx)
                .filter(|&ji| ji < self.globals_scratch.len())
                .map_or(Vec3::ZERO, |ji| self.globals_scratch[ji].w_axis.truncate());
            let vel = if self.has_prev_bones && inv_dt > 0.0 {
                (pos - *prev_pos) * inv_dt
            } else {
                Vec3::ZERO
            };
            *prev_pos = pos;
            *observed = MotionBoneFeature {
                pos: if pos.is_finite() { pos } else { Vec3::ZERO },
                vel: if vel.is_finite() { vel } else { Vec3::ZERO },
            };
        }
        self.has_prev_bones = true;
    }
}

fn sanitize_pos(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 0.0 {
        v
    } else {
        fallback
    }
}

fn extract_local_trajectory(
    clip: &AnimationClipAsset,
    t: f32,
    horizons: [f32; TRAJECTORY_POINT_COUNT],
) -> [TrajectorySamplePoint; TRAJECTORY_POINT_COUNT] {
    let (base_pos, base_rot) = sample_root_motion_track(clip, t);
    let inv_rot = safe_normalize_quat(base_rot).conjugate();
    let mut out = [TrajectorySamplePoint::default(); TRAJECTORY_POINT_COUNT];

    for (idx, &h_raw) in horizons.iter().enumerate() {
        let h = if h_raw.is_finite() && h_raw >= 0.0 {
            h_raw
        } else {
            0.0
        };
        let (future_pos, future_rot) = sample_root_motion_unwrapped(clip, t, h);
        let rel_pos = inv_rot * (future_pos - base_pos);
        let rel_fwd =
            (inv_rot * (safe_normalize_quat(future_rot) * Vec3::Z)) * Vec3::new(1.0, 0.0, 1.0);
        let dir_xz = if rel_fwd.length_squared() > 1e-6 {
            let n = rel_fwd.normalize();
            [n.x, n.z]
        } else {
            [0.0, 1.0]
        };
        out[idx] = TrajectorySamplePoint {
            offset_xz: [
                if rel_pos.x.is_finite() {
                    rel_pos.x
                } else {
                    0.0
                },
                if rel_pos.z.is_finite() {
                    rel_pos.z
                } else {
                    0.0
                },
            ],
            facing_xz: dir_xz,
        };
    }
    out
}

fn sample_root_motion_unwrapped(clip: &AnimationClipAsset, base_t: f32, dt: f32) -> (Vec3, Quat) {
    let dur = clip.duration_secs.max(1e-4);
    let target = base_t + dt;
    if !clip.looping || target <= dur {
        return sample_root_motion_track(clip, target);
    }
    // Preserve multi-cycle loop displacement cleanly for long lookahead horizons.
    let cycles = (target / dur).floor();
    let rem = target - cycles * dur;
    let (end_p, end_r) = sample_root_motion_track(clip, dur);
    let (start_p, start_r) = sample_root_motion_track(clip, 0.0);
    let (rem_p, rem_r) = sample_root_motion_track(clip, rem);
    let cycle_dp = end_p - start_p;
    let cycle_dr = safe_normalize_quat(end_r) * safe_normalize_quat(start_r).conjugate();
    let mut acc_rot = Quat::IDENTITY;
    for _ in 0..(cycles as usize).min(4) {
        acc_rot = (acc_rot * cycle_dr).normalize();
    }
    (
        cycle_dp * cycles + acc_rot * rem_p,
        safe_normalize_quat(acc_rot * rem_r),
    )
}

struct BoneFdScratch<'a> {
    local_mats: &'a mut Vec<Mat4>,
    globals_now: &'a mut Vec<Mat4>,
    globals_next: &'a mut Vec<Mat4>,
    eval_flags: &'a mut Vec<bool>,
}

fn compute_bone_features_fd(
    skeleton: &Skeleton,
    feature_joints: &[Option<usize>; FEATURE_BONE_COUNT],
    joints_now: &[crate::sampler::SampledJointPose],
    joints_next: &[crate::sampler::SampledJointPose],
    dt: f32,
    scratch: &mut BoneFdScratch<'_>,
) -> [MotionBoneFeature; FEATURE_BONE_COUNT] {
    let mut out = [MotionBoneFeature::default(); FEATURE_BONE_COUNT];
    let count = skeleton.len().min(joints_now.len()).min(joints_next.len());
    if count == 0 {
        return out;
    }

    scratch.local_mats.resize(count, Mat4::IDENTITY);
    for (i, jp) in joints_now.iter().take(count).enumerate() {
        scratch.local_mats[i] = jp.to_mat4();
    }
    skeleton.evaluate_global_transforms_into(
        &scratch.local_mats[..count],
        scratch.globals_now,
        scratch.eval_flags,
    );

    for (i, jp) in joints_next.iter().take(count).enumerate() {
        scratch.local_mats[i] = jp.to_mat4();
    }
    skeleton.evaluate_global_transforms_into(
        &scratch.local_mats[..count],
        scratch.globals_next,
        scratch.eval_flags,
    );

    let inv_dt = if dt > 1e-6 { 1.0 / dt } else { 0.0 };
    for (slot, joint_opt) in feature_joints.iter().enumerate() {
        let Some(ji) = *joint_opt else {
            continue;
        };
        if ji >= count {
            continue;
        }
        let p0 = scratch.globals_now[ji].w_axis.truncate();
        let p1 = scratch.globals_next[ji].w_axis.truncate();
        let vel = (p1 - p0) * inv_dt;
        out[slot] = MotionBoneFeature {
            pos: if p0.is_finite() { p0 } else { Vec3::ZERO },
            vel: if vel.is_finite() { vel } else { Vec3::ZERO },
        };
    }
    out
}

fn compute_normalization(entries: &[MotionDatabaseEntry]) -> FeatureNormalization {
    if entries.is_empty() {
        return FeatureNormalization::default();
    }
    let mut acc_tp = 0.0f32;
    let mut acc_td = 0.0f32;
    let mut acc_bp = 0.0f32;
    let mut acc_bv = 0.0f32;
    let inv_n = 1.0 / (entries.len() as f32);

    for e in entries {
        for tp in &e.features.trajectory {
            acc_tp += tp.offset_xz[0] * tp.offset_xz[0] + tp.offset_xz[1] * tp.offset_xz[1];
            acc_td += tp.facing_xz[0] * tp.facing_xz[0] + tp.facing_xz[1] * tp.facing_xz[1];
        }
        for bf in &e.features.bones {
            acc_bp += bf.pos.length_squared();
            acc_bv += bf.vel.length_squared();
        }
    }

    let rms_inv = |acc: f32, mult: f32| -> f32 {
        let var = (acc * inv_n / mult).max(0.0);
        let std_dev = var.sqrt();
        if std_dev > 1e-2 { 1.0 / std_dev } else { 1.0 }
    };

    FeatureNormalization {
        inv_traj_pos: rms_inv(acc_tp, TRAJECTORY_POINT_COUNT as f32),
        inv_traj_dir: rms_inv(acc_td, TRAJECTORY_POINT_COUNT as f32),
        inv_bone_pos: rms_inv(acc_bp, FEATURE_BONE_COUNT as f32),
        inv_bone_vel: rms_inv(acc_bv, FEATURE_BONE_COUNT as f32),
    }
}

fn score_entry(
    entry: &MotionDatabaseEntry,
    query: &MotionQuery,
    weights: &MotionMatchingWeights,
    norm: &FeatureNormalization,
    bone_scale: f32,
) -> f32 {
    let mut traj_pos_err = 0.0f32;
    let mut traj_dir_err = 0.0f32;
    for i in 0..TRAJECTORY_POINT_COUNT {
        let a = entry.features.trajectory[i];
        let b = query.desired_trajectory[i];
        let dx = a.offset_xz[0] - b.offset_xz[0];
        let dz = a.offset_xz[1] - b.offset_xz[1];
        traj_pos_err += (dx * dx + dz * dz) * norm.inv_traj_pos;

        let fx = a.facing_xz[0] - b.facing_xz[0];
        let fz = a.facing_xz[1] - b.facing_xz[1];
        traj_dir_err += (fx * fx + fz * fz) * norm.inv_traj_dir;
    }

    let mut bone_pos_err = 0.0f32;
    let mut bone_vel_err = 0.0f32;
    if bone_scale > 1e-6 {
        for i in 0..FEATURE_BONE_COUNT {
            let a = entry.features.bones[i];
            let b = query.current_bones[i];
            bone_pos_err += a.pos.distance_squared(b.pos) * norm.inv_bone_pos;
            bone_vel_err += a.vel.distance_squared(b.vel) * norm.inv_bone_vel;
        }
    }

    let cost = weights.trajectory_pos.max(0.0) * traj_pos_err
        + weights.trajectory_dir.max(0.0) * traj_dir_err
        + bone_scale
            * (weights.bone_pos.max(0.0) * bone_pos_err + weights.bone_vel.max(0.0) * bone_vel_err);
    if cost.is_finite() {
        cost
    } else {
        f32::INFINITY
    }
}
