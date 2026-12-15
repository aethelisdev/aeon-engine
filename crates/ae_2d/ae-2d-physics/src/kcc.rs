// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Kinematic 2D Character Controller (`KCC`) with rotating platform `Δθ` carry (`libm`),
//! dynamic body impulse transfer, ceiling corner correction, one-way/drop-through gating,
//! and `time_since_grounded` coyote-time tracking.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    CharacterController2D, Collider2D, GlobalTransform, Position, RigidBody2D, Rotation, Scale,
};
use ae_transform::compose_local_matrix;
use glam::Vec2;
use rapier2d::control::{
    CharacterAutostep, CharacterCollision, CharacterLength, KinematicCharacterController,
};
use rapier2d::parry::query::ShapeCastOptions;
use rapier2d::parry::shape::Capsule;
use rapier2d::prelude::{
    Collider, ColliderHandle, Pose, QueryFilter, RigidBodyHandle, RigidBodyType, Rot2,
};
use serde::{Deserialize, Serialize};

use crate::determinism::sincos_f32;
use crate::hooks::normalize_collider_pair;
use crate::sync::pose_tracker::shortest_angle_delta;
use crate::sync::scale_shear::resolve_entity_planar_transform;
use crate::world::Physics2DWorld;

const DEG_TO_RAD: f32 = core::f32::consts::PI / 180.0;
const CORNER_PROBE_STEPS: usize = 4;

/// Retained ground-platform reference pose used to carry a KCC across translating/rotating bodies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct KccPlatformState2D {
    /// Ground platform collider entity from the latest grounded step.
    pub ground_entity_bits: Option<u64>,
    /// Previous world XY position of that ground platform.
    pub platform_pos: Vec2,
    /// Previous world Z angle (radians) of that ground platform.
    pub platform_angle: f32,
}

/// Output summary returned by [`Physics2DWorld::move_character_2d`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct CharacterMoveOutcome2D {
    /// Final world-space translation applied to the character (includes platform carry & corner nudge).
    pub applied_translation: Vec2,
    /// True when grounded after resolving slope, snap, and contacts.
    pub is_grounded: bool,
    /// True when upward travel struck a ceiling that could not be cleared via corner correction.
    pub ceiling_blocked: bool,
    /// Updated coyote-time airborne duration (`0.0` when grounded).
    pub time_since_grounded: f32,
    /// Active supporting ground normal (`[0.0, 1.0]` fallback).
    pub ground_normal: Vec2,
    /// Supporting ground collider entity, if grounded.
    pub ground_entity_bits: Option<u64>,
    /// Platform carry delta applied prior to sweeping `desired_translation`.
    pub platform_carry_delta: Vec2,
}

impl Physics2DWorld {
    /// Moves `entity` kinematically using [`CharacterController2D`], applying moving/rotating
    /// platform carry (`Δθ` via `libm`), one-way/drop-through filtering, dynamic body push
    /// impulses, ceiling corner correction, and coyote-time telemetry updates.
    pub fn move_character_2d(
        &mut self,
        ecs: &mut World,
        entity: Entity,
        desired_translation: Vec2,
        dt: f32,
    ) -> CharacterMoveOutcome2D {
        if !ecs.contains(entity) || !dt.is_finite() || dt < 0.0 {
            return CharacterMoveOutcome2D::default();
        }
        let Ok(mut ctrl) = ecs.get_copied::<CharacterController2D>(entity) else {
            return CharacterMoveOutcome2D::default();
        };
        if !desired_translation.x.is_finite() || !desired_translation.y.is_finite() {
            return CharacterMoveOutcome2D::default();
        }

        let entity_bits = entity.to_bits().get();
        if dt > 0.0 && ctrl.drop_through_timer > 0.0 {
            ctrl.drop_through_timer = (ctrl.drop_through_timer - dt).max(0.0);
        }

        let start_tf = resolve_entity_planar_transform(ecs, entity);
        let base_pos = start_tf.map(|t| t.position).unwrap_or(Vec2::ZERO);
        let collider_offset = ecs
            .inspect::<Collider2D, _>(entity, |c| Vec2::new(c.offset[0], c.offset[1]))
            .unwrap_or(Vec2::ZERO);
        let own_body = self.ecs_sync.body_handle(entity_bits);
        let own_collider = self.ecs_sync.collider_handle(entity_bits);

        let shape = build_kcc_capsule(&ctrl);
        let center_offset = collider_offset;
        let pre_carry_center = base_pos + center_offset;

        // 1. Apply exact rigid carry (translation + Δθ arc) from previous grounded platform pose
        // while suppressing duplicate Rapier kinematic friction carry across the same frame.
        let (carry_delta, stashed_plat_vel) = apply_carry_and_stash_kinematic_vel(
            self.ecs_sync.kcc_platform_states.get(&entity_bits).copied(),
            pre_carry_center,
            &self.ecs_sync.entity_to_collider,
            &self.collider_set,
            &mut self.rigid_body_set,
        );
        let sweep_origin_center = pre_carry_center + carry_delta;
        let sweep_pose = Pose::translation(sweep_origin_center.x, sweep_origin_center.y);

        let rapier_kcc = build_rapier_kcc(&ctrl, desired_translation.y);
        let drop_active = ctrl.drop_through_timer > 0.0
            || own_collider.is_some_and(|ch| {
                self.hooks
                    .drop_through_colliders
                    .contains_key(&ch.into_raw_parts())
            });

        let filter_ctx = KccFilterCtx {
            own_body,
            own_collider,
            layer_mask: ctrl.ground_layer_mask,
            hooks: &self.hooks,
            char_foot_y: sweep_origin_center.y - shape.half_height() - shape.radius,
            desired_y: desired_translation.y,
            drop_active,
        };

        let kcc_pred =
            |col_h: ColliderHandle, col: &Collider| kcc_collider_allowed(col_h, col, &filter_ctx);
        let kcc_filter = QueryFilter::default()
            .exclude_sensors()
            .predicate(&kcc_pred);

        let mut collisions: Vec<CharacterCollision> = Vec::new();
        let eff = {
            let pipeline = self.broad_phase.as_query_pipeline(
                self.narrow_phase.query_dispatcher(),
                &self.rigid_body_set,
                &self.collider_set,
                kcc_filter,
            );
            rapier_kcc.move_shape(
                dt.max(1e-6),
                &pipeline,
                &shape,
                &sweep_pose,
                desired_translation,
                |c| collisions.push(c),
            )
        };
        restore_stashed_kinematic_vel(stashed_plat_vel, &mut self.rigid_body_set);

        // 2. Ceiling detection & lateral corner correction on obstructed upward jumps.
        let mut sweep_translation = eff.translation;
        let mut ceiling_blocked = false;
        if desired_translation.y > 1e-5 && eff.translation.y < desired_translation.y - 1e-4 {
            let hit_ceiling = collisions.iter().any(|c| c.hit.normal1.y < -0.5);
            if hit_ceiling {
                let remaining_y = desired_translation.y - eff.translation.y;
                if let Some(nudge_x) = find_corner_correction_x(
                    self,
                    &shape,
                    sweep_pose.translation + eff.translation,
                    remaining_y,
                    ctrl.corner_correction_distance,
                    ctrl.skin_width.max(0.005),
                    &filter_ctx,
                ) {
                    sweep_translation.x += nudge_x;
                    sweep_translation.y += remaining_y;
                } else {
                    ceiling_blocked = true;
                }
            }
        }

        // 3. Push dynamic rigid bodies along collision normals when enabled.
        if ctrl.push_dynamic_bodies && dt > 0.0 && !collisions.is_empty() {
            let mut pipeline_mut = self.broad_phase.as_query_pipeline_mut(
                self.narrow_phase.query_dispatcher(),
                &mut self.rigid_body_set,
                &mut self.collider_set,
                kcc_filter,
            );
            rapier_kcc.solve_character_collision_impulses(
                dt,
                &mut pipeline_mut,
                &shape,
                ctrl.push_mass.max(0.01),
                &collisions,
            );
        }

        let final_center = sweep_origin_center + sweep_translation;
        let final_base_pos = final_center - center_offset;
        let applied_translation = final_base_pos - base_pos;

        // 4. Resolve ground support, coyote timer, and platform reference pose for next frame.
        let ground_probe = probe_ground_support(
            self,
            &shape,
            final_center,
            ctrl.snap_to_ground.max(0.02) + ctrl.skin_width.max(0.005),
            ctrl.max_slope_climb_deg,
            &filter_ctx,
        );
        let is_grounded = eff.grounded && desired_translation.y <= 1e-4 || ground_probe.is_some();

        let (ground_normal, ground_entity_bits) = if is_grounded {
            if let Some((normal, col_h)) = ground_probe {
                let g_bits = self
                    .ecs_sync
                    .collider_to_entity
                    .get(&col_h.into_raw_parts())
                    .copied();
                (normal, g_bits)
            } else {
                (Vec2::Y, None)
            }
        } else {
            (Vec2::Y, None)
        };

        if is_grounded {
            ctrl.time_since_grounded = 0.0;
            update_kcc_platform_state(
                entity_bits,
                ground_entity_bits,
                &mut self.ecs_sync.kcc_platform_states,
                &self.ecs_sync.entity_to_collider,
                &self.collider_set,
            );
        } else {
            ctrl.time_since_grounded += dt.max(0.0);
            self.ecs_sync.kcc_platform_states.remove(&entity_bits);
        }
        ctrl.is_grounded = is_grounded;
        ctrl.ceiling_blocked = ceiling_blocked;
        ctrl.ground_normal = [ground_normal.x, ground_normal.y];
        ctrl.ground_entity_bits = ground_entity_bits;

        sync_kcc_pose_to_world_and_ecs(
            self,
            ecs,
            entity,
            &ctrl,
            final_base_pos,
            own_body,
            own_collider,
        );

        CharacterMoveOutcome2D {
            applied_translation,
            is_grounded,
            ceiling_blocked,
            time_since_grounded: ctrl.time_since_grounded,
            ground_normal,
            ground_entity_bits,
            platform_carry_delta: carry_delta,
        }
    }
}

fn build_kcc_capsule(ctrl: &CharacterController2D) -> Capsule {
    let half_h = if ctrl.half_height.is_finite() {
        ctrl.half_height.max(0.0)
    } else {
        0.45
    };
    let radius = if ctrl.radius.is_finite() {
        ctrl.radius.max(0.01)
    } else {
        0.3
    };
    Capsule::new_y(half_h, radius)
}

fn build_rapier_kcc(ctrl: &CharacterController2D, desired_y: f32) -> KinematicCharacterController {
    let autostep = if ctrl.autostep_max_height > 0.0 && ctrl.autostep_min_width > 0.0 {
        Some(CharacterAutostep {
            max_height: CharacterLength::Absolute(ctrl.autostep_max_height),
            min_width: CharacterLength::Absolute(ctrl.autostep_min_width),
            include_dynamic_bodies: ctrl.autostep_include_dynamic,
        })
    } else {
        None
    };
    let snap = if desired_y > 1e-4 || ctrl.snap_to_ground <= 0.0 {
        None
    } else {
        Some(CharacterLength::Absolute(ctrl.snap_to_ground))
    };
    let skin = if ctrl.skin_width.is_finite() {
        ctrl.skin_width.max(1e-3)
    } else {
        0.02
    };
    let max_climb = if ctrl.max_slope_climb_deg.is_finite() {
        ctrl.max_slope_climb_deg.clamp(0.0, 89.0) * DEG_TO_RAD
    } else {
        45.0 * DEG_TO_RAD
    };
    let min_slide = if ctrl.min_slope_slide_deg.is_finite() {
        ctrl.min_slope_slide_deg.clamp(0.0, 89.0) * DEG_TO_RAD
    } else {
        55.0 * DEG_TO_RAD
    };
    let nudge = if ctrl.normal_nudge_factor.is_finite() {
        ctrl.normal_nudge_factor.max(0.0)
    } else {
        1e-4
    };
    KinematicCharacterController {
        up: Vec2::Y,
        offset: CharacterLength::Absolute(skin),
        slide: true,
        autostep,
        max_slope_climb_angle: max_climb,
        min_slope_slide_angle: min_slide,
        snap_to_ground: snap,
        normal_nudge_factor: nudge,
    }
}

struct KccFilterCtx<'a> {
    own_body: Option<RigidBodyHandle>,
    own_collider: Option<ColliderHandle>,
    layer_mask: u32,
    hooks: &'a crate::hooks::PhysicsHooks2D,
    char_foot_y: f32,
    desired_y: f32,
    drop_active: bool,
}

fn kcc_collider_allowed(col_h: ColliderHandle, col: &Collider, ctx: &KccFilterCtx<'_>) -> bool {
    if !col.is_enabled() || col.is_sensor() {
        return false;
    }
    if ctx.own_collider == Some(col_h) {
        return false;
    }
    if let Some(own_rb) = ctx.own_body
        && col.parent() == Some(own_rb)
    {
        return false;
    }
    if let Some(own_c) = ctx.own_collider
        && ctx
            .hooks
            .ignored_pairs
            .contains(&normalize_collider_pair(own_c, col_h))
    {
        return false;
    }
    let raw = col_h.into_raw_parts();
    let layer = ctx.hooks.collider_layers.get(&raw).copied().unwrap_or(0);
    if layer >= 32 || (ctx.layer_mask & (1_u32 << layer)) == 0 {
        return false;
    }
    if let Some(oneway) = ctx.hooks.oneway_surfaces.get(&raw) {
        if ctx.drop_active || ctx.desired_y > 1e-4 {
            return false;
        }
        let aabb = col.compute_aabb();
        let top_y = aabb.maxs.y;
        if ctx.char_foot_y < top_y - oneway.penetration_skin {
            return false;
        }
    }
    true
}

fn find_corner_correction_x(
    world: &Physics2DWorld,
    shape: &Capsule,
    current_center: Vec2,
    remaining_y: f32,
    max_nudge: f32,
    skin: f32,
    ctx: &KccFilterCtx<'_>,
) -> Option<f32> {
    if !max_nudge.is_finite() || max_nudge <= 1e-5 || !remaining_y.is_finite() || remaining_y <= 0.0
    {
        return None;
    }
    let corner_pred = |col_h: ColliderHandle, col: &Collider| kcc_collider_allowed(col_h, col, ctx);
    let filter = QueryFilter::default()
        .exclude_sensors()
        .predicate(&corner_pred);
    let pipeline = world.broad_phase.as_query_pipeline(
        world.narrow_phase.query_dispatcher(),
        &world.rigid_body_set,
        &world.collider_set,
        filter,
    );
    let curr_pose = Pose::translation(current_center.x, current_center.y);

    for step in 1..=CORNER_PROBE_STEPS {
        let mag = max_nudge * (step as f32 / CORNER_PROBE_STEPS as f32);
        for dx in [-mag, mag] {
            let side_opts = ShapeCastOptions {
                max_time_of_impact: mag,
                target_distance: skin,
                stop_at_penetration: true,
                compute_impact_geometry_on_penetration: false,
            };
            let side_dir = if dx < 0.0 { -Vec2::X } else { Vec2::X };
            if pipeline
                .cast_shape(&curr_pose, side_dir, shape, side_opts)
                .is_some()
            {
                continue;
            }
            let shifted_pose = Pose::translation(current_center.x + dx, current_center.y);
            let up_opts = ShapeCastOptions {
                max_time_of_impact: remaining_y,
                target_distance: skin * 0.5,
                stop_at_penetration: true,
                compute_impact_geometry_on_penetration: false,
            };
            let up_hit = pipeline.cast_shape(&shifted_pose, Vec2::Y, shape, up_opts);
            let cleared = up_hit.is_none_or(|(_, hit)| hit.time_of_impact >= remaining_y * 0.9);
            if cleared {
                return Some(dx);
            }
        }
    }
    None
}

fn probe_ground_support(
    world: &Physics2DWorld,
    shape: &Capsule,
    center: Vec2,
    probe_dist: f32,
    max_slope_deg: f32,
    ctx: &KccFilterCtx<'_>,
) -> Option<(Vec2, ColliderHandle)> {
    let ground_ctx = KccFilterCtx {
        char_foot_y: center.y - shape.half_height() - shape.radius,
        desired_y: -0.01,
        ..*ctx
    };
    let ground_pred =
        |col_h: ColliderHandle, col: &Collider| kcc_collider_allowed(col_h, col, &ground_ctx);
    let filter = QueryFilter::default()
        .exclude_sensors()
        .predicate(&ground_pred);
    let pipeline = world.broad_phase.as_query_pipeline(
        world.narrow_phase.query_dispatcher(),
        &world.rigid_body_set,
        &world.collider_set,
        filter,
    );
    let cos_max_slope = crate::determinism::cos_f32(max_slope_deg.clamp(0.0, 89.0) * DEG_TO_RAD);
    let pose = Pose::translation(center.x, center.y);
    let opts = ShapeCastOptions {
        max_time_of_impact: probe_dist.max(0.02),
        target_distance: 0.0,
        stop_at_penetration: true,
        compute_impact_geometry_on_penetration: true,
    };
    let (col_h, hit) = pipeline.cast_shape(&pose, -Vec2::Y, shape, opts)?;
    if hit.normal1.y >= cos_max_slope.max(0.05) {
        Some((hit.normal1, col_h))
    } else {
        None
    }
}

fn apply_carry_and_stash_kinematic_vel(
    prev: Option<KccPlatformState2D>,
    char_world_pos: Vec2,
    entity_to_collider: &std::collections::BTreeMap<u64, crate::sync::state::ColliderMeta2D>,
    collider_set: &rapier2d::prelude::ColliderSet,
    rigid_body_set: &mut rapier2d::prelude::RigidBodySet,
) -> (Vec2, Option<(RigidBodyHandle, RigidBodyType, Vec2, f32)>) {
    let Some(state) = prev else {
        return (Vec2::ZERO, None);
    };
    let Some(plat_bits) = state.ground_entity_bits else {
        return (Vec2::ZERO, None);
    };
    let Some(meta) = entity_to_collider.get(&plat_bits) else {
        return (Vec2::ZERO, None);
    };
    let Some(col) = collider_set.get(meta.handle) else {
        return (Vec2::ZERO, None);
    };
    let curr_pos = col.position().translation;
    let curr_angle = col.position().rotation.angle();
    let d_angle = shortest_angle_delta(state.platform_angle, curr_angle);
    let carry_delta =
        if (curr_pos - state.platform_pos).length_squared() <= 1e-12 && d_angle.abs() <= 1e-9 {
            Vec2::ZERO
        } else {
            let rel = char_world_pos - state.platform_pos;
            let (s, c) = sincos_f32(d_angle);
            let rotated_rel = Vec2::new(c * rel.x - s * rel.y, s * rel.x + c * rel.y);
            (curr_pos + rotated_rel) - char_world_pos
        };
    let stashed = col.parent().and_then(|rb_h| {
        let rb = rigid_body_set.get_mut(rb_h)?;
        let old_type = rb.body_type();
        if old_type != RigidBodyType::Fixed && rb.is_kinematic() {
            let lv = rb.linvel();
            let av = rb.angvel();
            if old_type == RigidBodyType::KinematicPositionBased {
                rb.set_body_type(RigidBodyType::KinematicVelocityBased, false);
            }
            rb.set_linvel(Vec2::ZERO, false);
            rb.set_angvel(0.0, false);
            Some((rb_h, old_type, lv, av))
        } else {
            None
        }
    });
    (carry_delta, stashed)
}

fn restore_stashed_kinematic_vel(
    stashed: Option<(RigidBodyHandle, RigidBodyType, Vec2, f32)>,
    rigid_body_set: &mut rapier2d::prelude::RigidBodySet,
) {
    if let Some((rb_h, old_type, lv, av)) = stashed
        && let Some(rb) = rigid_body_set.get_mut(rb_h)
    {
        rb.set_linvel(lv, false);
        rb.set_angvel(av, false);
        if old_type == RigidBodyType::KinematicPositionBased {
            rb.set_body_type(RigidBodyType::KinematicPositionBased, false);
        }
    }
}

fn update_kcc_platform_state(
    kcc_entity_bits: u64,
    ground_entity_bits: Option<u64>,
    states: &mut std::collections::BTreeMap<u64, KccPlatformState2D>,
    entity_to_collider: &std::collections::BTreeMap<u64, crate::sync::state::ColliderMeta2D>,
    collider_set: &rapier2d::prelude::ColliderSet,
) {
    let Some(g_bits) = ground_entity_bits else {
        states.remove(&kcc_entity_bits);
        return;
    };
    let Some(meta) = entity_to_collider.get(&g_bits) else {
        states.remove(&kcc_entity_bits);
        return;
    };
    let Some(col) = collider_set.get(meta.handle) else {
        states.remove(&kcc_entity_bits);
        return;
    };
    states.insert(
        kcc_entity_bits,
        KccPlatformState2D {
            ground_entity_bits: Some(g_bits),
            platform_pos: col.position().translation,
            platform_angle: col.position().rotation.angle(),
        },
    );
}

fn sync_kcc_pose_to_world_and_ecs(
    world: &mut Physics2DWorld,
    ecs: &mut World,
    entity: Entity,
    ctrl: &CharacterController2D,
    new_pos: Vec2,
    own_body: Option<RigidBodyHandle>,
    own_collider: Option<ColliderHandle>,
) {
    let entity_bits = entity.to_bits().get();
    let angle = ecs
        .get_copied::<RigidBody2D>(entity)
        .ok()
        .and_then(|_| world.ecs_sync.body_handle(entity_bits))
        .and_then(|h| world.rigid_body_set.get(h))
        .map(|rb| rb.rotation().angle())
        .unwrap_or(0.0);

    if let Some(rb_h) = own_body
        && let Some(rb) = world.rigid_body_set.get_mut(rb_h)
    {
        rb.set_translation(new_pos, true);
        for &ch in rb.colliders() {
            world.ecs_sync.scratch_moved_colliders.push(ch);
        }
    } else if let Some(ch) = own_collider
        && let Some(col) = world.collider_set.get_mut(ch)
    {
        let (s, c) = sincos_f32(angle);
        col.set_position(Pose::from_parts(
            new_pos,
            Rot2::from_cos_sin_unchecked(c, s),
        ));
        world.ecs_sync.scratch_moved_colliders.push(ch);
    }
    world.sync_moved_colliders_bvh();
    world
        .ecs_sync
        .pose_tracker
        .reset_on_teleport(entity_bits, new_pos, angle);

    if let Ok(pos) = ecs.get_mut::<Position>(entity) {
        pos.x = new_pos.x;
        pos.y = new_pos.y;
    } else {
        let _ = ecs.insert_one(entity, Position::new(new_pos.x, new_pos.y, 0.0));
    }
    let rot = ecs.get_copied::<Rotation>(entity).ok();
    let scale = ecs.get_copied::<Scale>(entity).ok();
    let local_mat = compose_local_matrix(ecs.get_copied::<Position>(entity).ok(), rot, scale);
    if let Ok(gt) = ecs.get_mut::<GlobalTransform>(entity) {
        gt.0 = local_mat;
    } else {
        let _ = ecs.insert_one(entity, GlobalTransform(local_mat));
    }
    let _ = ecs.insert_one(entity, *ctrl);
}
