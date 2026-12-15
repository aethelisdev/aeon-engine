// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Side-effect-free N-step forward trajectory prediction using cloned `Physics2DWorld` dynamics.

use ae_ecs::Entity;
use ae_plugin_api::{Collider2D, Physics2DSettings};
use glam::Vec2;
use rapier2d::prelude::{ColliderBuilder, ColliderHandle, InteractionGroups, RigidBodyBuilder};

use crate::events::resolve_body_entity;
use crate::queries::Hit2D;
use crate::queries::spatial::resolve_collider_entity;
use crate::sync::broadphase::collision_groups_for_collider;
use crate::world::Physics2DWorld;

const MAX_TRAJECTORY_STEPS: u32 = 600;

/// Single predicted kinematic state sample emitted by [`Physics2DWorld::predict_trajectory_2d`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrajectoryPoint2D {
    /// Zero-based sample index (`0` = initial spawn state).
    pub step: u32,
    /// Cumulative simulated time in seconds.
    pub time_secs: f32,
    /// Predicted world XY position.
    pub position: Vec2,
    /// Predicted world linear velocity.
    pub velocity: Vec2,
    /// Predicted planar Z rotation in radians.
    pub angle_rad: f32,
}

/// Configuration descriptor for forward ballistic / physics trajectory prediction.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrajectoryPredictConfig2D {
    /// Initial world XY launch point.
    pub origin: Vec2,
    /// Initial linear launch velocity (world units/sec).
    pub initial_velocity: Vec2,
    /// Projectile radius (`<= 0.0` uses compact `0.05` probe radius).
    pub radius: f32,
    /// Surface restitution applied when `stop_on_impact == false` (`[0.0, 1.0]`).
    pub restitution: f32,
    /// Gravity multiplier (`1.0` standard world gravity).
    pub gravity_scale: f32,
    /// Linear velocity damping (`>= 0.0`).
    pub linear_damping: f32,
    /// Enables continuous collision detection against thin walls during prediction.
    pub ccd_enabled: bool,
    /// Number of forward fixed steps to simulate (clamped to `[1, 600]`).
    pub steps: u32,
    /// Fixed timestep per simulated step in seconds.
    pub step_dt: f32,
    /// Terminates sampling upon first solid contact when true; continues bouncing when false.
    pub stop_on_impact: bool,
    /// Collision matrix layer index (`0..32`) assigned to the virtual projectile.
    pub collision_layer: u8,
    /// Optional explicit broad-phase mask override for the virtual projectile.
    pub collision_mask: Option<u32>,
    /// Optional entity whose colliders are ignored (typically the shooter body).
    pub exclude_entity: Option<Entity>,
}

impl Default for TrajectoryPredictConfig2D {
    fn default() -> Self {
        Self {
            origin: Vec2::ZERO,
            initial_velocity: Vec2::new(10.0, 10.0),
            radius: 0.1,
            restitution: 0.4,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            ccd_enabled: true,
            steps: 60,
            step_dt: 1.0 / 60.0,
            stop_on_impact: true,
            collision_layer: 0,
            collision_mask: None,
            exclude_entity: None,
        }
    }
}

/// Output produced by [`Physics2DWorld::predict_trajectory_2d`].
#[derive(Debug, Clone, Default)]
pub struct TrajectoryResult2D {
    /// Sampled trajectory points starting at `origin` (`step = 0`).
    pub points: Vec<TrajectoryPoint2D>,
    /// Earliest solid impact encountered along the predicted path, if any.
    pub first_impact: Option<Hit2D>,
}

impl Physics2DWorld {
    /// Simulates a virtual projectile `config.steps` forward inside a side-effect-free cloned world
    /// (`&self` remains completely unmutated) and records sampled poses plus the earliest [`Hit2D`].
    #[must_use]
    pub fn predict_trajectory_2d(
        &self,
        config: &TrajectoryPredictConfig2D,
        settings: &Physics2DSettings,
    ) -> TrajectoryResult2D {
        let mut result = TrajectoryResult2D::default();
        if !config.origin.x.is_finite()
            || !config.origin.y.is_finite()
            || !config.initial_velocity.x.is_finite()
            || !config.initial_velocity.y.is_finite()
            || !config.step_dt.is_finite()
            || config.step_dt <= 0.0
            || config.steps == 0
        {
            return result;
        }

        let mut sim = self.clone();
        sim.apply_settings(settings);

        let radius = if config.radius.is_finite() && config.radius > 1e-3 {
            config.radius
        } else {
            0.05
        };
        let damping = if config.linear_damping.is_finite() {
            config.linear_damping.max(0.0)
        } else {
            0.0
        };
        let grav_scale = if config.gravity_scale.is_finite() {
            config.gravity_scale
        } else {
            1.0
        };
        let restitution = if config.restitution.is_finite() {
            config.restitution.clamp(0.0, 1.0)
        } else {
            0.0
        };

        let rb_h = sim.rigid_body_set.insert(
            RigidBodyBuilder::dynamic()
                .translation(config.origin)
                .linvel(config.initial_velocity)
                .gravity_scale(grav_scale)
                .linear_damping(damping)
                .ccd_enabled(config.ccd_enabled)
                .build(),
        );
        let col_cfg = Collider2D {
            layer: config.collision_layer,
            filter_override: config.collision_mask,
            ..Default::default()
        };
        let groups: InteractionGroups = collision_groups_for_collider(&col_cfg, settings);
        let col_h = sim.collider_set.insert_with_parent(
            ColliderBuilder::ball(radius)
                .collision_groups(groups)
                .restitution(restitution)
                .build(),
            rb_h,
            &mut sim.rigid_body_set,
        );

        if let Some(ex_ent) = config.exclude_entity {
            let ex_bits = ex_ent.to_bits().get();
            if let Some(ex_col) = sim.ecs_sync.collider_handle(ex_bits) {
                sim.hooks
                    .set_pair_ignored(&mut sim.collider_set, col_h, ex_col, true);
            }
            if let Some(ex_rb) = sim.ecs_sync.body_handle(ex_bits) {
                let handles: Vec<ColliderHandle> = sim
                    .rigid_body_set
                    .get(ex_rb)
                    .map(|rb| rb.colliders().to_vec())
                    .unwrap_or_default();
                for h in handles {
                    sim.hooks
                        .set_pair_ignored(&mut sim.collider_set, col_h, h, true);
                }
            }
        }

        let steps = config.steps.min(MAX_TRAJECTORY_STEPS);
        let substeps = settings.substeps.max(1);
        result.points.reserve(steps as usize + 1);
        result.points.push(TrajectoryPoint2D {
            step: 0,
            time_secs: 0.0,
            position: config.origin,
            velocity: config.initial_velocity,
            angle_rad: 0.0,
        });

        for step_idx in 1..=steps {
            sim.step_with_substeps(config.step_dt, substeps);
            let Some(rb) = sim.rigid_body_set.get(rb_h) else {
                break;
            };
            result.points.push(TrajectoryPoint2D {
                step: step_idx,
                time_secs: config.step_dt * (step_idx as f32),
                position: rb.translation(),
                velocity: rb.linvel(),
                angle_rad: rb.rotation().angle(),
            });

            if result.first_impact.is_none()
                && let Some(hit) =
                    detect_projectile_impact(&sim, col_h, step_idx, steps, config.origin)
            {
                result.first_impact = Some(hit);
                if config.stop_on_impact {
                    break;
                }
            }
        }

        result
    }
}

fn detect_projectile_impact(
    sim: &Physics2DWorld,
    proj_col: ColliderHandle,
    step_idx: u32,
    total_steps: u32,
    origin: Vec2,
) -> Option<Hit2D> {
    let mut best: Option<(u64, Hit2D)> = None;
    for pair in sim.narrow_phase.contact_pairs_with(proj_col) {
        if !pair.has_any_active_contact() {
            continue;
        }
        let other_h = if pair.collider1 == proj_col {
            pair.collider2
        } else {
            pair.collider1
        };
        let Some(other_col) = sim.collider_set.get(other_h) else {
            continue;
        };
        if other_col.is_sensor() {
            continue;
        }
        let Some(other_ent) = resolve_collider_entity(&sim.ecs_sync, other_h) else {
            continue;
        };
        let mut hit_point = other_col.position().translation;
        let mut hit_normal = Vec2::Y;
        let flip = if pair.collider1 == other_h {
            1.0_f32
        } else {
            -1.0_f32
        };
        if let Some(m) = pair.solver_manifolds().first() {
            hit_normal = m.data.normal * flip;
            if let Some(pt) = m.points.first() {
                let p_other = if pair.collider1 == other_h {
                    pt.local_p1
                } else {
                    pt.local_p2
                };
                hit_point = *other_col.position() * p_other;
            }
        }
        let bits = other_ent.to_bits().get();
        let candidate = Hit2D {
            collider_entity: other_ent,
            body_entity: resolve_body_entity(other_col, &sim.ecs_sync),
            point: hit_point,
            normal: hit_normal,
            distance: (hit_point - origin).length(),
            fraction: (step_idx as f32 / total_steps.max(1) as f32).clamp(0.0, 1.0),
            centroid: sim
                .collider_set
                .get(proj_col)
                .map_or(hit_point, |c| c.position().translation),
            collider_handle: other_h,
        };
        if best.as_ref().is_none_or(|(b_bits, _)| bits < *b_bits) {
            best = Some((bits, candidate));
        }
    }
    best.map(|(_, h)| h)
}
