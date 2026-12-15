// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

/// AE Physics — Rapier3D to ECS synchronization module.
use ae_ecs::World;
use ae_plugin_api::{CharacterController, Children, Position, Rotation, TransformDirty, Velocity};

use super::PhysicsWorld;

impl PhysicsWorld {
    /// Synchronizes updated positions and velocities from the Rapier simulation back to ECS components.
    ///
    /// Ignores Kinematic Character Controller (KCC) entities as their movement is managed by `move_character`.
    pub fn sync_physics_to_ecs(&mut self, world: &mut World) {
        let mut child_dirty = std::mem::take(&mut self.scratch_dirty_to_clear);
        child_dirty.clear();

        for (&entity, &handle) in &self.entity_to_body {
            if !world.contains(entity) {
                continue;
            }
            if let Some(body) = self.rigid_body_set.get(handle) {
                // Skip sleeping or non-dynamic bodies (Zero CPU cost for resting physics objects)
                if !body.is_dynamic() || body.is_sleeping() {
                    continue;
                }
                let is_kcc = world.has::<CharacterController>(entity);
                if !is_kcc {
                    let pose = body.position();
                    let translation = pose.translation;
                    let rotation = pose.rotation;

                    let (local_translation, local_rotation) = if let Ok(parent_ref) =
                        world.get_copied::<ae_plugin_api::Parent>(entity)
                    {
                        if let Ok(parent_gt) =
                            world.get_copied::<ae_plugin_api::GlobalTransform>(parent_ref.0)
                        {
                            use ae_transform::cgmath::SquareMatrix;
                            if let Some(inv_parent) = parent_gt.0.invert() {
                                let p_world = ae_transform::cgmath::Vector4::new(
                                    translation.x,
                                    translation.y,
                                    translation.z,
                                    1.0,
                                );
                                let p_local = inv_parent * p_world;
                                let (_, inv_r, _) = ae_transform::matrix4_to_glam_trs(inv_parent);
                                (
                                    glam::Vec3::new(p_local.x, p_local.y, p_local.z),
                                    inv_r * rotation,
                                )
                            } else {
                                (translation, rotation)
                            }
                        } else {
                            (translation, rotation)
                        }
                    } else {
                        (translation, rotation)
                    };

                    if let Ok(pos) = world.get_mut::<Position>(entity) {
                        pos.x = local_translation.x;
                        pos.y = local_translation.y;
                        pos.z = local_translation.z;
                    }
                    if let Ok(rot) = world.get_mut::<Rotation>(entity) {
                        rot.x = local_rotation.x;
                        rot.y = local_rotation.y;
                        rot.z = local_rotation.z;
                        rot.w = local_rotation.w;
                    }
                    let (sx, sy, sz) = world
                        .get_copied::<ae_plugin_api::Scale>(entity)
                        .map(|s| (s.x, s.y, s.z))
                        .unwrap_or((1.0, 1.0, 1.0));
                    if let Ok(gt) = world.get_mut::<ae_plugin_api::GlobalTransform>(entity) {
                        let glam_mat = glam::Mat4::from_scale_rotation_translation(
                            glam::Vec3::new(sx, sy, sz),
                            glam::Quat::from_xyzw(rotation.x, rotation.y, rotation.z, rotation.w),
                            glam::Vec3::new(translation.x, translation.y, translation.z),
                        );
                        gt.0 = ae_transform::cgmath::Matrix4::from(glam_mat.to_cols_array_2d());
                    }
                    let _ = world.inspect::<Children, _>(entity, |children| {
                        child_dirty.extend_from_slice(&children.0);
                    });
                    if body.is_dynamic()
                        && let Ok(vel) = world.get_mut::<Velocity>(entity)
                    {
                        let linvel = body.linvel();
                        vel.x = linvel.x;
                        vel.y = linvel.y;
                        vel.z = linvel.z;
                    }
                }
            }
        }

        for &child in &child_dirty {
            if world.contains(child) {
                let _ = world.insert_one(child, TransformDirty);
            }
        }
        self.scratch_dirty_to_clear = child_dirty;
    }

    /// Force-resets all Rapier3D rigid body positions and velocities from current ECS transforms.
    ///
    /// Useful when toggling Play/Edit mode or restoring scene backups.
    pub fn reset_simulation_poses(&mut self, world: &mut World) {
        use glam::Vec3;
        use rapier3d::math::Pose;

        // Recompute world-space transforms for all entities in scene before resetting physics poses
        ae_transform::update_hierarchy_transforms(world);

        for (&entity, &handle) in &self.entity_to_body {
            let (world_pos, world_rot) =
                if let Ok(gt) = world.get_copied::<ae_plugin_api::GlobalTransform>(entity) {
                    let (trans, rot, _scale) = ae_transform::matrix4_to_glam_trs(gt.0);
                    (trans, rot)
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
                    (pos_comp, rot_comp)
                };

            let vel_comp = world.get_copied::<Velocity>(entity).unwrap_or(Velocity {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            });
            let final_pose = Pose::from_parts(world_pos, world_rot);

            if let Some(body) = self.rigid_body_set.get_mut(handle) {
                body.set_position(final_pose, true);
                body.set_linvel(Vec3::new(vel_comp.x, vel_comp.y, vel_comp.z), true);
                body.set_angvel(Vec3::ZERO, true);
            }
        }
    }
}
