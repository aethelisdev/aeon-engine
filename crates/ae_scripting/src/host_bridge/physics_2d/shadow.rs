// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted-`Vec` per-lane 2D physics write-through shadow overlay.
//!
//! Each script lane (`(entity_bits, attachment_id)`) maintains its own isolated [`Physics2DWriteShadow`]
//! across callbacks within a single frame (`1-Thread == N-Thread` lane isolation) and resets only
//! upon tick flush + cache refresh, snapshot restore, despawn, or mode transitions.

use super::commands::Physics2DScriptCommand;
use super::types::{DynamicJointKind2D, Physics2DBodySnapshot};

pub(super) fn sorted_get<K: Ord, V: Copy>(entries: &[(K, V)], key: &K) -> Option<V> {
    entries
        .binary_search_by(|(k, _)| k.cmp(key))
        .ok()
        .map(|idx| entries[idx].1)
}

pub(super) fn sorted_get_ref<'a, K: Ord, V>(entries: &'a [(K, V)], key: &K) -> Option<&'a V> {
    entries
        .binary_search_by(|(k, _)| k.cmp(key))
        .ok()
        .map(|idx| &entries[idx].1)
}

pub(super) fn sorted_upsert<K: Ord, V>(entries: &mut Vec<(K, V)>, key: K, value: V) {
    match entries.binary_search_by(|(k, _)| k.cmp(&key)) {
        Ok(idx) => entries[idx].1 = value,
        Err(idx) => entries.insert(idx, (key, value)),
    }
}

pub(super) fn sorted_entry_or_default<K: Ord, V: Default>(
    entries: &mut Vec<(K, V)>,
    key: K,
) -> &mut V {
    match entries.binary_search_by(|(k, _)| k.cmp(&key)) {
        Ok(idx) => &mut entries[idx].1,
        Err(idx) => {
            entries.insert(idx, (key, V::default()));
            &mut entries[idx].1
        }
    }
}

pub(super) fn sorted_remove<K: Ord, V>(entries: &mut Vec<(K, V)>, key: &K) {
    if let Ok(idx) = entries.binary_search_by(|(k, _)| k.cmp(key)) {
        entries.remove(idx);
    }
}

/// Partial intra-tick write-through shadow overrides for one entity within a single script lane.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Physics2DBodyShadow {
    /// Overridden planar world position `[x, y]`.
    pub position: Option<[f32; 2]>,
    /// Overridden planar angle in radians.
    pub angle_rad: Option<f32>,
    /// Overridden linear velocity `[vx, vy]`.
    pub linear_velocity: Option<[f32; 2]>,
    /// Overridden angular velocity in radians/sec.
    pub angular_velocity: Option<f32>,
    /// Overridden sleep flag (`Sleep2D -> true`, writes/wakes `-> false`).
    pub is_sleeping: Option<bool>,
    /// Overridden `simulated` toggle.
    pub simulated: Option<bool>,
    /// Overridden `Joint2D::Target` anchor coordinate.
    pub target_joint_anchor: Option<[f32; 2]>,
}

impl Physics2DBodyShadow {
    /// Merges shadowed fields onto a base [`Physics2DBodySnapshot`].
    #[must_use]
    pub fn merge_into(&self, mut snap: Physics2DBodySnapshot) -> Physics2DBodySnapshot {
        if let Some(pos) = self.position {
            snap.position = pos;
        }
        if let Some(angle) = self.angle_rad {
            snap.angle_rad = angle;
        }
        if let Some(vel) = self.linear_velocity {
            snap.linear_velocity = vel;
        }
        if let Some(ang) = self.angular_velocity {
            snap.angular_velocity = ang;
        }
        if let Some(sleeping) = self.is_sleeping {
            snap.is_sleeping = sleeping;
        }
        if let Some(sim) = self.simulated {
            snap.simulated = sim;
        }
        if let Some(anchor) = self.target_joint_anchor {
            snap.target_joint_anchor = Some(anchor);
        }
        snap
    }
}

type DynamicJointKey = (u64, u64);
type DynamicTargetAnchor = Option<[f32; 2]>;

/// Capacity-retaining sorted-`Vec` write-through shadow overlay isolated per script lane.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Physics2DWriteShadow {
    by_entity: Vec<(u64, Physics2DBodyShadow)>,
    collider_enabled: Vec<(u64, bool)>,
    attached_joints: Vec<(DynamicJointKey, DynamicTargetAnchor)>,
    detached_joints: Vec<(DynamicJointKey, ())>,
    next_dynamic_joint_seq: u32,
}

impl Physics2DWriteShadow {
    /// Clears all per-tick overrides and resets `next_dynamic_joint_seq = 0`, preserving `Vec` capacity.
    pub fn clear(&mut self) {
        self.by_entity.clear();
        self.collider_enabled.clear();
        self.attached_joints.clear();
        self.detached_joints.clear();
        self.next_dynamic_joint_seq = 0;
    }

    /// Returns `true` when zero shadow mutations were recorded in the active tick.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_entity.is_empty()
            && self.collider_enabled.is_empty()
            && self.attached_joints.is_empty()
            && self.detached_joints.is_empty()
    }

    /// Updates write-through shadow fields corresponding to `cmd`.
    pub fn record_command(&mut self, cmd: &Physics2DScriptCommand) {
        match *cmd {
            Physics2DScriptCommand::SetVelocity2D {
                entity_bits,
                linear,
                angular,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                entry.linear_velocity = Some(linear);
                entry.angular_velocity = Some(angular);
                if linear[0] != 0.0 || linear[1] != 0.0 || angular != 0.0 {
                    entry.is_sleeping = Some(false);
                }
            }
            Physics2DScriptCommand::MovePosition2D {
                entity_bits,
                position,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                entry.position = Some(position);
                entry.is_sleeping = Some(false);
            }
            Physics2DScriptCommand::MoveRotation2D {
                entity_bits,
                angle_rad,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                entry.angle_rad = Some(angle_rad);
                entry.is_sleeping = Some(false);
            }
            Physics2DScriptCommand::MovePose2D {
                entity_bits,
                position,
                angle_rad,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                entry.position = Some(position);
                entry.angle_rad = Some(angle_rad);
                entry.is_sleeping = Some(false);
            }
            Physics2DScriptCommand::SetTargetJoint2D {
                entity_bits,
                slot_token,
                target,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                entry.target_joint_anchor = Some(target);
                entry.is_sleeping = Some(false);
                if slot_token != 0 {
                    sorted_upsert(
                        &mut self.attached_joints,
                        (entity_bits, slot_token),
                        Some(target),
                    );
                }
            }
            Physics2DScriptCommand::Sleep2D { entity_bits } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                entry.is_sleeping = Some(true);
                entry.linear_velocity = Some([0.0, 0.0]);
                entry.angular_velocity = Some(0.0);
            }
            Physics2DScriptCommand::WakeUp2D { entity_bits }
            | Physics2DScriptCommand::AddForce2D { entity_bits, .. }
            | Physics2DScriptCommand::AddForceAtPoint2D { entity_bits, .. }
            | Physics2DScriptCommand::ApplyImpulse2D { entity_bits, .. }
            | Physics2DScriptCommand::ApplyImpulseAtPoint2D { entity_bits, .. }
            | Physics2DScriptCommand::AddTorque2D { entity_bits, .. }
            | Physics2DScriptCommand::ApplyAngularImpulse2D { entity_bits, .. } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).is_sleeping = Some(false);
            }
            Physics2DScriptCommand::SetSimulated2D {
                entity_bits,
                simulated,
            } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).simulated =
                    Some(simulated);
            }
            Physics2DScriptCommand::BreakJoint2D { entity_bits } => {
                sorted_entry_or_default(&mut self.by_entity, entity_bits).target_joint_anchor =
                    None;
            }
            Physics2DScriptCommand::SetColliderEnabled2D {
                entity_bits,
                enabled,
            } => {
                sorted_upsert(&mut self.collider_enabled, entity_bits, enabled);
            }
            Physics2DScriptCommand::AttachDynamicJoint2D {
                owner_bits,
                target_bits,
                slot_token,
                spec,
            } => {
                sorted_entry_or_default(&mut self.by_entity, owner_bits).is_sleeping = Some(false);
                if target_bits != 0 {
                    sorted_entry_or_default(&mut self.by_entity, target_bits).is_sleeping =
                        Some(false);
                }
                let target_anchor =
                    (spec.kind == DynamicJointKind2D::Target).then_some(spec.target_point);
                if let Some(anchor) = target_anchor {
                    sorted_entry_or_default(&mut self.by_entity, owner_bits).target_joint_anchor =
                        Some(anchor);
                }
                sorted_remove(&mut self.detached_joints, &(owner_bits, slot_token));
                sorted_upsert(
                    &mut self.attached_joints,
                    (owner_bits, slot_token),
                    target_anchor,
                );
            }
            Physics2DScriptCommand::DetachDynamicJoint2D {
                owner_bits,
                slot_token,
            } => {
                sorted_entry_or_default(&mut self.by_entity, owner_bits).is_sleeping = Some(false);
                sorted_remove(&mut self.attached_joints, &(owner_bits, slot_token));
                sorted_upsert(&mut self.detached_joints, (owner_bits, slot_token), ());
            }
            Physics2DScriptCommand::SetJointMotor2D { owner_bits, .. } => {
                sorted_entry_or_default(&mut self.by_entity, owner_bits).is_sleeping = Some(false);
            }
            Physics2DScriptCommand::IgnoreCollision2D { .. }
            | Physics2DScriptCommand::SetDropThrough2D { .. }
            | Physics2DScriptCommand::MoveCharacter2D { .. }
            | Physics2DScriptCommand::StepManual2D { .. } => {}
        }
    }

    /// Returns shadow record for `entity_bits`, if any writes occurred in the active tick.
    #[must_use]
    pub fn get(&self, entity_bits: u64) -> Option<&Physics2DBodyShadow> {
        sorted_get_ref(&self.by_entity, &entity_bits)
    }

    /// Returns shadowed collider `enabled` override for `entity_bits`, if toggled this tick.
    #[must_use]
    pub fn collider_enabled(&self, entity_bits: u64) -> Option<bool> {
        sorted_get(&self.collider_enabled, &entity_bits)
    }

    /// Returns `Some(true)` if attached in this lane, `Some(false)` if detached in this lane,
    /// or `None` when untouched by this lane during the current tick.
    #[must_use]
    pub fn dynamic_joint_override(&self, owner_bits: u64, slot_token: u64) -> Option<bool> {
        let key = (owner_bits, slot_token);
        if self
            .detached_joints
            .binary_search_by(|(k, _)| k.cmp(&key))
            .is_ok()
        {
            return Some(false);
        }
        if self
            .attached_joints
            .binary_search_by(|(k, _)| k.cmp(&key))
            .is_ok()
        {
            return Some(true);
        }
        None
    }

    /// Returns the next candidate local sequence ordinal (`0..=65_535`) for this lane.
    #[must_use]
    pub const fn next_dynamic_joint_seq(&self) -> u32 {
        self.next_dynamic_joint_seq
    }

    /// Advances the lane sequence cursor cleanly past `used_seq`.
    pub const fn advance_dynamic_joint_seq(&mut self, next_seq: u32) {
        self.next_dynamic_joint_seq = next_seq;
    }
}
