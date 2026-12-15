// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bitwise visual pose tracking and deterministic `libm`-backed pose interpolation for teleport safety.

use std::collections::BTreeMap;

use ae_plugin_api::InterpolationMode2D;
use glam::Vec2;
use rapier2d::prelude::Pose;
use serde::{Deserialize, Serialize};

use crate::determinism::{atan2_f32, sincos_f32};

/// Exact IEEE-754 bit pattern of a 2D world pose `(x, y, angle_rad)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pose2Bits {
    /// IEEE-754 bits of world X translation.
    pub x_bits: u32,
    /// IEEE-754 bits of world Y translation.
    pub y_bits: u32,
    /// IEEE-754 bits of planar rotation around Z (radians).
    pub angle_bits: u32,
}

impl Pose2Bits {
    /// Captures the canonical finite bit representation of `(pos, angle_rad)`.
    #[must_use]
    pub fn from_pose(pos: Vec2, angle_rad: f32) -> Self {
        Self {
            x_bits: pos.x.to_bits(),
            y_bits: pos.y.to_bits(),
            angle_bits: normalize_angle_rad(angle_rad).to_bits(),
        }
    }

    /// Returns `true` when both position and canonical planar angle match bit-for-bit.
    #[must_use]
    pub fn matches(&self, pos: Vec2, angle_rad: f32) -> bool {
        let candidate = Self::from_pose(pos, angle_rad);
        *self == candidate
    }
}

/// Previous and current fixed-step physics poses for a single rigid body.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct InterpBodyPose2D {
    /// Pose at the start of the most recent fixed step.
    pub prev_pos: Vec2,
    /// Planar Z rotation (radians) at the start of the most recent fixed step.
    pub prev_angle: f32,
    /// Pose at the end of the most recent fixed step.
    pub curr_pos: Vec2,
    /// Planar Z rotation (radians) at the end of the most recent fixed step.
    pub curr_angle: f32,
}

impl InterpBodyPose2D {
    /// Creates a stationary pair with `prev == curr` (used on spawn or teleport).
    #[must_use]
    pub fn stationary(pos: Vec2, angle: f32) -> Self {
        let norm = normalize_angle_rad(angle);
        Self {
            prev_pos: pos,
            prev_angle: norm,
            curr_pos: pos,
            curr_angle: norm,
        }
    }

    /// Constructs from a Rapier `Pose` with `prev == curr`.
    #[must_use]
    pub fn from_rapier_pose(pose: &Pose) -> Self {
        let angle = pose.rotation.angle();
        Self::stationary(pose.translation, angle)
    }

    /// Evaluates the visual `(pos, angle)` according to `mode`, fractional `alpha`, and velocity extrapolation.
    #[must_use]
    pub fn sample_visual(
        &self,
        mode: InterpolationMode2D,
        alpha: f32,
        linvel: Vec2,
        angvel: f32,
        extrapolate_dt: f32,
    ) -> (Vec2, f32) {
        let a = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        match mode {
            InterpolationMode2D::None => (self.curr_pos, self.curr_angle),
            InterpolationMode2D::Interpolate => {
                let pos = self.prev_pos + (self.curr_pos - self.prev_pos) * a;
                let delta = shortest_angle_delta(self.prev_angle, self.curr_angle);
                (pos, normalize_angle_rad(self.prev_angle + delta * a))
            }
            InterpolationMode2D::Extrapolate => {
                let rem = if extrapolate_dt.is_finite() {
                    extrapolate_dt.max(0.0)
                } else {
                    0.0
                };
                let pos = self.curr_pos + linvel * rem;
                let angle = normalize_angle_rad(self.curr_angle + angvel * rem);
                (pos, angle)
            }
        }
    }
}

/// Normalizes `angle_rad` onto `(-pi, pi]` deterministically using `libm`.
#[must_use]
pub fn normalize_angle_rad(angle_rad: f32) -> f32 {
    if !angle_rad.is_finite() {
        return 0.0;
    }
    let (s, c) = sincos_f32(angle_rad);
    let wrapped = atan2_f32(s, c);
    if wrapped == -0.0 { 0.0 } else { wrapped }
}

/// Computes the signed shortest angular delta from `from_rad` to `to_rad` using `libm`.
#[must_use]
pub fn shortest_angle_delta(from_rad: f32, to_rad: f32) -> f32 {
    let (s, c) = sincos_f32(to_rad - from_rad);
    atan2_f32(s, c)
}

/// Tracks bitwise visual poses across rigid bodies and descendant entities to separate
/// interpolation/parent motion from true external teleports.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VisualPoseTracker2D {
    /// Last ECS world pose written by physics for each entity (`entity.to_bits().get()`).
    pub last_written_visual_pose: BTreeMap<u64, Pose2Bits>,
    /// Previous and current fixed-step poses keyed by `entity_bits`.
    pub interp_poses: BTreeMap<u64, InterpBodyPose2D>,
    /// Last ECS velocity written by physics to detect external `Velocity2D` edits bitwise.
    pub last_written_velocity: BTreeMap<u64, [u32; 3]>,
}

impl VisualPoseTracker2D {
    /// Records `last_written_visual_pose` for `entity_bits` from world `(pos, angle)`.
    pub fn record_visual_pose(&mut self, entity_bits: u64, pos: Vec2, angle: f32) {
        self.last_written_visual_pose
            .insert(entity_bits, Pose2Bits::from_pose(pos, angle));
    }

    /// Resets both visual history and `prev == curr` interpolation poses on teleport.
    pub fn reset_on_teleport(&mut self, entity_bits: u64, pos: Vec2, angle: f32) {
        self.record_visual_pose(entity_bits, pos, angle);
        self.interp_poses
            .insert(entity_bits, InterpBodyPose2D::stationary(pos, angle));
    }

    /// Returns `true` when an existing entity's world pose differs bitwise from physics' last write.
    #[must_use]
    pub fn is_external_teleport(&self, entity_bits: u64, pos: Vec2, angle: f32) -> bool {
        match self.last_written_visual_pose.get(&entity_bits) {
            Some(prev_bits) => !prev_bits.matches(pos, angle),
            None => false,
        }
    }

    /// Records the last physics-written `Velocity2D` bit pattern for `entity_bits`.
    pub fn record_velocity(&mut self, entity_bits: u64, linear: Vec2, angular: f32) {
        self.last_written_velocity.insert(
            entity_bits,
            [linear.x.to_bits(), linear.y.to_bits(), angular.to_bits()],
        );
    }

    /// Returns `true` when an existing entity's `Velocity2D` changed externally.
    #[must_use]
    pub fn is_external_velocity_edit(&self, entity_bits: u64, linear: Vec2, angular: f32) -> bool {
        let bits = [linear.x.to_bits(), linear.y.to_bits(), angular.to_bits()];
        match self.last_written_velocity.get(&entity_bits) {
            Some(&prev) => prev != bits,
            None => true,
        }
    }

    /// Purges all tracking entries associated with a despawned or unlinked entity.
    pub fn remove_entity(&mut self, entity_bits: u64) {
        self.last_written_visual_pose.remove(&entity_bits);
        self.last_written_velocity.remove(&entity_bits);
        self.interp_poses.remove(&entity_bits);
    }

    /// Clears all visual and interpolation state.
    pub fn clear(&mut self) {
        self.last_written_visual_pose.clear();
        self.interp_poses.clear();
        self.last_written_velocity.clear();
    }
}
