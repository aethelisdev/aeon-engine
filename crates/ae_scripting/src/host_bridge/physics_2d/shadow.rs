// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Capacity-retaining sorted-`Vec` per-lane 2D physics write-through shadow overlay.
//!
//! Each script lane (`(entity_bits, attachment_id)`) maintains its own isolated [`Physics2DWriteShadow`]
//! across callbacks within a single frame (`1-Thread == N-Thread` lane isolation) and resets only
//! upon tick flush + cache refresh, snapshot restore, despawn, or mode transitions.

use super::commands::Physics2DScriptCommand;
use super::types::{DynamicJointKind2D, Physics2DBodySnapshot, Physics2DColliderSnapshot};
use crate::host_bridge::sorted_table::{
    sorted_entry_or_default, sorted_get_ref, sorted_remove, sorted_upsert,
};

/// Partial intra-tick write-through shadow overrides for one entity's rigid body within a lane.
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
    /// Overridden `gravity_scale` multiplier.
    pub gravity_scale: Option<f32>,
    /// Overridden `Joint2D::Target` anchor coordinate.
    pub target_joint_anchor: Option<[f32; 2]>,
}

/// Partial intra-tick write-through shadow overrides for one entity's collider within a lane.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Physics2DColliderShadow {
    /// Overridden `Collider2D.enabled` flag.
    pub enabled: Option<bool>,
    /// Overridden parametric full planar `[width, height]` extents.
    pub size: Option<[f32; 2]>,
    /// Overridden `Collider2D.offset` `[x, y]`.
    pub offset: Option<[f32; 2]>,
}

impl Physics2DColliderShadow {
    /// Merges shadowed collider overrides onto a base [`Physics2DColliderSnapshot`].
    #[must_use]
    pub fn merge_into(&self, mut snap: Physics2DColliderSnapshot) -> Physics2DColliderSnapshot {
        if let Some(enabled) = self.enabled {
            snap.enabled = enabled;
        }
        if let Some(size) = self.size
            && snap.size.is_some()
        {
            snap.size = Some(size);
        }
        if let Some(offset) = self.offset {
            snap.offset = offset;
        }
        snap
    }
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
        if let Some(gs) = self.gravity_scale {
            snap.gravity_scale = gs;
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
    collider_shadows: Vec<(u64, Physics2DColliderShadow)>,
    attached_joints: Vec<(DynamicJointKey, DynamicTargetAnchor)>,
    detached_joints: Vec<(DynamicJointKey, ())>,
    next_dynamic_joint_seq: u32,
}

impl Physics2DWriteShadow {
    /// Clears all per-tick overrides and resets `next_dynamic_joint_seq = 0`, preserving `Vec` capacity.
    pub fn clear(&mut self) {
        self.by_entity.clear();
        self.collider_shadows.clear();
        self.attached_joints.clear();
        self.detached_joints.clear();
        self.next_dynamic_joint_seq = 0;
    }

    /// Returns `true` when zero shadow mutations were recorded in the active tick.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_entity.is_empty()
            && self.collider_shadows.is_empty()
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
                sorted_entry_or_default(&mut self.collider_shadows, entity_bits).enabled =
                    Some(enabled);
            }
            Physics2DScriptCommand::SetColliderSize2D { entity_bits, size } => {
                sorted_entry_or_default(&mut self.collider_shadows, entity_bits).size = Some(size);
            }
            Physics2DScriptCommand::SetColliderOffset2D {
                entity_bits,
                offset,
            } => {
                sorted_entry_or_default(&mut self.collider_shadows, entity_bits).offset =
                    Some(offset);
            }
            Physics2DScriptCommand::SetGravityScale2D {
                entity_bits,
                gravity_scale,
            } => {
                let entry = sorted_entry_or_default(&mut self.by_entity, entity_bits);
                entry.gravity_scale = Some(gravity_scale);
                entry.is_sleeping = Some(false);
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
        self.collider(entity_bits).and_then(|c| c.enabled)
    }

    /// Returns shadowed collider [`Physics2DColliderShadow`] for `entity_bits`, if written this tick.
    #[must_use]
    pub fn collider(&self, entity_bits: u64) -> Option<&Physics2DColliderShadow> {
        sorted_get_ref(&self.collider_shadows, &entity_bits)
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
