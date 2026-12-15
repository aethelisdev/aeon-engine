// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rapier2D -> ECS visual synchronization with render interpolation, parent-child tracking, and velocity write-back.

use ae_ecs::{Entity, World};
use ae_plugin_api::{GlobalTransform, Parent, Position, RigidBody2D, Rotation, Scale, Velocity2D};
use ae_transform::{cgmath, compose_local_matrix, matrix4_to_glam_trs};
use glam::Vec2;

use crate::determinism::sincos_f32;
use crate::sync::pose_tracker::normalize_angle_rad;
use crate::sync::scale_shear::decompose_planar_matrix;
use crate::world::Physics2DWorld;

impl Physics2DWorld {
    /// Captures pre-step poses into `interp_poses` before advancing Rapier2D.
    pub(crate) fn snapshot_prev_interp_poses(&mut self) {
        for (&entity_bits, entry) in &mut self.ecs_sync.pose_tracker.interp_poses {
            entry.prev_pos = entry.curr_pos;
            entry.prev_angle = entry.curr_angle;
            if let Some(&handle) = self.ecs_sync.entity_to_body.get(&entity_bits)
                && let Some(rb) = self.rigid_body_set.get(handle)
            {
                entry.prev_pos = rb.translation();
                entry.prev_angle = normalize_angle_rad(rb.rotation().angle());
            }
        }
    }

    /// Updates `interp_poses.curr_*` after a Rapier2D step finishes.
    pub(crate) fn snapshot_curr_interp_poses(&mut self) {
        for (&entity_bits, entry) in &mut self.ecs_sync.pose_tracker.interp_poses {
            if let Some(&handle) = self.ecs_sync.entity_to_body.get(&entity_bits)
                && let Some(rb) = self.rigid_body_set.get(handle)
            {
                entry.curr_pos = rb.translation();
                entry.curr_angle = normalize_angle_rad(rb.rotation().angle());
            }
        }
    }

    /// Writes simulated (or visually interpolated/extrapolated) 2D rigid body transforms and
    /// velocities back to ECS, propagating `GlobalTransform` onto descendant entities and updating
    /// `last_written_visual_pose` for both parents and descendants to avoid false teleports.
    pub fn sync_physics_to_ecs(&mut self, ecs: &mut World, render_alpha: f32, extrapolate_dt: f32) {
        let mut parent_edges: Vec<(u64, Entity)> = Vec::new();
        for (child, parent) in ecs.query::<(Entity, &Parent)>().iter() {
            parent_edges.push((parent.0.to_bits().get(), child));
        }
        parent_edges.sort_unstable_by_key(|(p, c)| (*p, c.to_bits().get()));

        let mut bodies = std::mem::take(&mut self.ecs_sync.scratch_children_queue);
        bodies.clear();
        for &entity_bits in self.ecs_sync.entity_to_body.keys() {
            if let Some(entity) = Entity::from_bits(entity_bits)
                && ecs.contains(entity)
            {
                bodies.push(entity);
            }
        }

        for &entity in &bodies {
            let entity_bits = entity.to_bits().get();
            let Some(&handle) = self.ecs_sync.entity_to_body.get(&entity_bits) else {
                continue;
            };
            let Some(rb) = self.rigid_body_set.get(handle) else {
                continue;
            };
            let Ok(rb_cfg) = ecs.get_copied::<RigidBody2D>(entity) else {
                continue;
            };
            if !rb.is_dynamic() && !rb.is_kinematic() {
                continue;
            }

            let linvel = rb.linvel();
            let angvel = rb.angvel();
            let fallback_pose =
                crate::sync::pose_tracker::InterpBodyPose2D::from_rapier_pose(rb.position());
            let interp = self
                .ecs_sync
                .pose_tracker
                .interp_poses
                .get(&entity_bits)
                .copied()
                .unwrap_or(fallback_pose);

            let (vis_pos, vis_angle) = interp.sample_visual(
                rb_cfg.interpolation,
                render_alpha,
                linvel,
                angvel,
                extrapolate_dt,
            );

            let (local_pos, local_angle) = world_pose_to_local(ecs, entity, vis_pos, vis_angle);

            if let Ok(pos) = ecs.get_mut::<Position>(entity) {
                pos.x = local_pos.x;
                pos.y = local_pos.y;
            }
            if let Ok(rot) = ecs.get_mut::<Rotation>(entity) {
                let (s, c) = sincos_f32(local_angle * 0.5);
                rot.x = 0.0;
                rot.y = 0.0;
                rot.z = s;
                rot.w = c;
            }

            let world_mat = compose_world_2d_matrix(ecs, entity, vis_pos, vis_angle);
            if let Ok(gt) = ecs.get_mut::<GlobalTransform>(entity) {
                gt.0 = world_mat;
            } else {
                let _ = ecs.insert_one(entity, GlobalTransform(world_mat));
            }
            let recorded = decompose_planar_matrix(&world_mat)
                .map(|tf| (tf.position, tf.angle_rad))
                .unwrap_or((vis_pos, vis_angle));
            self.ecs_sync
                .pose_tracker
                .record_visual_pose(entity_bits, recorded.0, recorded.1);

            if let Ok(vel) = ecs.get_mut::<Velocity2D>(entity) {
                vel.linear = [linvel.x, linvel.y];
                vel.angular = angvel;
            }
            self.ecs_sync
                .pose_tracker
                .record_velocity(entity_bits, linvel, angvel);

            self.propagate_child_visual_transforms(ecs, entity_bits, &world_mat, &parent_edges);
        }

        bodies.clear();
        self.ecs_sync.scratch_children_queue = bodies;
    }

    fn propagate_child_visual_transforms(
        &mut self,
        ecs: &mut World,
        parent_bits: u64,
        parent_world_mat: &cgmath::Matrix4<f32>,
        parent_edges: &[(u64, Entity)],
    ) {
        let mut stack: Vec<(u64, cgmath::Matrix4<f32>)> = vec![(parent_bits, *parent_world_mat)];
        let mut visited_count = 0usize;

        while let Some((curr_parent_bits, curr_parent_mat)) = stack.pop() {
            visited_count += 1;
            if visited_count > 4096 {
                break;
            }
            let start = parent_edges.partition_point(|(p, _)| *p < curr_parent_bits);
            let mut idx = start;
            while idx < parent_edges.len() && parent_edges[idx].0 == curr_parent_bits {
                let child = parent_edges[idx].1;
                idx += 1;
                if !ecs.contains(child) {
                    continue;
                }
                let child_bits = child.to_bits().get();
                // Skip children that own their own rigid body (handled independently).
                if self.ecs_sync.entity_to_body.contains_key(&child_bits) {
                    continue;
                }

                let local_mat = compose_local_matrix(
                    ecs.get_copied::<Position>(child).ok(),
                    ecs.get_copied::<Rotation>(child).ok(),
                    ecs.get_copied::<Scale>(child).ok(),
                );
                let child_world_mat = curr_parent_mat * local_mat;
                if let Ok(gt) = ecs.get_mut::<GlobalTransform>(child) {
                    gt.0 = child_world_mat;
                } else {
                    let _ = ecs.insert_one(child, GlobalTransform(child_world_mat));
                }

                if let Some(child_tf) = decompose_planar_matrix(&child_world_mat) {
                    self.ecs_sync.pose_tracker.record_visual_pose(
                        child_bits,
                        child_tf.position,
                        child_tf.angle_rad,
                    );
                }

                stack.push((child_bits, child_world_mat));
            }
        }
    }
}

fn world_pose_to_local(
    ecs: &World,
    entity: Entity,
    world_pos: Vec2,
    world_angle: f32,
) -> (Vec2, f32) {
    let Ok(parent_ref) = ecs.get_copied::<Parent>(entity) else {
        return (world_pos, world_angle);
    };
    let Ok(parent_gt) = ecs.get_copied::<GlobalTransform>(parent_ref.0) else {
        return (world_pos, world_angle);
    };
    use ae_transform::cgmath::SquareMatrix;
    let Some(inv_parent) = parent_gt.0.invert() else {
        return (world_pos, world_angle);
    };
    let z = ecs.get_copied::<Position>(entity).map_or(0.0, |p| p.z);
    let p_world = cgmath::Vector4::new(world_pos.x, world_pos.y, z, 1.0);
    let p_local = inv_parent * p_world;

    let parent_planar = decompose_planar_matrix(&parent_gt.0).unwrap_or_default();
    let local_angle = normalize_angle_rad(world_angle - parent_planar.angle_rad);
    (Vec2::new(p_local.x, p_local.y), local_angle)
}

fn compose_world_2d_matrix(
    ecs: &World,
    entity: Entity,
    world_pos: Vec2,
    world_angle: f32,
) -> cgmath::Matrix4<f32> {
    let z = ecs.get_copied::<Position>(entity).map_or(0.0, |p| p.z);
    let (sx, sy, sz) = if let Ok(gt) = ecs.get_copied::<GlobalTransform>(entity) {
        let (_, _, s) = matrix4_to_glam_trs(gt.0);
        (s.x, s.y, s.z)
    } else if let Ok(s) = ecs.get_copied::<Scale>(entity) {
        (s.x, s.y, s.z)
    } else {
        (1.0, 1.0, 1.0)
    };

    let (s, c) = sincos_f32(world_angle * 0.5);
    let rot_q = glam::Quat::from_xyzw(0.0, 0.0, s, c);
    let mat = glam::Mat4::from_scale_rotation_translation(
        glam::Vec3::new(sx, sy, sz),
        rot_q,
        glam::Vec3::new(world_pos.x, world_pos.y, z),
    );
    cgmath::Matrix4::from(mat.to_cols_array_2d())
}
