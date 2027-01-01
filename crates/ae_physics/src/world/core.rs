// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Core physics simulation world data structures, parameters, and lifecycle.

use std::collections::HashMap;

use ae_ecs::{Entity, World};
use ae_plugin_api::{AssetHandle, RaycastHit};
use glam::Vec3;
use rapier3d::prelude::*;

/// Decoupled wrapper managing Rapier3D simulation datasets.
///
/// Handles mapping between ECS Entities and Rapier handles, keeps simulator state,
/// runs steps, and updates transforms back to the ECS.
pub struct PhysicsWorld {
    /// Gravitational acceleration vector.
    pub gravity: Vec3,
    /// Parameters of the physics simulation integration step.
    pub integration_parameters: IntegrationParameters,
    /// Pipeline managing the simulation steps.
    pub physics_pipeline: PhysicsPipeline,
    /// Manager handling islands of active/sleeping bodies.
    pub island_manager: IslandManager,
    /// Broad phase collision detection.
    pub broad_phase: BroadPhaseBvh,
    /// Narrow phase collision detection.
    pub narrow_phase: NarrowPhase,
    /// Set of all simulated rigid bodies.
    pub rigid_body_set: RigidBodySet,
    /// Set of all simulated colliders.
    pub collider_set: ColliderSet,
    /// Set of impulse joints.
    pub impulse_joint_set: ImpulseJointSet,
    /// Set of multibody joints.
    pub multibody_joint_set: MultibodyJointSet,
    /// Set of simulated soft bodies.
    pub soft_body_set: SoftBodySet,
    /// Solver for continuous collision detection (CCD).
    pub ccd_solver: CCDSolver,
    /// Mapping of ECS entities to their active collider scale to prevent redundant rebuilds.
    pub entity_to_collider_scale: HashMap<Entity, [f32; 3]>,
    /// Mapping of ECS entities to Rapier rigid body handles.
    pub entity_to_body: HashMap<Entity, RigidBodyHandle>,
    /// Mapping of Rapier rigid body handles to ECS entities.
    pub body_to_entity: HashMap<RigidBodyHandle, Entity>,
    /// Reusable scratch buffer for removed entities to avoid allocations in hot loop.
    pub scratch_to_remove: Vec<Entity>,
    /// Reusable scratch buffer for entities whose dirty flags will be cleared.
    pub scratch_dirty_to_clear: Vec<Entity>,
    /// Reusable scratch buffer for active entities to avoid allocations in hot sync loop.
    pub scratch_active_entities: Vec<(
        Entity,
        Option<ae_plugin_api::RigidBody>,
        Option<ae_plugin_api::Collider>,
    )>,
}

/// Default solver and material constants for `PhysicsWorld`.
pub const DEFAULT_PHYSICS_SOLVER_ITERATIONS: usize = 12;
pub const DEFAULT_DYNAMIC_DAMPING: f32 = 0.5;
pub const DEFAULT_COLLIDER_FRICTION: f32 = 0.7;
pub const DEFAULT_COLLIDER_CONTACT_SKIN: f32 = 0.02;
pub const DEFAULT_KCC_OFFSET: f32 = 0.01;
pub const DEFAULT_GROUND_SNAP_DISTANCE: f32 = 0.05;

impl PhysicsWorld {
    /// Creates a new `PhysicsWorld` with standard gravity and simulation settings.
    pub fn new() -> Self {
        let integration_parameters = IntegrationParameters {
            num_solver_iterations: DEFAULT_PHYSICS_SOLVER_ITERATIONS,
            ..Default::default()
        };

        Self {
            gravity: Vec3::new(0.0, -9.81, 0.0),
            integration_parameters,
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: IslandManager::new(),
            broad_phase: BroadPhaseBvh::new(),
            narrow_phase: NarrowPhase::new(),
            rigid_body_set: RigidBodySet::new(),
            collider_set: ColliderSet::new(),
            impulse_joint_set: ImpulseJointSet::new(),
            multibody_joint_set: MultibodyJointSet::new(),
            soft_body_set: SoftBodySet::new(),
            ccd_solver: CCDSolver::new(),
            entity_to_collider_scale: HashMap::new(),
            entity_to_body: HashMap::new(),
            body_to_entity: HashMap::new(),
            scratch_to_remove: Vec::with_capacity(32),
            scratch_dirty_to_clear: Vec::with_capacity(64),
            scratch_active_entities: Vec::with_capacity(64),
        }
    }

    /// Resets and clears all physics simulation state, rigid bodies, colliders, and entity mappings.
    pub fn clear(&mut self) {
        self.rigid_body_set = RigidBodySet::new();
        self.collider_set = ColliderSet::new();
        self.island_manager = IslandManager::new();
        self.broad_phase = BroadPhaseBvh::new();
        self.narrow_phase = NarrowPhase::new();
        self.impulse_joint_set = ImpulseJointSet::new();
        self.multibody_joint_set = MultibodyJointSet::new();
        self.soft_body_set = SoftBodySet::new();
        self.ccd_solver = CCDSolver::new();
        self.entity_to_collider_scale.clear();
        self.entity_to_body.clear();
        self.body_to_entity.clear();
        self.scratch_to_remove.clear();
        self.scratch_dirty_to_clear.clear();
    }

    /// Incrementally removes a single entity's rigidbody, attached colliders, joints, and cached
    /// scale metadata without resetting the rest of the simulation world.
    ///
    /// Returns `true` when any physics state was removed for `entity`.
    pub(crate) fn remove_entity_state(&mut self, entity: Entity) -> bool {
        let had_scale = self.entity_to_collider_scale.remove(&entity).is_some();
        let Some(handle) = self.entity_to_body.remove(&entity) else {
            return had_scale;
        };
        self.body_to_entity.remove(&handle);
        self.rigid_body_set.remove(
            handle,
            &mut self.island_manager,
            &mut self.collider_set,
            &mut self.impulse_joint_set,
            &mut self.multibody_joint_set,
            &mut self.soft_body_set,
            true,
        );
        true
    }

    /// Incrementally removes physics bodies, colliders, impulse/multibody joints, and scale cache
    /// entries belonging strictly to `despawned` entities (preserving all other open `Additive`
    /// scenes untouched).
    ///
    /// Returns the number of entities for which physics state was removed.
    pub fn remove_despawned_entities(&mut self, despawned: &[Entity]) -> usize {
        let mut removed = 0usize;
        for &entity in despawned {
            if self.remove_entity_state(entity) {
                removed += 1;
            }
        }
        removed
    }

    fn with_body_checked(
        &mut self,
        entity: Entity,
        vec: Vec3,
        dynamic_only: bool,
        apply: impl FnOnce(&mut rapier3d::dynamics::RigidBody, Vec3),
    ) {
        if !vec.is_finite() {
            return;
        }
        if let Some(&handle) = self.entity_to_body.get(&entity)
            && let Some(body) = self.rigid_body_set.get_mut(handle)
            && (!dynamic_only || body.is_dynamic())
        {
            apply(body, vec);
        }
    }

    /// Applies a linear impulse to the dynamic rigid body associated with the given entity.
    ///
    /// Wakes up sleeping rigid bodies and immediately applies physical momentum.
    pub fn apply_impulse(&mut self, entity: Entity, impulse: Vec3) {
        self.with_body_checked(entity, impulse, true, |body, v| body.apply_impulse(v, true));
    }

    /// Accumulates a continuous world-space force on a dynamic rigid body for the next step.
    ///
    /// Ignores non-finite vectors and non-dynamic bodies safely.
    pub fn add_force(&mut self, entity: Entity, force: Vec3) {
        self.with_body_checked(entity, force, true, |body, v| body.add_force(v, true));
    }

    /// Sets linear velocity (`m/s`) directly on a dynamic or kinematic-velocity rigid body.
    ///
    /// Ignores non-finite vectors safely.
    pub fn set_linear_velocity(&mut self, entity: Entity, velocity: Vec3) {
        self.with_body_checked(entity, velocity, false, |body, v| body.set_linvel(v, true));
    }

    /// Sets angular velocity (`rad/s`) directly on a dynamic or kinematic-velocity rigid body.
    ///
    /// Ignores non-finite vectors safely.
    pub fn set_angular_velocity(&mut self, entity: Entity, angular_velocity: Vec3) {
        self.with_body_checked(entity, angular_velocity, false, |body, v| {
            body.set_angvel(v, true);
        });
    }

    /// Performs one physics simulation step, processes collision and sensor events,
    /// broadcasts events to the DynamicEventBus, and synchronizes positions/velocities with the ECS world.
    pub fn step<'a, F>(
        &mut self,
        world: &mut World,
        get_mesh_data: F,
        delta_time: f32,
        event_bus: &mut ae_core::events::DynamicEventBus,
    ) where
        F: Fn(AssetHandle) -> Option<(&'a [[f32; 3]], &'a [u32])>,
    {
        // Ensure simulation parameters match the requested time step
        self.integration_parameters.dt = delta_time;

        // Update hierarchy transforms so GlobalTransform is 100% current for all parent-child entities
        ae_transform::update_hierarchy_transforms(world);

        // 1. Sync ECS state to simulator
        self.sync_ecs_to_physics(world, get_mesh_data);

        // 2. Setup event collector for collision and trigger events
        let (collision_send, collision_recv) = std::sync::mpsc::channel();
        let (contact_force_send, _contact_force_recv) = std::sync::mpsc::channel();
        let (soft_body_tear_send, _soft_body_tear_recv) = std::sync::mpsc::channel();
        let event_handler =
            ChannelEventCollector::new(collision_send, contact_force_send, soft_body_tear_send);

        // 3. Step the simulator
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
            &super::hooks::WallSlideHooks3D,
            &event_handler,
        );

        // Clamp dynamic rigid body velocities to prevent numerical singularities or cosmic impulses
        const MAX_LINEAR_SPEED: f32 = 500.0;
        const MAX_ANGULAR_SPEED: f32 = 100.0;
        for (_, body) in self.rigid_body_set.iter_mut() {
            if body.is_dynamic() {
                let linvel = body.linvel();
                let lin_speed = linvel.length();
                if lin_speed > MAX_LINEAR_SPEED || lin_speed.is_nan() {
                    let clamped = if lin_speed.is_nan() || lin_speed < 1e-4 {
                        Vec3::ZERO
                    } else {
                        linvel * (MAX_LINEAR_SPEED / lin_speed)
                    };
                    body.set_linvel(clamped, false);
                }

                let angvel = body.angvel();
                let ang_speed = angvel.length();
                if ang_speed > MAX_ANGULAR_SPEED || ang_speed.is_nan() {
                    let clamped = if ang_speed.is_nan() || ang_speed < 1e-4 {
                        Vec3::ZERO
                    } else {
                        angvel * (MAX_ANGULAR_SPEED / ang_speed)
                    };
                    body.set_angvel(clamped, false);
                }
            }
        }

        // 4. Process physics events and broadcast to DynamicEventBus
        while let Ok(event) = collision_recv.try_recv() {
            match event {
                CollisionEvent::Started(h1, h2, flags) => {
                    let parent_1 = self.collider_set.get(h1).and_then(|c| c.parent());
                    let parent_2 = self.collider_set.get(h2).and_then(|c| c.parent());
                    let entity_a = parent_1.and_then(|p| self.body_to_entity.get(&p)).copied();
                    let entity_b = parent_2.and_then(|p| self.body_to_entity.get(&p)).copied();

                    if let (Some(ea), Some(eb)) = (entity_a, entity_b) {
                        if flags.contains(CollisionEventFlags::SENSOR) {
                            event_bus.send(ae_core::events::TriggerEnter {
                                entity_a: ea,
                                entity_b: eb,
                            });
                        } else {
                            let mut contact_point = None;
                            let mut normal = None;
                            if let Some(pair) = self.narrow_phase.contact_pair(h1, h2) {
                                for manifold in pair.manifolds() {
                                    let n = manifold.data.normal;
                                    normal = Some([n.x, n.y, n.z]);
                                    if let Some(pt) = manifold.data.solver_contacts.first() {
                                        // In Rapier 0.35+, solver contacts store body/collider local anchors.
                                        // Transform anchor1 to world space using the first collider's global pose.
                                        let p = if let Some(c1) = self.collider_set.get(h1) {
                                            c1.position() * pt.anchor1
                                        } else {
                                            pt.anchor1
                                        };
                                        contact_point = Some([p.x, p.y, p.z]);
                                        break;
                                    }
                                }
                            }

                            event_bus.send(ae_core::events::CollisionEnter::with_details(
                                ea,
                                eb,
                                contact_point,
                                normal,
                                1.0,
                            ));
                        }
                    }
                }
                CollisionEvent::Stopped(h1, h2, flags) => {
                    let parent_1 = self.collider_set.get(h1).and_then(|c| c.parent());
                    let parent_2 = self.collider_set.get(h2).and_then(|c| c.parent());
                    let entity_a = parent_1.and_then(|p| self.body_to_entity.get(&p)).copied();
                    let entity_b = parent_2.and_then(|p| self.body_to_entity.get(&p)).copied();

                    if let (Some(ea), Some(eb)) = (entity_a, entity_b) {
                        if flags.contains(CollisionEventFlags::SENSOR) {
                            event_bus.send(ae_core::events::TriggerExit {
                                entity_a: ea,
                                entity_b: eb,
                            });
                        } else {
                            event_bus.send(ae_core::events::CollisionExit {
                                entity_a: ea,
                                entity_b: eb,
                            });
                        }
                    }
                }
            }
        }

        // 5. Sync simulator state back to ECS
        self.sync_physics_to_ecs(world);
    }

    /// Casts a 3D ray into the physics world and returns the closest hit collider information.
    pub fn raycast(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<RaycastHit> {
        self.raycast_filtered(origin, direction, max_distance, None, false)
    }

    /// Casts a 3D ray into the physics world with optional entity exclusion and sensor filtering.
    pub fn raycast_filtered(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        exclude_entity: Option<Entity>,
        exclude_sensors: bool,
    ) -> Option<RaycastHit> {
        let mut filter = QueryFilter::default();
        if exclude_sensors {
            filter = filter.exclude_sensors();
        }
        if let Some(excluded) = exclude_entity
            && let Some(&body_handle) = self.entity_to_body.get(&excluded)
        {
            filter = filter.exclude_rigid_body(body_handle);
        }

        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );

        let ray = Ray::new(
            Vec3::new(origin.x, origin.y, origin.z),
            Vec3::new(direction.x, direction.y, direction.z),
        );

        if let Some((handle, intersection)) =
            query_pipeline.cast_ray_and_get_normal(&ray, max_distance, true)
        {
            let collider = self.collider_set.get(handle)?;
            let body_handle = collider.parent()?;
            let entity = *self.body_to_entity.get(&body_handle)?;

            let hit_point = ray.point_at(intersection.time_of_impact);
            let normal = intersection.normal;

            Some(RaycastHit {
                entity,
                point: [hit_point.x, hit_point.y, hit_point.z],
                normal: [normal.x, normal.y, normal.z],
                distance: intersection.time_of_impact,
            })
        } else {
            None
        }
    }

    /// Returns all distinct entities whose colliders overlap a sphere at `center` with `radius`.
    ///
    /// Non-finite centers or non-positive/non-finite radii return an empty list safely. Results
    /// are deduplicated and sorted deterministically by entity bits.
    #[must_use]
    pub fn overlap_sphere(&self, center: Vec3, radius: f32, exclude_sensors: bool) -> Vec<Entity> {
        if !center.is_finite() || !radius.is_finite() || radius <= 0.0 {
            return Vec::new();
        }
        let mut filter = QueryFilter::default();
        if exclude_sensors {
            filter = filter.exclude_sensors();
        }
        let query_pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            filter,
        );
        let sphere = Ball::new(radius);
        let pose = Pose::from_translation(center);
        let mut entities = Vec::new();
        for (handle, _collider) in query_pipeline.intersect_shape(pose, &sphere) {
            if let Some(collider) = self.collider_set.get(handle)
                && let Some(body_handle) = collider.parent()
                && let Some(&entity) = self.body_to_entity.get(&body_handle)
            {
                entities.push(entity);
            }
        }
        entities.sort_by_key(|e| e.to_bits().get());
        entities.dedup();
        entities
    }
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}
