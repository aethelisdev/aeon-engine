// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use ae_plugin_api::{Collider2D, ColliderShape2D, RigidBody2D, RigidBodyType2D};
use glam::Vec2;
use rapier2d::prelude::*;

/// Complete 2D rigid-body simulation world powered by Rapier2D.
///
/// Encapsulates collision pipelines, numerical integrators, contact solvers, and spatial queries.
pub struct Physics2DWorld {
    /// Global gravity acceleration vector (units/sec^2). Standard earth gravity is `(0.0, -9.81)`.
    pub gravity: Vec2,
    /// Rapier2D active rigid bodies pool.
    pub rigid_body_set: RigidBodySet,
    /// Rapier2D active colliders pool.
    pub collider_set: ColliderSet,
    /// Physics integration and solver parameters.
    pub integration_parameters: IntegrationParameters,
    /// Physics step orchestration pipeline.
    pub physics_pipeline: PhysicsPipeline,
    /// Spatial clustering island manager for sleep optimizations.
    pub island_manager: IslandManager,
    /// Broad-phase collision detection acceleration structure.
    pub broad_phase: BroadPhaseBvh,
    /// Narrow-phase precise geometry intersection solver.
    pub narrow_phase: NarrowPhase,
    /// Impulse joint constraint solver.
    pub impulse_joint_set: ImpulseJointSet,
    /// Multibody articulation joint constraint solver.
    pub multibody_joint_set: MultibodyJointSet,
    /// Soft body constraint and simulation set.
    pub soft_body_set: SoftBodySet,
    /// Continuous collision detection (CCD) solver.
    pub ccd_solver: CCDSolver,
}

impl Default for Physics2DWorld {
    fn default() -> Self {
        Self::new(Vec2::new(0.0, -9.81))
    }
}

impl Physics2DWorld {
    /// Creates an initialized 2D physics simulation world with specified gravity acceleration.
    pub fn new(gravity: Vec2) -> Self {
        Self {
            gravity,
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            integration_parameters: IntegrationParameters::default(),
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: IslandManager::new(),
            broad_phase: BroadPhaseBvh::new(),
            narrow_phase: NarrowPhase::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            soft_body_set: SoftBodySet::new(),
            ccd_solver: CCDSolver::new(),
        }
    }

    /// Steps the physics simulation forward by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if dt <= 0.0 {
            return;
        }

        self.integration_parameters.dt = dt.min(0.1); // Clamp to prevent numerical explosion
        let physics_hooks = ();
        let event_handler = ();

        self.physics_pipeline.step(
            self.gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.rigid_body_set,
            &mut self.collider_set,
            &mut self.impulse_joint_set,
            &mut self.multibody_joint_set,
            &mut self.soft_body_set,
            &mut self.ccd_solver,
            &physics_hooks,
            &event_handler,
        );
    }

    /// Registers a pure ECS rigid body into the simulation world, returning its assigned `RigidBodyHandle`.
    pub fn spawn_rigid_body(
        &mut self,
        position: Vec2,
        rotation_radians: f32,
        body: &RigidBody2D,
    ) -> RigidBodyHandle {
        let rapier_type = match body.body_type {
            RigidBodyType2D::Dynamic => RigidBodyType::Dynamic,
            RigidBodyType2D::Fixed => RigidBodyType::Fixed,
            RigidBodyType2D::KinematicVelocity => RigidBodyType::KinematicVelocityBased,
            RigidBodyType2D::KinematicPosition => RigidBodyType::KinematicPositionBased,
        };

        let mut locked = LockedAxes::empty();
        if body.constraints.freeze_x {
            locked |= LockedAxes::TRANSLATION_LOCKED_X;
        }
        if body.constraints.freeze_y {
            locked |= LockedAxes::TRANSLATION_LOCKED_Y;
        }
        if body.constraints.freeze_rotation {
            locked |= LockedAxes::ROTATION_LOCKED;
        }

        let builder = RigidBodyBuilder::new(rapier_type)
            .translation(position)
            .rotation(rotation_radians)
            .linear_damping(body.linear_damping)
            .angular_damping(body.angular_damping)
            .gravity_scale(body.gravity_scale)
            .ccd_enabled(body.ccd_enabled)
            .sleeping(body.start_asleep)
            .enabled(body.simulated)
            .locked_axes(locked);

        let rb = builder.build();
        self.rigid_body_set.insert(rb)
    }

    /// Attaches a pure ECS collision geometry to an existing rigid body.
    pub fn attach_collider(
        &mut self,
        body_handle: RigidBodyHandle,
        collider: &Collider2D,
    ) -> ColliderHandle {
        let mat = collider.material_override.unwrap_or_default().sanitized();
        let builder = match &collider.shape {
            ColliderShape2D::Cuboid {
                half_extents,
                edge_radius,
            } if *edge_radius > 0.0 => ColliderBuilder::round_cuboid(
                half_extents[0].max(1e-4),
                half_extents[1].max(1e-4),
                *edge_radius,
            ),
            ColliderShape2D::Cuboid { half_extents, .. } => {
                ColliderBuilder::cuboid(half_extents[0].max(1e-4), half_extents[1].max(1e-4))
            }
            ColliderShape2D::Circle {
                radius,
                edge_radius,
            } => ColliderBuilder::ball((radius + edge_radius).max(1e-4)),
            ColliderShape2D::Capsule {
                half_height,
                radius,
                horizontal,
                edge_radius,
            } => {
                let eff_r = (radius + edge_radius).max(1e-4);
                let hh = half_height.max(1e-4);
                if *horizontal {
                    ColliderBuilder::capsule_x(hh, eff_r)
                } else {
                    ColliderBuilder::capsule_y(hh, eff_r)
                }
            }
            _ => ColliderBuilder::cuboid(0.5, 0.5),
        };

        let rapier_collider = builder
            .friction(mat.friction)
            .restitution(mat.restitution)
            .density(mat.density)
            .sensor(collider.is_sensor)
            .enabled(collider.enabled)
            .translation(Vec2::new(collider.offset[0], collider.offset[1]))
            .rotation(collider.rotation_offset_rad)
            .build();

        self.collider_set
            .insert_with_parent(rapier_collider, body_handle, &mut self.rigid_body_set)
    }

    /// Performs a raycast in 2D space, returning the entity handle, hit point, normal, and time of impact.
    pub fn cast_ray(
        &self,
        origin: Vec2,
        direction: Vec2,
        max_distance: f32,
        solid: bool,
    ) -> Option<(ColliderHandle, Vec2, Vec2, f32)> {
        let dir_norm = direction.normalize_or_zero();
        if dir_norm == Vec2::ZERO {
            return None;
        }

        let ray = Ray::new(origin, dir_norm);
        let filter = QueryFilter::default();

        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );

        query_pipeline
            .cast_ray_and_get_normal(&ray, max_distance, solid)
            .map(|(handle, intersection)| {
                let hit_point = ray.point_at(intersection.time_of_impact);
                let hit_normal = intersection.normal;
                (handle, hit_point, hit_normal, intersection.time_of_impact)
            })
    }
}
