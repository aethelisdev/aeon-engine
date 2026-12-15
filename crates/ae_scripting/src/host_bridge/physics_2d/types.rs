// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure-Rust POD read snapshots, write-through shadow state, spatial query traits, and FIFO
//! [`ExtensionCommand`] packets connecting scripting runtimes to `ae-2d-physics` via `ExtensionReadRegistry`.

use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};
use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

/// Closest or swept spatial query hit returned synchronously to scripting runtimes in `Mode2D`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Physics2DRayHit {
    /// Hit collider entity packed 64-bit bits (`0` when invalid).
    pub collider_entity_bits: u64,
    /// Owning rigid-body entity bits when the collider belongs to a body, else `None`.
    pub body_entity_bits: Option<u64>,
    /// World-space surface contact point `[x, y]`.
    pub point: [f32; 2],
    /// World-space outward contact normal `[x, y]`.
    pub normal: [f32; 2],
    /// Distance or time-of-impact along the ray/sweep direction.
    pub distance: f32,
    /// Normalized fraction `[0.0, 1.0]` along maximum sweep distance.
    pub fraction: f32,
    /// Query shape centroid `[x, y]` at contact time.
    pub centroid: [f32; 2],
}

/// Collider overlap hit returned synchronously to scripting runtimes in `Mode2D`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Physics2DOverlapHit {
    /// Overlapping collider entity packed 64-bit bits.
    pub collider_entity_bits: u64,
    /// Owning rigid-body entity bits when attached to a rigid body.
    pub body_entity_bits: Option<u64>,
    /// `true` when the overlapping collider is configured as a sensor trigger.
    pub is_sensor: bool,
}

/// Scripting-safe 2D spatial query filter matching `ae-2d-physics` [`ContactFilter2D`] semantics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Physics2DQueryFilter {
    /// 32-bit layer bitmask matched against collider layers (`1 << layer`).
    pub layer_mask: u32,
    /// Optional override for trigger/sensor inclusion (`None` defers to project `Physics2DSettings`).
    pub use_triggers: Option<bool>,
    /// Optional override for start-in-collider hits (`None` defers to `Physics2DSettings`).
    pub start_in_colliders: Option<bool>,
    /// Optional collider entity excluded from query hits.
    pub exclude_entity_bits: Option<u64>,
    /// Optional rigid-body entity whose colliders are excluded from query hits.
    pub exclude_body_bits: Option<u64>,
    /// Includes colliders owned by dynamic rigid bodies when `true`.
    pub include_dynamic: bool,
    /// Includes colliders owned by kinematic rigid bodies when `true`.
    pub include_kinematic: bool,
    /// Includes fixed bodies and body-less static colliders when `true`.
    pub include_fixed: bool,
}

impl Default for Physics2DQueryFilter {
    fn default() -> Self {
        Self {
            layer_mask: u32::MAX,
            use_triggers: None,
            start_in_colliders: None,
            exclude_entity_bits: None,
            exclude_body_bits: None,
            include_dynamic: true,
            include_kinematic: true,
            include_fixed: true,
        }
    }
}

/// Thread-safe (`Sync`) spatial query adapter registered inside [`Physics2DReadCache`] while scripts run.
///
/// Keeps `ae_scripting` strictly decoupled from `rapier2d` and `ae-2d-physics` feature flags.
pub trait Physics2DQueryBackend: Send + Sync {
    /// Casts a 2D ray from `origin` along `direction` up to `max_distance`.
    fn raycast_2d(
        &self,
        origin: [f32; 2],
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit>;

    /// Casts a line segment between `start` and `end`.
    fn linecast_2d(
        &self,
        start: [f32; 2],
        end: [f32; 2],
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit>;

    /// Linearly sweeps a circle of `radius` from `origin` along `direction * max_distance`.
    fn circle_cast_2d(
        &self,
        origin: [f32; 2],
        radius: f32,
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit>;

    /// Linearly sweeps an oriented box from `origin` (`angle_rad`) along `direction * max_distance`.
    fn box_cast_2d(
        &self,
        origin: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit>;

    /// Returns all colliders intersecting `point` sorted deterministically by entity.
    fn overlap_point_2d(
        &self,
        point: [f32; 2],
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit>;

    /// Returns all colliders intersecting a circle `(center, radius)` sorted deterministically.
    fn overlap_circle_2d(
        &self,
        center: [f32; 2],
        radius: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit>;

    /// Returns all colliders intersecting an oriented box `(center, half_extents, angle_rad)`.
    fn overlap_box_2d(
        &self,
        center: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit>;

    /// Projects `point` onto `entity_bits`'s collider surface/interior.
    fn closest_point_2d(&self, entity_bits: u64, point: [f32; 2]) -> Option<[f32; 2]>;

    /// Computes closest surface distance between two collider entities.
    fn distance_2d(&self, entity_a_bits: u64, entity_b_bits: u64) -> Option<f32>;

    /// Returns `true` when two collider entities currently share an active contact or sensor overlap.
    fn is_touching_2d(&self, entity_a_bits: u64, entity_b_bits: u64) -> bool;
}

/// Authoritative per-entity 2D physics snapshot published into [`Physics2DReadCache`] before ticks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics2DBodySnapshot {
    /// Authoritative simulation XY pose (`curr_isometry` in physics world).
    pub position: [f32; 2],
    /// Authoritative simulation planar angle in radians.
    pub angle_rad: f32,
    /// Linear velocity `[vx, vy]` in world units/sec.
    pub linear_velocity: [f32; 2],
    /// Angular velocity around Z in radians/sec.
    pub angular_velocity: f32,
    /// `true` when the rigid body is currently asleep.
    pub is_sleeping: bool,
    /// `true` when rigid body simulation participation is enabled.
    pub simulated: bool,
    /// KCC grounded predicate (`false` if entity has no `CharacterController2D`).
    pub is_grounded: bool,
    /// KCC ceiling-blocked predicate.
    pub ceiling_blocked: bool,
    /// KCC coyote-time elapsed airborne duration (`0.0` when grounded).
    pub time_since_grounded: f32,
    /// Active `Joint2D::Target` world target anchor if attached.
    pub target_joint_anchor: Option<[f32; 2]>,
    /// Joint constraint reaction force vector `[fx, fy]` if entity owns a `Joint2D`.
    pub reaction_force: [f32; 2],
    /// Joint constraint reaction torque around Z if entity owns a `Joint2D`.
    pub reaction_torque: f32,
}

impl Default for Physics2DBodySnapshot {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0],
            angle_rad: 0.0,
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
            is_sleeping: false,
            simulated: true,
            is_grounded: false,
            ceiling_blocked: false,
            time_since_grounded: 0.0,
            target_joint_anchor: None,
            reaction_force: [0.0, 0.0],
            reaction_torque: 0.0,
        }
    }
}

/// Partial same-callback / same-frame write-through shadow overrides for one entity.
///
/// Guarantees scripts reading `get_velocity_2d`, `get_position_2d`, `get_rotation_2d`,
/// `is_sleeping_2d`, or `get_target_joint_2d` immediately observe prior queued writes within the
/// same script frame before Rapier stepping runs.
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

/// Sparse per-entity map accumulating intra-callback 2D physics write-through overrides.
///
/// Cleared cleanly once queued commands flush back into the owning simulation host.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Physics2DWriteShadow {
    by_entity: BTreeMap<u64, Physics2DBodyShadow>,
}

impl Physics2DWriteShadow {
    /// Clears all recorded overrides while retaining nothing stale across callbacks.
    pub fn clear(&mut self) {
        self.by_entity.clear();
    }

    /// Returns `true` when zero shadow mutations were recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.by_entity.is_empty()
    }

    /// Updates write-through shadow fields corresponding to `cmd`.
    pub fn record_command(&mut self, cmd: &Physics2DScriptCommand) {
        match *cmd {
            Physics2DScriptCommand::SetVelocity2D {
                entity_bits,
                linear,
                angular,
            } => {
                let entry = self.by_entity.entry(entity_bits).or_default();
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
                let entry = self.by_entity.entry(entity_bits).or_default();
                entry.position = Some(position);
                entry.is_sleeping = Some(false);
            }
            Physics2DScriptCommand::MoveRotation2D {
                entity_bits,
                angle_rad,
            } => {
                let entry = self.by_entity.entry(entity_bits).or_default();
                entry.angle_rad = Some(angle_rad);
                entry.is_sleeping = Some(false);
            }
            Physics2DScriptCommand::MovePose2D {
                entity_bits,
                position,
                angle_rad,
            } => {
                let entry = self.by_entity.entry(entity_bits).or_default();
                entry.position = Some(position);
                entry.angle_rad = Some(angle_rad);
                entry.is_sleeping = Some(false);
            }
            Physics2DScriptCommand::SetTargetJoint2D {
                entity_bits,
                target,
            } => {
                let entry = self.by_entity.entry(entity_bits).or_default();
                entry.target_joint_anchor = Some(target);
                entry.is_sleeping = Some(false);
            }
            Physics2DScriptCommand::Sleep2D { entity_bits } => {
                let entry = self.by_entity.entry(entity_bits).or_default();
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
                self.by_entity.entry(entity_bits).or_default().is_sleeping = Some(false);
            }
            Physics2DScriptCommand::SetSimulated2D {
                entity_bits,
                simulated,
            } => {
                self.by_entity.entry(entity_bits).or_default().simulated = Some(simulated);
            }
            Physics2DScriptCommand::BreakJoint2D { entity_bits } => {
                self.by_entity
                    .entry(entity_bits)
                    .or_default()
                    .target_joint_anchor = None;
            }
            Physics2DScriptCommand::IgnoreCollision2D { .. }
            | Physics2DScriptCommand::SetDropThrough2D { .. }
            | Physics2DScriptCommand::MoveCharacter2D { .. }
            | Physics2DScriptCommand::StepManual2D { .. } => {}
        }
    }

    /// Returns shadow record for `entity_bits`, if any writes occurred in the active scope.
    #[must_use]
    pub fn get(&self, entity_bits: u64) -> Option<&Physics2DBodyShadow> {
        self.by_entity.get(&entity_bits)
    }
}

/// Resolves an entity's effective 2D physics snapshot by layering intra-callback `shadow`
/// over the shared frame [`Physics2DReadCache`].
#[must_use]
pub fn resolve_body_snapshot(
    entity_bits: u64,
    cache: Option<&Physics2DReadCache>,
    shadow: Option<&Physics2DWriteShadow>,
) -> Option<Physics2DBodySnapshot> {
    let base = cache.and_then(|c| c.snapshot(entity_bits));
    let overlay = shadow.and_then(|s| s.get(entity_bits));
    match (base, overlay) {
        (Some(b), Some(ov)) => Some(ov.merge_into(b)),
        (Some(b), None) => Some(b),
        (None, Some(ov)) => Some(ov.merge_into(Physics2DBodySnapshot::default())),
        (None, None) => None,
    }
}

/// Lock-free `Sync` 2D physics read cache stored in [`crate::ExtensionReadRegistry`].
///
/// Combines authoritative per-entity body/KCC/joint snapshots, optional live spatial query access,
/// and cross-script same-frame write-through mirroring within sequential/wave phases.
#[derive(Default)]
pub struct Physics2DReadCache {
    bodies: BTreeMap<u64, Physics2DBodySnapshot>,
    query_backend: Option<Arc<dyn Physics2DQueryBackend>>,
    applied_shadow_len: usize,
}

impl fmt::Debug for Physics2DReadCache {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Physics2DReadCache")
            .field("body_count", &self.bodies.len())
            .field("has_query_backend", &self.query_backend.is_some())
            .finish()
    }
}

impl Physics2DReadCache {
    /// Creates an empty [`Physics2DReadCache`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all body snapshots and resets the cross-script shadow cursor before refreshing from physics.
    pub fn clear_bodies(&mut self) {
        self.bodies.clear();
        self.applied_shadow_len = 0;
    }

    /// Inserts or replaces an authoritative snapshot for `entity_bits`.
    pub fn insert_snapshot(&mut self, entity_bits: u64, snapshot: Physics2DBodySnapshot) {
        self.bodies.insert(entity_bits, snapshot);
    }

    /// Returns cached body snapshot for `entity_bits`, if tracked in `Mode2D`.
    #[must_use]
    pub fn snapshot(&self, entity_bits: u64) -> Option<Physics2DBodySnapshot> {
        self.bodies.get(&entity_bits).copied()
    }

    /// Mounts or clears the temporary live spatial query backend (`Arc` refcount only; zero clones).
    pub fn set_query_backend(&mut self, backend: Option<Arc<dyn Physics2DQueryBackend>>) {
        self.query_backend = backend;
    }

    /// Returns active spatial query backend when running inside `Mode2D` simulation.
    #[must_use]
    pub fn query_backend(&self) -> Option<&dyn Physics2DQueryBackend> {
        self.query_backend.as_deref()
    }

    /// Mirrors newly queued FIFO commands onto cached snapshots so later scripts in the same
    /// frame immediately read updated velocity/pose/target/sleep state without waiting for next step.
    pub fn mirror_pending_commands(&mut self, cmds: &[Physics2DScriptCommand]) {
        if cmds.len() < self.applied_shadow_len {
            self.applied_shadow_len = 0;
        }
        for cmd in &cmds[self.applied_shadow_len..] {
            self.apply_shadow_command(cmd);
        }
        self.applied_shadow_len = cmds.len();
    }

    /// Applies one command's write-through shadow effect directly onto the cached snapshot map.
    pub fn apply_shadow_command(&mut self, cmd: &Physics2DScriptCommand) {
        let mut single = Physics2DBodyShadow::default();
        let target_bits = match *cmd {
            Physics2DScriptCommand::SetVelocity2D {
                entity_bits,
                linear,
                angular,
            } => {
                single.linear_velocity = Some(linear);
                single.angular_velocity = Some(angular);
                if linear[0] != 0.0 || linear[1] != 0.0 || angular != 0.0 {
                    single.is_sleeping = Some(false);
                }
                entity_bits
            }
            Physics2DScriptCommand::MovePosition2D {
                entity_bits,
                position,
            } => {
                single.position = Some(position);
                single.is_sleeping = Some(false);
                entity_bits
            }
            Physics2DScriptCommand::MoveRotation2D {
                entity_bits,
                angle_rad,
            } => {
                single.angle_rad = Some(angle_rad);
                single.is_sleeping = Some(false);
                entity_bits
            }
            Physics2DScriptCommand::MovePose2D {
                entity_bits,
                position,
                angle_rad,
            } => {
                single.position = Some(position);
                single.angle_rad = Some(angle_rad);
                single.is_sleeping = Some(false);
                entity_bits
            }
            Physics2DScriptCommand::SetTargetJoint2D {
                entity_bits,
                target,
            } => {
                single.target_joint_anchor = Some(target);
                single.is_sleeping = Some(false);
                entity_bits
            }
            Physics2DScriptCommand::Sleep2D { entity_bits } => {
                single.is_sleeping = Some(true);
                single.linear_velocity = Some([0.0, 0.0]);
                single.angular_velocity = Some(0.0);
                entity_bits
            }
            Physics2DScriptCommand::WakeUp2D { entity_bits }
            | Physics2DScriptCommand::AddForce2D { entity_bits, .. }
            | Physics2DScriptCommand::AddForceAtPoint2D { entity_bits, .. }
            | Physics2DScriptCommand::ApplyImpulse2D { entity_bits, .. }
            | Physics2DScriptCommand::ApplyImpulseAtPoint2D { entity_bits, .. }
            | Physics2DScriptCommand::AddTorque2D { entity_bits, .. }
            | Physics2DScriptCommand::ApplyAngularImpulse2D { entity_bits, .. } => {
                single.is_sleeping = Some(false);
                entity_bits
            }
            Physics2DScriptCommand::SetSimulated2D {
                entity_bits,
                simulated,
            } => {
                single.simulated = Some(simulated);
                entity_bits
            }
            Physics2DScriptCommand::BreakJoint2D { entity_bits } => {
                if let Some(entry) = self.bodies.get_mut(&entity_bits) {
                    entry.target_joint_anchor = None;
                }
                return;
            }
            Physics2DScriptCommand::IgnoreCollision2D { .. }
            | Physics2DScriptCommand::SetDropThrough2D { .. }
            | Physics2DScriptCommand::MoveCharacter2D { .. }
            | Physics2DScriptCommand::StepManual2D { .. } => return,
        };
        let slot = self.bodies.entry(target_bits).or_default();
        *slot = single.merge_into(*slot);
    }
}

/// Deferred 2D physics command pushed into [`ExtensionCommandQueue`] in exact FIFO order.
///
/// Mirrors `ae-2d-physics` [`crate::PhysicsCommand2D`] without coupling `ae_scripting` to Rapier2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Physics2DScriptCommand {
    /// Sets linear and angular velocities immediately on target entity and wakes if non-zero.
    SetVelocity2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Linear velocity `[vx, vy]` in world units/sec.
        linear: [f32; 2],
        /// Angular velocity around Z in radians/sec.
        angular: f32,
    },
    /// Moves a kinematic body via sweep or teleports a dynamic/fixed body (`prev = curr` on teleport).
    MovePosition2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Destination world XY coordinate.
        position: [f32; 2],
    },
    /// Rotates a kinematic body cleanly or teleports a dynamic/fixed body rotation.
    MoveRotation2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Destination planar Z rotation angle in radians.
        angle_rad: f32,
    },
    /// Moves and rotates a kinematic or dynamic body atomically.
    MovePose2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Destination world XY coordinate.
        position: [f32; 2],
        /// Destination planar Z rotation angle in radians.
        angle_rad: f32,
    },
    /// Accumulates continuous world-space force `[fx, fy]` at center of mass.
    AddForce2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Force vector in Newtons.
        force: [f32; 2],
    },
    /// Accumulates continuous world-space force at world point `[px, py]`.
    AddForceAtPoint2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Force vector in Newtons.
        force: [f32; 2],
        /// World-space application coordinate `[px, py]`.
        point: [f32; 2],
    },
    /// Applies instantaneous linear impulse `[ix, iy]` at center of mass.
    ApplyImpulse2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Linear impulse vector in N·s.
        impulse: [f32; 2],
    },
    /// Applies instantaneous linear impulse `[ix, iy]` at world coordinate `[px, py]`.
    ApplyImpulseAtPoint2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Linear impulse vector in N·s.
        impulse: [f32; 2],
        /// World-space application coordinate `[px, py]`.
        point: [f32; 2],
    },
    /// Accumulates planar torque around Z.
    AddTorque2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Torque in N·m.
        torque: f32,
    },
    /// Applies instantaneous angular impulse around Z.
    ApplyAngularImpulse2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Angular impulse in N·m·s.
        impulse: f32,
    },
    /// Updates a `Joint2D::Target` world target anchor in place and wakes its body.
    SetTargetJoint2D {
        /// Joint owner entity packed bits.
        entity_bits: u64,
        /// Target world XY anchor coordinate.
        target: [f32; 2],
    },
    /// Enables or disables persistent contact filtering between two collider entities.
    IgnoreCollision2D {
        /// First collider entity packed bits.
        entity_a_bits: u64,
        /// Second collider entity packed bits.
        entity_b_bits: u64,
        /// `true` ignores collisions; `false` re-enables them.
        ignore: bool,
    },
    /// Activates or clears a timed pass-through window against `PlatformOneWay` colliders.
    SetDropThrough2D {
        /// Target character/collider entity packed bits.
        entity_bits: u64,
        /// Duration in seconds (`<= 0.0` clears drop-through immediately).
        duration_secs: f32,
    },
    /// Explicitly removes/breaks an active joint owned by `entity_bits`.
    BreakJoint2D {
        /// Joint owner entity packed bits.
        entity_bits: u64,
    },
    /// Forces target rigid body asleep immediately (`vel = 0`).
    Sleep2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
    },
    /// Strongly wakes target rigid body immediately.
    WakeUp2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
    },
    /// Enables or disables simulation participation on target rigid body.
    SetSimulated2D {
        /// Target rigid body entity packed bits.
        entity_bits: u64,
        /// Target enabled flag.
        simulated: bool,
    },
    /// Executes a kinematic 2D character controller sweep by `[dx, dy]`.
    MoveCharacter2D {
        /// Target entity with `CharacterController2D`.
        entity_bits: u64,
        /// Desired planar translation `[dx, dy]` for this step.
        desired: [f32; 2],
    },
    /// Triggers an explicit manual simulation advance (`PhysicsSimulationMode2D::ScriptManual`).
    StepManual2D {
        /// Delta time step in seconds (`0.0 < dt <= 0.1`).
        dt: f32,
    },
}

impl ExtensionCommand for Physics2DScriptCommand {
    fn remap_symbols(&mut self, _resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {}

    fn push_resolved(
        self: Box<Self>,
        _symbols: &SymbolInterner,
        queue: &mut ExtensionCommandQueue,
    ) {
        queue.push(*self);
    }
}
