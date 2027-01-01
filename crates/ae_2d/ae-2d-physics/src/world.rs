// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use std::collections::VecDeque;
use std::sync::mpsc::channel;

use ae_ecs::World;
use ae_plugin_api::{Collider2D, DynamicEventBus, Physics2DSettings, RigidBody2D, RigidBodyType2D};
use glam::Vec2;
use rapier2d::prelude::*;

use crate::debug::{MAX_DEBUG_RAYS_2D, Physics2DDebugRay};
use crate::effectors::apply_volume_effectors;
use crate::events::{
    Physics2DEventBatch, collect_step_events, drain_event_batch, forward_events_to_bus,
};
use crate::geometry::shapes::build_rapier_shape;
use crate::hooks::PhysicsHooks2D;
use crate::joints::{snapshot_pre_step_joint_kinematics, update_joint_reactions_and_breakages};
use crate::sync::state::EcsSyncState2D;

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
    /// Active contact/one-way/conveyor/ignore `PhysicsHooks` handler keyed by generational handles.
    pub hooks: PhysicsHooks2D,
    /// Retained ECS mapping tables, pose interpolation history, pending joints, and FIFO commands.
    pub ecs_sync: EcsSyncState2D,
    /// Bounded recent spatial query ray records shown in the live 2D debugger overlay.
    pub debug_rays: VecDeque<Physics2DDebugRay>,
    /// Most recent host step duration in milliseconds (telemetry-only; excluded from snapshots).
    pub last_step_ms: f32,
}

impl Default for Physics2DWorld {
    fn default() -> Self {
        Self::new(Vec2::new(0.0, -9.81))
    }
}

impl Clone for Physics2DWorld {
    fn clone(&self) -> Self {
        Self {
            gravity: self.gravity,
            rigid_body_set: self.rigid_body_set.clone(),
            collider_set: self.collider_set.clone(),
            integration_parameters: self.integration_parameters,
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: self.island_manager.clone(),
            broad_phase: self.broad_phase.clone(),
            narrow_phase: self.narrow_phase.clone(),
            impulse_joint_set: self.impulse_joint_set.clone(),
            multibody_joint_set: self.multibody_joint_set.clone(),
            soft_body_set: self.soft_body_set.clone(),
            ccd_solver: self.ccd_solver.clone(),
            hooks: self.hooks.clone(),
            ecs_sync: self.ecs_sync.clone(),
            debug_rays: self.debug_rays.clone(),
            last_step_ms: self.last_step_ms,
        }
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
            hooks: PhysicsHooks2D::default(),
            ecs_sync: EcsSyncState2D::default(),
            debug_rays: VecDeque::new(),
            last_step_ms: 0.0,
        }
    }

    /// Appends a transient ray/cast diagnostic entry into the bounded [`Self::debug_rays`] ring buffer.
    pub fn record_debug_ray(&mut self, ray: Physics2DDebugRay) {
        if !ray.origin[0].is_finite()
            || !ray.origin[1].is_finite()
            || !ray.end[0].is_finite()
            || !ray.end[1].is_finite()
        {
            return;
        }
        while self.debug_rays.len() >= MAX_DEBUG_RAYS_2D {
            self.debug_rays.pop_front();
        }
        self.debug_rays.push_back(ray);
    }

    /// Decrements frame TTL counters on retained query rays and evicts expired entries cleanly.
    pub fn tick_debug_rays(&mut self) {
        self.debug_rays.retain_mut(|ray| {
            if ray.ttl_frames <= 1 {
                false
            } else {
                ray.ttl_frames -= 1;
                true
            }
        });
    }

    /// Steps the physics simulation forward by `dt` seconds.
    pub fn step(&mut self, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }

        self.snapshot_prev_interp_poses();
        let step_dt = dt.min(0.1);
        let (col_tx, col_rx) = channel();
        let (force_tx, force_rx) = channel();
        let (tear_tx, _tear_rx) = channel();
        let collector = ChannelEventCollector::new(col_tx, force_tx, tear_tx);

        self.run_pipeline_step(&collector, step_dt);
        self.hooks.tick_drop_through(step_dt);
        collect_step_events(
            &self.rigid_body_set,
            &self.collider_set,
            &self.narrow_phase,
            &mut self.ecs_sync,
            &col_rx,
            &force_rx,
        );
        self.snapshot_curr_interp_poses();
    }

    /// Steps the physics simulation across `substeps` deterministic pipeline subdivisions.
    pub fn step_with_substeps(&mut self, dt: f32, substeps: u32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        let count = substeps.max(1);
        let clamped_dt = dt.min(0.1);
        let sub_dt = clamped_dt / (count as f32);

        self.snapshot_prev_interp_poses();
        let (col_tx, col_rx) = channel();
        let (force_tx, force_rx) = channel();
        let (tear_tx, _tear_rx) = channel();
        let collector = ChannelEventCollector::new(col_tx, force_tx, tear_tx);

        for _ in 0..count {
            self.run_pipeline_step(&collector, sub_dt);
            self.hooks.tick_drop_through(sub_dt);
        }
        collect_step_events(
            &self.rigid_body_set,
            &self.collider_set,
            &self.narrow_phase,
            &mut self.ecs_sync,
            &col_rx,
            &force_rx,
        );
        self.snapshot_curr_interp_poses();
    }

    fn run_pipeline_step(&mut self, event_handler: &dyn EventHandler, dt: f32) {
        self.integration_parameters.dt = dt;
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
            &self.hooks,
            event_handler,
        );
    }

    /// Drains all buffered 2D collision, trigger, contact-force, and joint-break events cleanly.
    #[must_use]
    pub fn drain_physics_events(&mut self) -> Physics2DEventBatch {
        drain_event_batch(&mut self.ecs_sync)
    }

    /// Forwards all buffered 2D physics and joint-break events deterministically into `bus`.
    pub fn drain_physics_events_to_bus(&mut self, bus: &mut DynamicEventBus) {
        forward_events_to_bus(&mut self.ecs_sync, bus);
    }

    /// Discards any unconsumed transient 2D event queues without resetting active pair tracking.
    pub fn clear_physics_events(&mut self) {
        self.ecs_sync.events.clear_buffered_events();
        self.ecs_sync.joints.joint_broken_events.clear();
    }

    /// Steps full ECS-linked 2D physics (volume effectors, hooks, substeps, joint reactions & breaks).
    pub fn step_ecs(&mut self, ecs: &mut World, settings: &Physics2DSettings, dt: f32) {
        if !dt.is_finite() || dt <= 0.0 {
            return;
        }
        self.apply_settings(settings);
        let count = settings.substeps.max(1);
        let clamped_dt = dt.min(0.1);
        let sub_dt = clamped_dt / (count as f32);

        apply_volume_effectors(self, ecs, clamped_dt);
        snapshot_pre_step_joint_kinematics(self);
        self.step_with_substeps(clamped_dt, count);
        update_joint_reactions_and_breakages(self, ecs, sub_dt, clamped_dt);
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
    ///
    /// Returns `None` if shape validation rejects degenerate or `NaN` geometry, logging a warning.
    pub fn attach_collider(
        &mut self,
        body_handle: RigidBodyHandle,
        collider: &Collider2D,
    ) -> Option<ColliderHandle> {
        let shape = match build_rapier_shape(&collider.shape, Vec2::ONE) {
            Ok(s) => s,
            Err(err) => {
                log::warn!("Skipping degenerate 2D collider shape: {err}");
                return None;
            }
        };
        let mat = collider.material_override.unwrap_or_default().sanitized();
        let active_hooks = if !collider.is_sensor
            && self.rigid_body_set.get(body_handle).is_some_and(|rb| {
                rb.is_dynamic() && rb.locked_axes().contains(LockedAxes::ROTATION_LOCKED)
            }) {
            ActiveHooks::MODIFY_SOLVER_CONTACTS
        } else {
            ActiveHooks::empty()
        };
        let rapier_collider = ColliderBuilder::new(shape)
            .friction(mat.friction)
            .restitution(mat.restitution)
            .density(mat.density)
            .sensor(collider.is_sensor)
            .enabled(collider.enabled)
            .active_hooks(active_hooks)
            .translation(Vec2::new(collider.offset[0], collider.offset[1]))
            .rotation(collider.rotation_offset_rad)
            .build();

        Some(self.collider_set.insert_with_parent(
            rapier_collider,
            body_handle,
            &mut self.rigid_body_set,
        ))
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
