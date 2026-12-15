// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! FPS-independent Step-3 root motion extraction with Step-4 fixed-timestep physics/KCC
//! consumption and named `MotionWarping` target steering.

use super::assets::AnimatorAssetStore;
use ae_animator::{
    ActiveWarpWindow, AnimatorEvalOutput, ClipSlotId, CompiledClipOverrideTable, RootMotionMode,
    WarpTargetId,
};
use ae_ecs::{Entity, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::{Animator, Position, Rotation};
use ae_transform::glam::{Quat, Vec3, Vec3Swizzles};
use std::collections::HashMap;

const MIN_WEIGHT_EPSILON: f32 = 1e-6;
const MIN_CLIP_DURATION: f32 = 0.01;
const MAX_WARP_SCALE: f32 = 4.0;

/// World-space target transform stored per entity for active `MotionWarping` windows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WarpTargetPose {
    /// World-space target position `[x, y, z]`.
    pub position: [f32; 3],
    /// Normalized world-space target orientation quaternion `[x, y, z, w]`.
    pub rotation_xyzw: [f32; 4],
}

impl Default for WarpTargetPose {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            rotation_xyzw: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

/// Per-entity dictionary of named [`WarpTargetPose`] slots bound by gameplay scripts (`Step 1`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EntityWarpTargets {
    by_name: HashMap<String, WarpTargetPose>,
}

impl EntityWarpTargets {
    /// Sets or updates a named target transform using sanitized finite values.
    pub fn set(&mut self, name: impl Into<String>, position: [f32; 3], rotation: Option<[f32; 4]>) {
        if !position.iter().all(|v| v.is_finite()) {
            return;
        }
        let rot = rotation
            .and_then(sanitize_quat_array)
            .unwrap_or([0.0, 0.0, 0.0, 1.0]);
        self.by_name.insert(
            name.into(),
            WarpTargetPose {
                position,
                rotation_xyzw: rot,
            },
        );
    }

    /// Clears a named warp target if registered.
    pub fn remove(&mut self, name: &str) {
        self.by_name.remove(name);
    }

    /// Reads an active target pose by name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<WarpTargetPose> {
        self.by_name.get(name).copied()
    }
}

/// Buffered world-space displacement & yaw delta awaiting Step-4 fixed-timestep consumption.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PendingRootMotion {
    /// World-space translation delta accumulated since the previous fixed physics step.
    pub translation: Vec3,
    /// Rotation delta quaternion accumulated since the previous fixed physics step.
    pub yaw_delta_rad: f32,
}

impl PendingRootMotion {
    /// Returns `true` when non-trivial root motion awaits Step-4 physics integration.
    #[must_use]
    pub fn has_motion(&self) -> bool {
        self.translation.length_squared() > 1e-12 || self.yaw_delta_rad.abs() > 1e-6
    }
}

/// Per-entity tracking of normalized clip playback timestamps enabling exact loop-safe deltas.
#[derive(Debug, Clone, Default)]
pub struct RootMotionEntityState {
    prev_slot_norm: Vec<(u32, ClipSlotId, f32)>,
}

/// Accumulates Step-3 extracted `RootMotionDelta` values per entity and drains them deterministically
/// during Step-4 `fixed_dt` physics / character controller integration.
#[derive(Debug, Clone, Default)]
pub struct RootMotionAccumulator {
    entity_states: HashMap<u64, RootMotionEntityState>,
    pending_deltas: HashMap<u64, PendingRootMotion>,
    warp_targets: HashMap<u64, EntityWarpTargets>,
}

impl RootMotionAccumulator {
    /// Creates an empty root-motion & motion-warping state container.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets or updates a named world-space `MotionWarping` target on `entity`.
    pub fn set_warp_target(
        &mut self,
        entity: Entity,
        target: impl Into<String>,
        position: [f32; 3],
        rotation: Option<[f32; 4]>,
    ) {
        self.warp_targets
            .entry(entity.to_bits().get())
            .or_default()
            .set(target, position, rotation);
    }

    /// Clears a named `MotionWarping` target on `entity`.
    pub fn clear_warp_target(&mut self, entity: Entity, target: &str) {
        if let Some(map) = self.warp_targets.get_mut(&entity.to_bits().get()) {
            map.remove(target);
        }
    }

    /// Reads an entity's warp targets dictionary if any exist.
    #[must_use]
    pub fn warp_targets_for(&self, entity_bits: u64) -> Option<&EntityWarpTargets> {
        self.warp_targets.get(&entity_bits)
    }

    /// Clones entity root-motion timestamp tracker for isolated Step-3 `rayon` worker extraction.
    #[must_use]
    pub fn snapshot_tracker(&self, entity_bits: u64) -> RootMotionEntityState {
        self.entity_states
            .get(&entity_bits)
            .cloned()
            .unwrap_or_default()
    }

    /// Commits a worker's updated timestamp tracker and adds extracted deltas during deterministic
    /// ascending `Entity::to_bits()` Step-3 merging.
    pub fn merge_worker_result(
        &mut self,
        entity_bits: u64,
        tracker: RootMotionEntityState,
        delta: PendingRootMotion,
    ) {
        self.entity_states.insert(entity_bits, tracker);
        if delta.has_motion() {
            let entry = self.pending_deltas.entry(entity_bits).or_default();
            entry.translation += delta.translation;
            entry.yaw_delta_rad += delta.yaw_delta_rad;
        }
    }

    /// Returns currently buffered unconsumed root motion delta for `entity`.
    #[must_use]
    pub fn pending_for(&self, entity: Entity) -> PendingRootMotion {
        self.pending_deltas
            .get(&entity.to_bits().get())
            .copied()
            .unwrap_or_default()
    }

    /// Clears all pending root motion deltas, trackers, and warp targets (mode switch reset).
    pub fn clear(&mut self) {
        self.entity_states.clear();
        self.pending_deltas.clear();
        self.warp_targets.clear();
    }

    /// Consumes accumulated `RootMotionDelta` values in Step-4 `fixed_dt` in ascending entity order,
    /// driving `CharacterController` KCC collision sliding or translating `Position`/`Rotation` cleanly.
    pub fn consume_fixed_step(
        &mut self,
        world: &mut World,
        physics_world: &mut PhysicsWorld,
        fixed_dt: f32,
    ) {
        if self.pending_deltas.is_empty() || !fixed_dt.is_finite() || fixed_dt <= 0.0 {
            self.pending_deltas.clear();
            return;
        }

        let mut ordered: Vec<(u64, PendingRootMotion)> = self.pending_deltas.drain().collect();
        ordered.sort_unstable_by_key(|(bits, _)| *bits);

        for (bits, pending) in ordered {
            if !pending.has_motion() {
                continue;
            }
            let Some(entity) = Entity::from_bits(bits) else {
                continue;
            };
            if !world.contains(entity) {
                continue;
            }
            let apply_root = world
                .inspect::<Animator, _>(entity, |anim| anim.apply_root_motion)
                .unwrap_or(false);
            if !apply_root {
                continue;
            }

            if pending.yaw_delta_rad.abs() > 1e-6
                && let Ok(rot) = world.get_mut::<Rotation>(entity)
            {
                let cur = Quat::from_xyzw(rot.x, rot.y, rot.z, rot.w).normalize();
                let updated = (Quat::from_rotation_y(pending.yaw_delta_rad) * cur).normalize();
                rot.x = updated.x;
                rot.y = updated.y;
                rot.z = updated.z;
                rot.w = updated.w;
            }

            if pending.translation.length_squared() > 1e-12 {
                let moved_kcc =
                    physics_world.move_character(world, entity, pending.translation, fixed_dt);
                if !moved_kcc && let Ok(pos) = world.get_mut::<Position>(entity) {
                    pos.x += pending.translation.x;
                    pos.y += pending.translation.y;
                    pos.z += pending.translation.z;
                }
            }
        }
    }
}

/// Read-only evaluation context passed into isolated Step-3 worker root-motion extraction.
pub struct RootMotionEvalContext<'a> {
    /// Sanitized frame evaluation delta time in seconds for bounding first-frame deltas.
    pub eff_dt: f32,
    /// Entity world position captured prior to evaluation.
    pub entity_pos: Vec3,
    /// Entity world orientation quaternion captured prior to evaluation.
    pub entity_rot: Quat,
    /// Whether `Animator::apply_root_motion` is enabled for this entity.
    pub apply_root_motion: bool,
    /// Active override or default clip slot duration/asset mapping table.
    pub overrides: &'a CompiledClipOverrideTable,
    /// Immutable animator asset catalog providing registered clip motion velocities.
    pub assets: &'a AnimatorAssetStore,
    /// Optional per-entity named `MotionWarping` targets.
    pub warp_targets: Option<&'a EntityWarpTargets>,
    /// Optional controller mapping from `WarpTargetId` back to authoring target names.
    pub warp_names: Option<&'a HashMap<WarpTargetId, String>>,
}

/// Computes isolated Step-3 entity root-motion translation and yaw delta from evaluated clip
/// samples, applying controller root-motion policies and active [`ActiveWarpWindow`] steering.
#[must_use]
pub fn extract_entity_root_motion_isolated(
    ctx: &RootMotionEvalContext<'_>,
    eval_output: &AnimatorEvalOutput,
    tracker: &mut RootMotionEntityState,
) -> PendingRootMotion {
    let mut local_trans = Vec3::ZERO;
    let mut yaw_delta = 0.0f32;
    let mut next_norms: Vec<(u32, ClipSlotId, f32)> = Vec::with_capacity(eval_output.samples.len());

    let mut total_weight = 0.0f32;
    for sample in &eval_output.samples {
        if !sample.weight.is_finite() || sample.weight <= MIN_WEIGHT_EPSILON {
            continue;
        }
        let slot_key = sample.slot_id.map_or(u32::MAX, |s| s.0);
        let prev_opt = find_prev_norm(&tracker.prev_slot_norm, slot_key, sample.clip_slot);
        next_norms.push((slot_key, sample.clip_slot, sample.normalized_time));

        if !ctx.apply_root_motion || sample_bakes_all_motion(sample.root_motion_mode) {
            continue;
        }

        let Some(slot_idx) = sample.clip_slot.index() else {
            continue;
        };
        let duration = ctx
            .overrides
            .slot_durations
            .get(slot_idx)
            .copied()
            .filter(|d| d.is_finite() && *d >= MIN_CLIP_DURATION)
            .unwrap_or(1.0);
        let delta_norm = match prev_opt {
            Some(prev_norm) => wrapped_norm_delta(prev_norm, sample.normalized_time),
            None => {
                let max_step = if ctx.eff_dt.is_finite() && ctx.eff_dt > 0.0 {
                    (ctx.eff_dt / duration).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                if sample.normalized_time.is_finite() {
                    sample.normalized_time.clamp(0.0, max_step)
                } else {
                    0.0
                }
            }
        };
        if delta_norm <= 1e-7 {
            continue;
        }
        let clip_guid = ctx
            .overrides
            .slot_to_asset_guid
            .get(slot_idx)
            .copied()
            .unwrap_or(0);
        let Some(clip_motion) = ctx.assets.root_motion_for_clip(clip_guid) else {
            continue;
        };

        let sample_dt = delta_norm * duration;
        let w = sample.weight;
        total_weight += w;
        if !sample.root_motion_mode.bake_position_xz {
            let mirror_sign = if sample.mirror { -1.0 } else { 1.0 };
            local_trans.x += clip_motion.linear_velocity_mps[0] * mirror_sign * sample_dt * w;
            local_trans.z += clip_motion.linear_velocity_mps[2] * sample_dt * w;
        }
        if !sample.root_motion_mode.bake_position_y {
            local_trans.y += clip_motion.linear_velocity_mps[1] * sample_dt * w;
        }
        if !sample.root_motion_mode.bake_rotation_y {
            let mirror_sign = if sample.mirror { -1.0 } else { 1.0 };
            yaw_delta += clip_motion.yaw_rate_rps * mirror_sign * sample_dt * w;
        }
    }

    tracker.prev_slot_norm = next_norms;

    if !ctx.apply_root_motion || total_weight <= MIN_WEIGHT_EPSILON {
        return PendingRootMotion::default();
    }

    // Normalize across multi-clip blends whose weights exceed 1.0 so speed doesn't amplify.
    if total_weight > 1.0 {
        local_trans /= total_weight;
        yaw_delta /= total_weight;
    }

    let mut world_trans = ctx.entity_rot * local_trans;
    if let (Some(targets), Some(names)) = (ctx.warp_targets, ctx.warp_names) {
        (world_trans, yaw_delta) = apply_active_warp_windows(
            ctx.entity_pos,
            ctx.entity_rot,
            world_trans,
            yaw_delta,
            &eval_output.warp_windows,
            targets,
            names,
        );
    }

    PendingRootMotion {
        translation: world_trans,
        yaw_delta_rad: yaw_delta,
    }
}

fn find_prev_norm(list: &[(u32, ClipSlotId, f32)], slot_key: u32, clip: ClipSlotId) -> Option<f32> {
    list.iter()
        .find(|(k, c, _)| *k == slot_key && *c == clip)
        .map(|(_, _, n)| *n)
}

fn wrapped_norm_delta(prev_norm: f32, cur_norm: f32) -> f32 {
    if !prev_norm.is_finite() || !cur_norm.is_finite() {
        return 0.0;
    }
    if cur_norm >= prev_norm {
        (cur_norm - prev_norm).clamp(0.0, 1.0)
    } else {
        ((1.0 - prev_norm) + cur_norm).clamp(0.0, 1.0)
    }
}

const fn sample_bakes_all_motion(mode: RootMotionMode) -> bool {
    mode.bake_position_xz && mode.bake_position_y && mode.bake_rotation_y
}

fn apply_active_warp_windows(
    entity_pos: Vec3,
    entity_rot: Quat,
    mut world_trans: Vec3,
    mut yaw_delta: f32,
    windows: &[ActiveWarpWindow],
    targets: &EntityWarpTargets,
    warp_names: &HashMap<WarpTargetId, String>,
) -> (Vec3, f32) {
    let Some(win) = windows.first() else {
        return (world_trans, yaw_delta);
    };
    let Some(target_name) = warp_names.get(&win.target_id) else {
        return (world_trans, yaw_delta);
    };
    let Some(target_pose) = targets.get(target_name) else {
        return (world_trans, yaw_delta);
    };

    let span = (win.end_norm - win.start_norm).max(1e-4);
    let progress = ((win.cur_norm - win.start_norm) / span).clamp(0.0, 1.0);
    let step_len = world_trans.length();

    if win.warp_translation && step_len > 1e-6 {
        let target_pos = Vec3::from_array(target_pose.position);
        let to_target = target_pos - entity_pos;
        let remaining_dist = to_target.length();
        let remaining_frac = (1.0 - progress).max(0.05);
        if remaining_dist > 1e-4 {
            let scaled_step = (step_len / remaining_frac)
                .clamp(0.0, step_len * MAX_WARP_SCALE)
                .min(remaining_dist);
            world_trans = to_target.normalize() * scaled_step;
        } else {
            world_trans = Vec3::ZERO;
        }
    }

    if win.warp_rotation {
        let target_q = Quat::from_xyzw(
            target_pose.rotation_xyzw[0],
            target_pose.rotation_xyzw[1],
            target_pose.rotation_xyzw[2],
            target_pose.rotation_xyzw[3],
        )
        .normalize();
        let cur_fwd = entity_rot * Vec3::Z;
        let dst_fwd = target_q * Vec3::Z;
        let angle = cur_fwd.xz().angle_to(dst_fwd.xz());
        if angle.is_finite() {
            let weight = (progress + 0.15).clamp(0.0, 1.0);
            yaw_delta = angle * weight;
        }
    }

    (world_trans, yaw_delta)
}

fn sanitize_quat_array(q: [f32; 4]) -> Option<[f32; 4]> {
    if !q.iter().all(|v| v.is_finite()) {
        return None;
    }
    let len_sq = q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3];
    if len_sq <= 1e-8 {
        return None;
    }
    let inv = len_sq.sqrt().recip();
    Some([q[0] * inv, q[1] * inv, q[2] * inv, q[3] * inv])
}
