// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rapier2D `PhysicsHooks` implementation for directional `PlatformOneWay` surfaces,
//! `SurfaceConveyor` tangential velocities, generational ignore-pairs, and drop-through gating.

use std::collections::{BTreeMap, BTreeSet};

use ae_plugin_api::{Effector2D, EffectorKind2D};
use glam::Vec2;
use rapier2d::prelude::{
    ActiveHooks, ColliderHandle, ColliderSet, ContactModificationContext, LockedAxes,
    PairFilterContext, PhysicsHooks, RigidBodyHandle, RigidBodySet, Rot2, SolverFlags,
};
use serde::{Deserialize, Serialize};

use crate::determinism::cos_f32;

const CONTACT_STATE_UNKNOWN: u32 = 0;
const CONTACT_STATE_ALLOWED: u32 = 1;
const CONTACT_STATE_FORBIDDEN: u32 = 2;
const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;
/// Maximum `|normal.y|` for a contact normal to be treated as a steep vertical wall (`> 60°`).
const WALL_NORMAL_MAX_Y: f32 = 0.5;

/// Normalizes two collider handles into a canonical generation-aware sorted key `(a, b)`.
#[must_use]
pub fn normalize_collider_pair(a: ColliderHandle, b: ColliderHandle) -> ((u32, u32), (u32, u32)) {
    let pa = a.into_raw_parts();
    let pb = b.into_raw_parts();
    if pa <= pb { (pa, pb) } else { (pb, pa) }
}

/// Configuration for a solid collider acting as a directional one-way platform.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OneWaySurfaceConfig2D {
    /// Allowed outward normal in platform collider local space (normalized).
    pub allowed_local_normal: Vec2,
    /// Cosine of allowed half-arc (`cos(surface_arc_deg * 0.5)`).
    pub cos_half_arc: f32,
    /// Optional 32-bit layer mask restricting which layers collide with this platform.
    pub collider_mask: Option<u32>,
    /// Preserves surface friction on steep lateral edges when true; zeroes side friction when false.
    pub use_side_friction: bool,
    /// Preserves restitution on steep lateral edges when true; zeroes side restitution when false.
    pub use_side_bounce: bool,
    /// Groups multi-shape contacts against the same platform body consistently.
    pub use_one_way_grouping: bool,
    /// Depth tolerance margin (`skin`) around the top surface.
    pub penetration_skin: f32,
}

impl OneWaySurfaceConfig2D {
    /// Derives hook parameters from an [`Effector2D`] holding [`EffectorKind2D::PlatformOneWay`].
    #[must_use]
    pub fn from_effector(effector: &Effector2D) -> Option<Self> {
        let EffectorKind2D::PlatformOneWay {
            surface_arc_deg,
            rotational_offset_deg,
            penetration_skin,
            use_side_friction,
            use_side_bounce,
            use_one_way_grouping,
            ..
        } = effector.kind
        else {
            return None;
        };
        if !effector.enabled {
            return None;
        }
        let arc_clamped = if surface_arc_deg.is_finite() {
            surface_arc_deg.clamp(0.0, 360.0)
        } else {
            180.0
        };
        let rot_deg = if rotational_offset_deg.is_finite() {
            rotational_offset_deg
        } else {
            0.0
        };
        let skin = if penetration_skin.is_finite() {
            penetration_skin.max(0.0)
        } else {
            0.02
        };
        let half_arc = arc_clamped * 0.5 * DEG_TO_RAD;
        let allowed_local_normal = Rot2::from_angle(rot_deg * DEG_TO_RAD) * Vec2::Y;
        Some(Self {
            allowed_local_normal,
            cos_half_arc: cos_f32(half_arc),
            collider_mask: effector.use_collider_mask.then_some(effector.collider_mask),
            use_side_friction,
            use_side_bounce,
            use_one_way_grouping,
            penetration_skin: skin,
        })
    }

    #[inline]
    fn matches_layer(&self, other_layer: u8) -> bool {
        let Some(mask) = self.collider_mask else {
            return true;
        };
        other_layer < 32 && (mask & (1_u32 << other_layer)) != 0
    }
}

/// Configuration for a solid collider injecting tangential conveyor belt speed into contacts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConveyorSurfaceConfig2D {
    /// Effective belt surface speed (`speed * surface_scale * force_scale`).
    pub signed_speed: f32,
    /// Optional 32-bit layer mask restricting which layers are carried by the conveyor.
    pub collider_mask: Option<u32>,
}

impl ConveyorSurfaceConfig2D {
    /// Derives hook parameters from an [`Effector2D`] holding [`EffectorKind2D::SurfaceConveyor`].
    #[must_use]
    pub fn from_effector(effector: &Effector2D) -> Option<Self> {
        let EffectorKind2D::SurfaceConveyor {
            speed,
            surface_scale,
            ..
        } = effector.kind
        else {
            return None;
        };
        if !effector.enabled
            || !speed.is_finite()
            || !surface_scale.is_finite()
            || !effector.force_scale.is_finite()
        {
            return None;
        }
        Some(Self {
            signed_speed: speed * surface_scale * effector.force_scale,
            collider_mask: effector.use_collider_mask.then_some(effector.collider_mask),
        })
    }

    #[inline]
    fn matches_layer(&self, other_layer: u8) -> bool {
        let Some(mask) = self.collider_mask else {
            return true;
        };
        other_layer < 32 && (mask & (1_u32 << other_layer)) != 0
    }
}

/// Deterministic `PhysicsHooks` controller keyed strictly by `(index, generation)` collider IDs.
///
/// Using [`ColliderHandle::into_raw_parts`] guarantees deleted collider slots recycled at the same
/// arena index never inherit stale ignore pairs, drop-through timers, or effector bindings.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PhysicsHooks2D {
    /// Symmetrically ignored collider pairs keyed by canonical `(idx, gen)` tuples.
    pub ignored_pairs: BTreeSet<((u32, u32), (u32, u32))>,
    /// Remaining drop-through durations (seconds) per dropping collider `(idx, gen)`.
    pub drop_through_colliders: BTreeMap<(u32, u32), f32>,
    /// Active one-way platform configurations keyed by platform collider `(idx, gen)`.
    pub oneway_surfaces: BTreeMap<(u32, u32), OneWaySurfaceConfig2D>,
    /// Active conveyor belt configurations keyed by conveyor collider `(idx, gen)`.
    pub conveyor_surfaces: BTreeMap<(u32, u32), ConveyorSurfaceConfig2D>,
    /// Cached ECS collision layer index (`0..32`) per live collider `(idx, gen)`.
    pub collider_layers: BTreeMap<(u32, u32), u8>,
}

impl PhysicsHooks2D {
    /// Registers or removes an explicit ignore relationship between `a` and `b`, updating
    /// [`ActiveHooks::FILTER_CONTACT_PAIRS`] on both live colliders when present.
    pub fn set_pair_ignored(
        &mut self,
        collider_set: &mut ColliderSet,
        a: ColliderHandle,
        b: ColliderHandle,
        ignored: bool,
    ) {
        let key = normalize_collider_pair(a, b);
        if ignored {
            self.ignored_pairs.insert(key);
            enable_collider_hook_flags(collider_set, a, ActiveHooks::FILTER_CONTACT_PAIRS);
            enable_collider_hook_flags(collider_set, b, ActiveHooks::FILTER_CONTACT_PAIRS);
        } else {
            self.ignored_pairs.remove(&key);
        }
    }

    /// Starts or refreshes a temporary one-way drop-through window for `collider` (`seconds > 0`).
    pub fn set_drop_through(
        &mut self,
        collider_set: &mut ColliderSet,
        collider: ColliderHandle,
        duration_secs: f32,
    ) {
        let raw = collider.into_raw_parts();
        if !duration_secs.is_finite() || duration_secs <= 0.0 {
            self.drop_through_colliders.remove(&raw);
            return;
        }
        self.drop_through_colliders.insert(raw, duration_secs);
        enable_collider_hook_flags(
            collider_set,
            collider,
            ActiveHooks::FILTER_CONTACT_PAIRS | ActiveHooks::MODIFY_SOLVER_CONTACTS,
        );
    }

    /// Advances active drop-through timers deterministically by `dt`, removing expired entries.
    pub fn tick_drop_through(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 || self.drop_through_colliders.is_empty() {
            return;
        }
        self.drop_through_colliders.retain(|_, rem| {
            *rem -= dt;
            *rem > 0.0
        });
    }

    /// Removes all hook state tied to a despawned or rebuilt collider `(index, generation)`.
    pub fn remove_collider(&mut self, collider: ColliderHandle) {
        let raw = collider.into_raw_parts();
        self.oneway_surfaces.remove(&raw);
        self.conveyor_surfaces.remove(&raw);
        self.collider_layers.remove(&raw);
        self.drop_through_colliders.remove(&raw);
        self.ignored_pairs.retain(|&(a, b)| a != raw && b != raw);
    }

    /// Clears all hook registrations.
    pub fn clear(&mut self) {
        self.ignored_pairs.clear();
        self.drop_through_colliders.clear();
        self.oneway_surfaces.clear();
        self.conveyor_surfaces.clear();
        self.collider_layers.clear();
    }

    fn layer_of(&self, raw: (u32, u32)) -> u8 {
        self.collider_layers.get(&raw).copied().unwrap_or(0)
    }
}

/// Bitwise-ORs additional [`ActiveHooks`] flags onto a live collider when present.
pub fn enable_collider_hook_flags(
    collider_set: &mut ColliderSet,
    handle: ColliderHandle,
    flags: ActiveHooks,
) {
    if let Some(col) = collider_set.get_mut(handle) {
        let updated = col.active_hooks() | flags;
        col.set_active_hooks(updated);
    }
}

impl PhysicsHooks for PhysicsHooks2D {
    fn filter_contact_pair(&self, context: &PairFilterContext) -> Option<SolverFlags> {
        let pair_key = normalize_collider_pair(context.collider1, context.collider2);
        if self.ignored_pairs.contains(&pair_key) {
            return None;
        }

        // Preserve Rapier's default culling when neither body is dynamic.
        let b1_dyn = context
            .rigid_body1
            .and_then(|h| context.bodies.get(h))
            .is_some_and(|b| b.is_dynamic());
        let b2_dyn = context
            .rigid_body2
            .and_then(|h| context.bodies.get(h))
            .is_some_and(|b| b.is_dynamic());
        if !b1_dyn && !b2_dyn {
            return None;
        }

        let raw1 = context.collider1.into_raw_parts();
        let raw2 = context.collider2.into_raw_parts();

        // Suppress contacts completely while either rider is actively dropping through a one-way surface.
        if let Some(cfg1) = self.oneway_surfaces.get(&raw1)
            && (!cfg1.matches_layer(self.layer_of(raw2))
                || self.drop_through_colliders.contains_key(&raw2))
        {
            return None;
        }
        if let Some(cfg2) = self.oneway_surfaces.get(&raw2)
            && (!cfg2.matches_layer(self.layer_of(raw1))
                || self.drop_through_colliders.contains_key(&raw1))
        {
            return None;
        }

        Some(SolverFlags::COMPUTE_RIGID_IMPULSES)
    }

    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        let raw1 = context.collider1.into_raw_parts();
        let raw2 = context.collider2.into_raw_parts();

        // 1. Directional PlatformOneWay checks using platform world rotation (`normal` is world-space).
        if let Some(cfg1) = self.oneway_surfaces.get(&raw1) {
            apply_oneway_surface(
                context,
                cfg1,
                context.collider1,
                true,
                self.drop_through_colliders.contains_key(&raw2),
            );
        }
        if let Some(cfg2) = self.oneway_surfaces.get(&raw2) {
            apply_oneway_surface(
                context,
                cfg2,
                context.collider2,
                false,
                self.drop_through_colliders.contains_key(&raw1),
            );
        }

        // 2. Tangential SurfaceConveyor belt velocity injection.
        if let Some(conv1) = self.conveyor_surfaces.get(&raw1)
            && conv1.matches_layer(self.layer_of(raw2))
        {
            apply_conveyor_surface(context, conv1.signed_speed, true);
        }
        if let Some(conv2) = self.conveyor_surfaces.get(&raw2)
            && conv2.matches_layer(self.layer_of(raw1))
        {
            apply_conveyor_surface(context, conv2.signed_speed, false);
        }

        // 3. Zero wall friction for rotation-locked dynamic bodies on steep vertical walls so
        // horizontal movement input cannot pin characters mid-air via Coulomb friction.
        // One-way and conveyor surfaces retain their explicit effector friction rules.
        let has_surface_effector = self.oneway_surfaces.contains_key(&raw1)
            || self.oneway_surfaces.contains_key(&raw2)
            || self.conveyor_surfaces.contains_key(&raw1)
            || self.conveyor_surfaces.contains_key(&raw2);
        if !has_surface_effector
            && (is_dynamic_rotation_locked(context.bodies, context.rigid_body1)
                || is_dynamic_rotation_locked(context.bodies, context.rigid_body2))
        {
            suppress_wall_friction(context);
        }
    }
}

fn is_dynamic_rotation_locked(bodies: &RigidBodySet, handle: Option<RigidBodyHandle>) -> bool {
    handle
        .and_then(|h| bodies.get(h))
        .is_some_and(|b| b.is_dynamic() && b.locked_axes().contains(LockedAxes::ROTATION_LOCKED))
}

fn suppress_wall_friction(context: &mut ContactModificationContext<'_>) {
    let Some(rigid) = context.rigid_mut() else {
        return;
    };
    if rigid.normal.length_squared() > 0.1 && rigid.normal.y.abs() < WALL_NORMAL_MAX_Y {
        *rigid.friction = 0.0;
    }
}

fn apply_oneway_surface(
    context: &mut ContactModificationContext<'_>,
    cfg: &OneWaySurfaceConfig2D,
    platform_handle: ColliderHandle,
    platform_is_col1: bool,
    dropping_through: bool,
) {
    let Some(plat_rot) = context
        .colliders
        .get(platform_handle)
        .map(|c| c.position().rotation)
    else {
        return;
    };
    let allowed_world_n = plat_rot * cfg.allowed_local_normal;
    let Some(rigid) = context.rigid_mut() else {
        return;
    };

    if dropping_through {
        rigid.solver_contacts.clear();
        *rigid.user_data = CONTACT_STATE_FORBIDDEN;
        return;
    }

    // `rigid.normal` points from collider1 toward collider2 in world space.
    let outward_from_platform = if platform_is_col1 {
        *rigid.normal
    } else {
        -*rigid.normal
    };
    let alignment = outward_from_platform.dot(allowed_world_n);
    let contact_is_ok = alignment >= cfg.cos_half_arc;

    match *rigid.user_data {
        CONTACT_STATE_UNKNOWN => {
            if contact_is_ok {
                *rigid.user_data = CONTACT_STATE_ALLOWED;
            } else {
                rigid.solver_contacts.clear();
                if rigid.normal.length_squared() > 0.1 {
                    *rigid.user_data = CONTACT_STATE_FORBIDDEN;
                }
            }
        }
        CONTACT_STATE_FORBIDDEN => {
            let all_separated = rigid
                .solver_contacts
                .iter()
                .all(|c| c.dist > -cfg.penetration_skin * 0.1 && c.dist > 0.0);
            if contact_is_ok && all_separated {
                *rigid.user_data = CONTACT_STATE_ALLOWED;
            } else {
                rigid.solver_contacts.clear();
            }
        }
        CONTACT_STATE_ALLOWED => {
            if rigid.solver_contacts.is_empty() {
                *rigid.user_data = CONTACT_STATE_UNKNOWN;
            }
        }
        _ => {
            *rigid.user_data = CONTACT_STATE_UNKNOWN;
        }
    }

    // Apply side friction/restitution suppression on steep lateral walls when allowed.
    if *rigid.user_data == CONTACT_STATE_ALLOWED && alignment < 0.707_106_77 {
        if !cfg.use_side_friction {
            *rigid.friction = 0.0;
        }
        if !cfg.use_side_bounce {
            *rigid.restitution = 0.0;
        }
    }
}

fn apply_conveyor_surface(
    context: &mut ContactModificationContext<'_>,
    signed_speed: f32,
    conveyor_is_col1: bool,
) {
    let Some(rigid) = context.rigid_mut() else {
        return;
    };
    let outward_from_conveyor = if conveyor_is_col1 {
        *rigid.normal
    } else {
        -*rigid.normal
    };
    // Rotate surface upward normal clockwise by 90 deg: `(0, 1) -> (1, 0)` (+X along flat belt top).
    let belt_tangent = Vec2::new(outward_from_conveyor.y, -outward_from_conveyor.x);
    // Rapier `tangent_velocity` uses `v1 - v2` convention at the contact frame:
    // when conveyor is collider1 and belt carries rider along `+belt_tangent`, `v1 - v2 = -belt_tangent * speed`
    // pushes collider2 along `+belt_tangent`.
    let sign = if conveyor_is_col1 { 1.0 } else { -1.0 };
    let target_tan_vel = belt_tangent * (signed_speed * sign);
    for sc in rigid.solver_contacts.iter_mut() {
        sc.tangent_velocity = target_tan_vel;
    }
}
