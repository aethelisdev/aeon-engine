// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use ae_ecs::{Entity, World};
/// AE Physics — ECS to Rapier3D synchronization module.
use ae_plugin_api::{
    AssetHandle, CharacterController, Collider, ColliderShape, ModelId, Position, RigidBody,
    RigidBodyType, Rotation, Scale, Shape, TransformDirty, Velocity,
};
use glam::Vec3;
use rapier3d::prelude::*;

use super::PhysicsWorld;

impl PhysicsWorld {
    /// Synchronizes ECS entities having `RigidBody` or `Collider` components to the Rapier simulation.
    ///
    /// Automatically spawns, updates, or deletes physical bodies in the Rapier world.
    /// Resolves mesh data for `Trimesh` and `ConvexHull` colliders using `get_mesh_data`.
    /// Includes the Upward Depenetration Guard for initial dynamic spawns.
    pub fn sync_ecs_to_physics<'a, F>(&mut self, world: &mut World, get_mesh_data: F)
    where
        F: Fn(AssetHandle) -> Option<(&'a [[f32; 3]], &'a [u32])>,
    {
        // 1. Remove deleted entities from simulation
        self.scratch_to_remove.clear();
        for &entity in self.entity_to_body.keys() {
            let is_active = world.has::<RigidBody>(entity)
                || world.has::<Collider>(entity)
                || world.has::<CharacterController>(entity);
            if !world.contains(entity) || !is_active {
                self.scratch_to_remove.push(entity);
            }
        }
        for i in 0..self.scratch_to_remove.len() {
            let entity = self.scratch_to_remove[i];
            self.remove_entity_state(entity);
        }

        // 2. Add or update active bodies
        // Reuse persistent scratch buffer capacity to eliminate heap allocations in hot loop
        self.scratch_active_entities.clear();
        for (entity, (rb, col, ctrl)) in world
            .query::<(
                Entity,
                (
                    Option<&ae_plugin_api::RigidBody>,
                    Option<&ae_plugin_api::Collider>,
                    Option<&ae_plugin_api::CharacterController>,
                ),
            )>()
            .iter()
        {
            if rb.is_some() || col.is_some() || ctrl.is_some() {
                self.scratch_active_entities
                    .push((entity, rb.copied(), col.copied()));
            }
        }

        for i in 0..self.scratch_active_entities.len() {
            let (entity, rb_comp, col_comp) = self.scratch_active_entities[i];
            let (world_pos, world_rot, scale_comp) =
                if let Ok(gt) = world.get_copied::<ae_plugin_api::GlobalTransform>(entity) {
                    let (trans, rot, scale) = ae_transform::matrix4_to_glam_trs(gt.0);
                    (trans, rot, [scale.x, scale.y, scale.z])
                } else {
                    use ae_transform::ToGlam;
                    let pos_comp = world
                        .get_copied::<Position>(entity)
                        .map(|p| p.to_glam())
                        .unwrap_or(glam::Vec3::ZERO);
                    let rot_comp = world
                        .get_copied::<Rotation>(entity)
                        .map(|r| r.to_glam())
                        .unwrap_or(glam::Quat::IDENTITY);
                    let scale_comp = world
                        .get_copied::<Scale>(entity)
                        .map(|s| [s.x, s.y, s.z])
                        .unwrap_or([1.0, 1.0, 1.0]);
                    (pos_comp, rot_comp, scale_comp)
                };

            let vel_comp = world.get_copied::<Velocity>(entity).unwrap_or(Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            });
            let is_dirty = world.has::<TransformDirty>(entity);

            let is_kcc = world.has::<CharacterController>(entity);
            let pose = Pose::from_parts(world_pos, world_rot);

            if let Some(&handle) = self.entity_to_body.get(&entity) {
                // Body already exists - update it if dirty or if settings changed
                if let Some(body) = self.rigid_body_set.get_mut(handle) {
                    if is_kcc {
                        if is_dirty {
                            body.set_next_kinematic_position(pose);
                        }
                    } else if body.is_kinematic() {
                        let pos_diff = (body.position().translation - pose.translation).length();
                        let r1 = body.position().rotation;
                        let r2 = pose.rotation;
                        let rot_diff =
                            1.0 - (r1.w * r2.w + r1.x * r2.x + r1.y * r2.y + r1.z * r2.z).abs();
                        if pos_diff > 1e-4 || rot_diff > 1e-5 || is_dirty {
                            body.set_next_kinematic_position(pose);
                        }
                    } else if body.is_fixed() {
                        let pos_diff = (body.position().translation - pose.translation).length();
                        let r1 = body.position().rotation;
                        let r2 = pose.rotation;
                        // Dot-product quaternion distance: handles double-cover (q and -q represent
                        // the same rotation), so .abs() prevents false positives on sign flips.
                        let rot_diff =
                            1.0 - (r1.w * r2.w + r1.x * r2.x + r1.y * r2.y + r1.z * r2.z).abs();
                        if pos_diff > 1e-4 || rot_diff > 1e-5 {
                            body.set_position(pose, false);
                        }
                    } else if body.is_dynamic() && is_dirty {
                        body.set_position(pose, true);
                        body.set_linvel(Vec3::new(vel_comp.x, vel_comp.y, vel_comp.z), true);
                        body.set_angvel(Vec3::ZERO, true);
                        body.wake_up(true);
                    }

                    let expected_type = if is_kcc {
                        rapier3d::prelude::RigidBodyType::KinematicPositionBased
                    } else if let Some(rb) = rb_comp {
                        match rb.body_type {
                            RigidBodyType::Static => rapier3d::prelude::RigidBodyType::Fixed,
                            RigidBodyType::Dynamic => rapier3d::prelude::RigidBodyType::Dynamic,
                            RigidBodyType::Kinematic => {
                                rapier3d::prelude::RigidBodyType::KinematicPositionBased
                            }
                        }
                    } else {
                        rapier3d::prelude::RigidBodyType::Fixed
                    };

                    if body.body_type() != expected_type {
                        body.set_body_type(expected_type, true);
                    }

                    if let Some(rb) = rb_comp
                        && (body.gravity_scale() - rb.gravity_scale).abs() > 1e-4
                    {
                        body.set_gravity_scale(rb.gravity_scale, true);
                    }

                    let target_sensor = col_comp.map(|c| c.is_sensor).unwrap_or(false);
                    let (target_friction, target_restitution) = if let Ok(mat) =
                        world.get_copied::<ae_plugin_api::PhysicsMaterial>(entity)
                    {
                        (mat.friction, mat.restitution)
                    } else {
                        (
                            col_comp.map(|c| c.friction).unwrap_or(0.7),
                            col_comp.map(|c| c.restitution).unwrap_or(0.0),
                        )
                    };

                    let mut needs_rebuild = body.colliders().is_empty();

                    if !needs_rebuild {
                        if let Some(&c_h) = body.colliders().first() {
                            if let Some(c) = self.collider_set.get_mut(c_h) {
                                if c.is_sensor() != target_sensor {
                                    needs_rebuild = true;
                                } else {
                                    c.set_friction(target_friction);
                                    c.set_friction_combine_rule(CoefficientCombineRule::Multiply);
                                    c.set_restitution(target_restitution);
                                    c.set_restitution_combine_rule(CoefficientCombineRule::Average);
                                    if body.is_dynamic() && !target_sensor {
                                        c.set_active_hooks(
                                            c.active_hooks() | ActiveHooks::MODIFY_SOLVER_CONTACTS,
                                        );
                                    }

                                    let expected_shape_type = if is_kcc {
                                        Some(rapier3d::prelude::ShapeType::Capsule)
                                    } else if let Some(col) = col_comp {
                                        match col.shape {
                                            ColliderShape::Box { .. } => {
                                                Some(rapier3d::prelude::ShapeType::Cuboid)
                                            }
                                            ColliderShape::Sphere { .. } => {
                                                Some(rapier3d::prelude::ShapeType::Ball)
                                            }
                                            ColliderShape::Capsule { .. } => {
                                                Some(rapier3d::prelude::ShapeType::Capsule)
                                            }
                                            ColliderShape::Trimesh => {
                                                if matches!(
                                                    rb_comp.map(|r| r.body_type),
                                                    Some(RigidBodyType::Dynamic)
                                                ) {
                                                    Some(rapier3d::prelude::ShapeType::ConvexPolyhedron)
                                                } else {
                                                    Some(rapier3d::prelude::ShapeType::TriMesh)
                                                }
                                            }
                                            ColliderShape::ConvexHull => {
                                                Some(rapier3d::prelude::ShapeType::ConvexPolyhedron)
                                            }
                                        }
                                    } else if let Ok(shape) = world.get_copied::<Shape>(entity) {
                                        match shape {
                                            Shape::Sphere => {
                                                Some(rapier3d::prelude::ShapeType::Ball)
                                            }
                                            Shape::Cylinder | Shape::Capsule => {
                                                Some(rapier3d::prelude::ShapeType::Capsule)
                                            }
                                            _ => Some(rapier3d::prelude::ShapeType::Cuboid),
                                        }
                                    } else if world.has::<ModelId>(entity) {
                                        if matches!(
                                            rb_comp.map(|r| r.body_type),
                                            Some(RigidBodyType::Dynamic)
                                        ) {
                                            Some(rapier3d::prelude::ShapeType::ConvexPolyhedron)
                                        } else {
                                            Some(rapier3d::prelude::ShapeType::TriMesh)
                                        }
                                    } else {
                                        None
                                    };

                                    if let Some(exp_type) = expected_shape_type {
                                        if c.shape().shape_type() != exp_type {
                                            needs_rebuild = true;
                                        } else {
                                            if let Some(old_s) =
                                                self.entity_to_collider_scale.get(&entity)
                                            {
                                                let diff_x = (old_s[0] - scale_comp[0]).abs();
                                                let diff_y = (old_s[1] - scale_comp[1]).abs();
                                                let diff_z = (old_s[2] - scale_comp[2]).abs();
                                                if diff_x > 1e-3 || diff_y > 1e-3 || diff_z > 1e-3 {
                                                    needs_rebuild = true;
                                                }
                                            } else {
                                                needs_rebuild = true;
                                            }

                                            if !needs_rebuild && let Some(col) = col_comp {
                                                match col.shape {
                                                    ColliderShape::Box { half_extents } => {
                                                        if let Some(b) = c.shape().as_cuboid() {
                                                            let sx = scale_comp[0].abs().max(1e-4);
                                                            let sy = scale_comp[1].abs().max(1e-4);
                                                            let sz = scale_comp[2].abs().max(1e-4);
                                                            let expected = Vec3::new(
                                                                half_extents[0].abs().max(1e-4)
                                                                    * sx,
                                                                half_extents[1].abs().max(1e-4)
                                                                    * sy,
                                                                half_extents[2].abs().max(1e-4)
                                                                    * sz,
                                                            );
                                                            let diff =
                                                                (b.half_extents - expected).abs();
                                                            if diff.x > 1e-3
                                                                || diff.y > 1e-3
                                                                || diff.z > 1e-3
                                                            {
                                                                needs_rebuild = true;
                                                            }
                                                        }
                                                    }
                                                    ColliderShape::Sphere { radius } => {
                                                        if let Some(s) = c.shape().as_ball() {
                                                            let max_s = scale_comp[0]
                                                                .abs()
                                                                .max(scale_comp[1].abs())
                                                                .max(scale_comp[2].abs())
                                                                .max(1e-4);
                                                            let expected =
                                                                radius.abs().max(1e-4) * max_s;
                                                            if (s.radius - expected).abs() > 1e-3 {
                                                                needs_rebuild = true;
                                                            }
                                                        }
                                                    }
                                                    ColliderShape::Capsule {
                                                        half_height,
                                                        radius,
                                                        center_y,
                                                    } => {
                                                        if let Some(cap) = c.shape().as_capsule() {
                                                            let (expected_hh, expected_r) =
                                                                ColliderShape::scale_capsule_dimensions(
                                                                    half_height,
                                                                    radius,
                                                                    scale_comp,
                                                                );
                                                            let sy = if scale_comp[1].is_finite() {
                                                                scale_comp[1].abs().max(1e-4)
                                                            } else {
                                                                1.0
                                                            };
                                                            let expected_cy = if is_kcc {
                                                                world
                                                                    .get_copied::<CharacterController>(
                                                                        entity,
                                                                    )
                                                                    .map_or(center_y, |ctrl| {
                                                                        ctrl.center_y
                                                                    })
                                                            } else {
                                                                center_y
                                                            } * sy;
                                                            let actual_cy = c
                                                                .position_wrt_parent()
                                                                .map_or(0.0, |p| p.translation.y);
                                                            if (cap.half_height() - expected_hh)
                                                                .abs()
                                                                > 1e-3
                                                                || (cap.radius - expected_r).abs()
                                                                    > 1e-3
                                                                || (actual_cy - expected_cy).abs()
                                                                    > 1e-3
                                                            {
                                                                needs_rebuild = true;
                                                            }
                                                        }
                                                    }
                                                    _ => {}
                                                }
                                            } else if !needs_rebuild
                                                && is_kcc
                                                && let Ok(ctrl) =
                                                    world.get_copied::<CharacterController>(entity)
                                                && let Some(cap) = c.shape().as_capsule()
                                            {
                                                let expected_hh = ctrl.capsule_half_height();
                                                let expected_r = ctrl.radius.abs().max(1e-4);
                                                let actual_cy = c
                                                    .position_wrt_parent()
                                                    .map_or(0.0, |p| p.translation.y);
                                                if (cap.half_height() - expected_hh).abs() > 1e-3
                                                    || (cap.radius - expected_r).abs() > 1e-3
                                                    || (actual_cy - ctrl.center_y).abs() > 1e-3
                                                {
                                                    needs_rebuild = true;
                                                }
                                            }
                                        }
                                    } else {
                                        needs_rebuild = true;
                                    }
                                }
                            } else {
                                needs_rebuild = true;
                            }
                        } else {
                            needs_rebuild = true;
                        }
                    }

                    if needs_rebuild {
                        let col_builder = Self::build_collider_for_entity(
                            col_comp,
                            rb_comp,
                            is_kcc,
                            scale_comp,
                            entity,
                            world,
                            &get_mesh_data,
                        );

                        if let Some(cb) = col_builder {
                            let new_collider = cb.build();
                            self.entity_to_collider_scale.insert(entity, scale_comp);

                            let is_dynamic = body.is_dynamic();
                            let old_colliders: Vec<_> = body.colliders().to_vec();
                            for c_h in old_colliders {
                                self.collider_set.remove(
                                    c_h,
                                    &mut self.island_manager,
                                    &mut self.rigid_body_set,
                                    &mut self.soft_body_set,
                                    true,
                                );
                            }
                            self.collider_set.insert_with_parent(
                                new_collider,
                                handle,
                                &mut self.rigid_body_set,
                            );

                            // When collider dimensions are rebuilt (e.g. scale or shape edited in editor/runtime),
                            // zero out residual velocity to prevent cosmic depenetration impulses.
                            if is_dynamic && let Some(body) = self.rigid_body_set.get_mut(handle) {
                                body.set_linvel(Vec3::ZERO, true);
                                body.set_angvel(Vec3::ZERO, true);
                            }
                        }
                    }
                }
            } else {
                let is_kcc = world.has::<CharacterController>(entity);
                let mut builder = if is_kcc {
                    RigidBodyBuilder::kinematic_position_based()
                } else {
                    match rb_comp {
                        Some(rb) => match rb.body_type {
                            RigidBodyType::Static => RigidBodyBuilder::fixed(),
                            RigidBodyType::Dynamic => RigidBodyBuilder::dynamic()
                                .gravity_scale(rb.gravity_scale)
                                .additional_mass(rb.mass.max(1e-4))
                                .linear_damping(0.05)
                                .angular_damping(0.05)
                                .ccd_enabled(true),

                            RigidBodyType::Kinematic => {
                                RigidBodyBuilder::kinematic_position_based()
                            }
                        },
                        None => RigidBodyBuilder::fixed(),
                    }
                };

                let pose = Pose::from_parts(world_pos, world_rot);
                builder = builder.pose(pose).user_data(entity.to_bits().get() as u128);

                if is_kcc {
                    builder = builder.lock_rotations();
                } else {
                    builder = builder.linvel(Vec3::new(vel_comp.x, vel_comp.y, vel_comp.z));
                }

                let handle = self.rigid_body_set.insert(builder);
                self.entity_to_body.insert(entity, handle);
                self.body_to_entity.insert(handle, entity);

                let col_builder = Self::build_collider_for_entity(
                    col_comp,
                    rb_comp,
                    is_kcc,
                    scale_comp,
                    entity,
                    world,
                    &get_mesh_data,
                );

                if let Some(cb) = col_builder {
                    self.collider_set
                        .insert_with_parent(cb, handle, &mut self.rigid_body_set);
                    self.entity_to_collider_scale.insert(entity, scale_comp);
                }
            }

            // Remove TransformDirty flag after successfully syncing
            let _ = world.remove_one::<TransformDirty>(entity);
        }
    }

    /// Helper method that constructs a Rapier `ColliderBuilder` for an entity based on its explicit `Collider` component,
    /// [`CharacterController`] dimensions (taking precedence over `Shape` hints), or fallback inferred `Shape` / `ModelId`.
    fn build_collider_for_entity<'a, F>(
        col_comp: Option<Collider>,
        rb_comp: Option<RigidBody>,
        is_kcc: bool,
        scale_comp: [f32; 3],
        entity: Entity,
        world: &World,
        get_mesh_data: &F,
    ) -> Option<ColliderBuilder>
    where
        F: Fn(AssetHandle) -> Option<(&'a [[f32; 3]], &'a [u32])>,
    {
        if let Some(col) = col_comp {
            let effective_col =
                if matches!(rb_comp.map(|r| r.body_type), Some(RigidBodyType::Dynamic))
                    && matches!(col.shape, ColliderShape::Trimesh)
                {
                    Collider {
                        shape: ColliderShape::ConvexHull,
                        friction: col.friction,
                        restitution: col.restitution,
                        is_sensor: col.is_sensor,
                    }
                } else {
                    col
                };
            Some(Self::create_collider_builder(
                &effective_col,
                scale_comp,
                entity,
                world,
                get_mesh_data,
            ))
        } else if is_kcc {
            world
                .get_copied::<CharacterController>(entity)
                .ok()
                .map(|ctrl| {
                    ColliderBuilder::capsule_y(
                        ctrl.capsule_half_height(),
                        ctrl.radius.abs().max(1e-4),
                    )
                    .translation(Vec3::new(0.0, ctrl.center_y, 0.0))
                })
        } else if let Ok(shape) = world.get_copied::<Shape>(entity) {
            let fallback_col = match shape {
                Shape::Cube => Collider {
                    shape: ColliderShape::Box {
                        half_extents: [0.5, 0.5, 0.5],
                    },
                    friction: 0.7,
                    restitution: 0.0,
                    is_sensor: false,
                },
                Shape::Sphere => Collider {
                    shape: ColliderShape::Sphere { radius: 0.5 },
                    friction: 0.7,
                    restitution: 0.0,
                    is_sensor: false,
                },
                Shape::Cylinder | Shape::Capsule => Collider {
                    shape: ColliderShape::Capsule {
                        half_height: 0.15,
                        radius: 0.35,
                        center_y: 0.0,
                    },
                    friction: 0.7,
                    restitution: 0.0,
                    is_sensor: false,
                },
                _ => Collider {
                    shape: ColliderShape::Box {
                        half_extents: [0.5, 0.5, 0.5],
                    },
                    friction: 0.7,
                    restitution: 0.0,
                    is_sensor: false,
                },
            };
            Some(Self::create_collider_builder(
                &fallback_col,
                scale_comp,
                entity,
                world,
                get_mesh_data,
            ))
        } else if world.has::<ModelId>(entity) {
            let fallback_shape =
                if matches!(rb_comp.map(|r| r.body_type), Some(RigidBodyType::Dynamic)) {
                    ColliderShape::ConvexHull
                } else {
                    ColliderShape::Trimesh
                };
            let fallback_col = Collider {
                shape: fallback_shape,
                friction: 0.7,
                restitution: 0.0,
                is_sensor: false,
            };
            Some(Self::create_collider_builder(
                &fallback_col,
                scale_comp,
                entity,
                world,
                get_mesh_data,
            ))
        } else {
            None
        }
    }

    /// Internal helper method to build scaled Rapier ColliderBuilder structures.
    pub(super) fn create_collider_builder<'a, F>(
        col: &Collider,
        scale: [f32; 3],
        entity: Entity,
        world: &World,
        get_mesh_data: &F,
    ) -> ColliderBuilder
    where
        F: Fn(AssetHandle) -> Option<(&'a [[f32; 3]], &'a [u32])>,
    {
        let sx = scale[0].abs().max(1e-4);
        let sy = scale[1].abs().max(1e-4);
        let sz = scale[2].abs().max(1e-4);

        let col_builder = match col.shape {
            ColliderShape::Box { half_extents } => ColliderBuilder::cuboid(
                half_extents[0].abs().max(1e-4) * sx,
                half_extents[1].abs().max(1e-4) * sy,
                half_extents[2].abs().max(1e-4) * sz,
            ),
            ColliderShape::Sphere { radius } => {
                let s = sx.max(sy).max(sz);
                ColliderBuilder::ball(radius.abs().max(1e-4) * s)
            }
            ColliderShape::Capsule {
                half_height,
                radius,
                center_y,
            } => {
                let (scaled_half_height, scaled_radius) =
                    ColliderShape::scale_capsule_dimensions(half_height, radius, scale);
                let sy_safe = if sy.is_finite() { sy } else { 1.0 };
                let offset_y = if let Ok(ctrl) = world.get_copied::<CharacterController>(entity) {
                    ctrl.center_y
                } else {
                    center_y
                };
                ColliderBuilder::capsule_y(scaled_half_height, scaled_radius)
                    .translation(Vec3::new(0.0, offset_y * sy_safe, 0.0))
            }
            ColliderShape::Trimesh => {
                if let Ok(model_id) = world.get_copied::<ModelId>(entity) {
                    if let Some((vertices, indices)) = get_mesh_data(model_id.0) {
                        let triangles: Vec<[u32; 3]> = indices.as_chunks::<3>().0.to_vec();
                        let rapier_vertices: Vec<Vec3> = vertices
                            .iter()
                            .map(|v| Vec3::new(v[0] * sx, v[1] * sy, v[2] * sz))
                            .collect();
                        match ColliderBuilder::trimesh(rapier_vertices, triangles) {
                            Ok(b) => b,
                            Err(err) => {
                                log::warn!(
                                    "Failed to build trimesh collider for entity {:?}: {:?}",
                                    entity,
                                    err
                                );
                                ColliderBuilder::cuboid(0.5 * sx, 0.5 * sy, 0.5 * sz)
                            }
                        }
                    } else {
                        log::warn!(
                            "Trimesh collider requested but model asset data is missing or not loaded yet for entity {:?}",
                            entity
                        );
                        ColliderBuilder::cuboid(0.5 * sx, 0.5 * sy, 0.5 * sz)
                    }
                } else {
                    log::warn!(
                        "Trimesh collider requested but entity {:?} lacks ModelId component",
                        entity
                    );
                    ColliderBuilder::cuboid(0.5 * sx, 0.5 * sy, 0.5 * sz)
                }
            }
            ColliderShape::ConvexHull => {
                if let Ok(model_id) = world.get_copied::<ModelId>(entity) {
                    if let Some((vertices, _)) = get_mesh_data(model_id.0) {
                        let rapier_vertices: Vec<Vec3> = vertices
                            .iter()
                            .map(|v| Vec3::new(v[0] * sx, v[1] * sy, v[2] * sz))
                            .collect();
                        if let Some(builder) = ColliderBuilder::convex_hull(&rapier_vertices) {
                            builder
                        } else {
                            log::warn!("Failed to generate convex hull for entity {:?}", entity);
                            ColliderBuilder::cuboid(0.5 * sx, 0.5 * sy, 0.5 * sz)
                        }
                    } else {
                        log::warn!(
                            "Convex hull requested but model asset data is missing or not loaded yet for entity {:?}",
                            entity
                        );
                        ColliderBuilder::cuboid(0.5 * sx, 0.5 * sy, 0.5 * sz)
                    }
                } else {
                    log::warn!(
                        "Convex hull requested but entity {:?} lacks ModelId component",
                        entity
                    );
                    ColliderBuilder::cuboid(0.5 * sx, 0.5 * sy, 0.5 * sz)
                }
            }
        };

        let (friction, restitution) =
            if let Ok(mat) = world.get_copied::<ae_plugin_api::PhysicsMaterial>(entity) {
                (mat.friction, mat.restitution)
            } else {
                (col.friction, col.restitution)
            };

        let is_dynamic_body = !world.has::<CharacterController>(entity)
            && matches!(
                world.get_copied::<RigidBody>(entity).map(|r| r.body_type),
                Ok(RigidBodyType::Dynamic)
            );
        let active_hooks = if !col.is_sensor && is_dynamic_body {
            ActiveHooks::MODIFY_SOLVER_CONTACTS
        } else {
            ActiveHooks::empty()
        };

        col_builder
            .friction(friction)
            .friction_combine_rule(CoefficientCombineRule::Multiply)
            .restitution(restitution)
            .restitution_combine_rule(CoefficientCombineRule::Average)
            .sensor(col.is_sensor)
            .contact_skin(0.02)
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .active_hooks(active_hooks)
    }
}
