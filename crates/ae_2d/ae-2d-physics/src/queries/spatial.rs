// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `auto_sync_transforms` BVH synchronization and zero-allocation ray, shape, body, and overlap queries.

use ae_ecs::{Entity, World};
use ae_plugin_api::{Collider2D, ColliderShape2D, Physics2DSettings, RigidBody2D};
use glam::Vec2;
use rapier2d::parry::query::{ShapeCastOptions, intersection_test};
use rapier2d::parry::shape::SharedShape;
use rapier2d::prelude::{BoundingVolume, ColliderHandle, Pose, Ray, Rot2};

use crate::determinism::{atan2_f32, sincos_f32, sqrt_f32};
use crate::events::resolve_body_entity;
use crate::geometry::shapes::build_rapier_shape;
use crate::queries::types::{ContactFilter2D, Hit2D, OverlapHit2D, ShapeSweep2D};
use crate::sync::pose_tracker::Pose2Bits;
use crate::sync::scale_shear::resolve_entity_planar_transform;
use crate::sync::state::EcsSyncState2D;
use crate::world::Physics2DWorld;

impl Physics2DWorld {
    /// Synchronizes any external ECS transform edits (`Position`/`Rotation`/`GlobalTransform`)
    /// directly into `curr_isometry` and `BroadPhaseBvh::set_aabb` when `settings.auto_sync_transforms`
    /// is active (Spike-3 pattern; never invokes `PhysicsPipeline::step(dt = 0.0)`).
    pub fn prepare_queries(&mut self, ecs: &World, settings: &Physics2DSettings) {
        if !settings.auto_sync_transforms {
            return;
        }
        let mut candidates = std::mem::take(&mut self.ecs_sync.scratch_to_remove);
        candidates.clear();
        for (entity, _) in ecs.query::<(Entity, &RigidBody2D)>().iter() {
            candidates.push(entity.to_bits().get());
        }
        for (entity, _) in ecs.query::<(Entity, &Collider2D)>().iter() {
            candidates.push(entity.to_bits().get());
        }
        candidates.sort_unstable();
        candidates.dedup();

        for &bits in &candidates {
            let Some(entity) = Entity::from_bits(bits) else {
                continue;
            };
            let Some(tf) = resolve_entity_planar_transform(ecs, entity) else {
                continue;
            };
            let bits_now = Pose2Bits::from_pose(tf.position, tf.angle_rad);
            let changed = self
                .ecs_sync
                .pose_tracker
                .last_written_visual_pose
                .get(&bits)
                .is_some_and(|prev| *prev != bits_now);
            if !changed {
                continue;
            }
            if let Some(&rb_handle) = self.ecs_sync.entity_to_body.get(&bits)
                && let Some(rb) = self.rigid_body_set.get_mut(rb_handle)
            {
                let (s, c) = sincos_f32(tf.angle_rad);
                let pose = Pose::from_parts(tf.position, Rot2::from_cos_sin_unchecked(c, s));
                rb.set_position(pose, true);
                for &col_h in rb.colliders() {
                    self.ecs_sync.scratch_moved_colliders.push(col_h);
                }
                self.ecs_sync
                    .pose_tracker
                    .reset_on_teleport(bits, tf.position, tf.angle_rad);
                self.ecs_sync.teleport_count += 1;
            } else if let Some(meta) = self.ecs_sync.entity_to_collider.get(&bits).cloned()
                && meta.parent_body_entity_bits.is_none()
                && let Some(col) = self.collider_set.get_mut(meta.handle)
            {
                let (s, c) = sincos_f32(tf.angle_rad);
                let pose = Pose::from_parts(tf.position, Rot2::from_cos_sin_unchecked(c, s));
                col.set_position(pose);
                self.ecs_sync.scratch_moved_colliders.push(meta.handle);
                self.ecs_sync
                    .pose_tracker
                    .record_visual_pose(bits, tf.position, tf.angle_rad);
                self.ecs_sync.teleport_count += 1;
            }
        }
        candidates.clear();
        self.ecs_sync.scratch_to_remove = candidates;
        self.sync_moved_colliders_bvh();
    }

    /// Casts a ray against Rapier's authoritative `curr_isometry`, returning the closest valid hit.
    #[must_use]
    pub fn raycast_2d(
        &self,
        origin: Vec2,
        direction: Vec2,
        max_distance: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Option<Hit2D> {
        let mut scratch = Vec::new();
        self.raycast_all_2d_into(
            origin,
            direction,
            max_distance,
            filter,
            settings,
            &mut scratch,
        );
        scratch.into_iter().next()
    }

    /// Casts a line segment between `start` and `end`, returning the closest hit along the segment.
    #[must_use]
    pub fn linecast_2d(
        &self,
        start: Vec2,
        end: Vec2,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Option<Hit2D> {
        let delta = end - start;
        let len = crate::determinism::sqrt_f32(delta.length_squared());
        if !len.is_finite() || len <= 1e-6 {
            return None;
        }
        self.raycast_2d(start, delta / len, len, filter, settings)
    }

    /// Appends all valid hits along a ray into `out`, sorted deterministically by `(distance, entity)`.
    pub fn raycast_all_2d_into(
        &self,
        origin: Vec2,
        direction: Vec2,
        max_distance: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<Hit2D>,
    ) {
        out.clear();
        if !valid_ray_inputs(origin, direction, max_distance) {
            return;
        }
        let dir_norm = direction.normalize();
        let ray = Ray::new(origin, dir_norm);
        let start_in = filter.effective_start_in_colliders(settings);
        let pred = |handle: ColliderHandle, col: &rapier2d::prelude::Collider| {
            filter.matches_collider(
                handle,
                col,
                &self.rigid_body_set,
                &self.hooks,
                &self.ecs_sync,
                settings,
            ) && (start_in || !col.shape().contains_point(col.position(), origin))
        };
        let rapier_filter = filter.base_rapier_filter(settings).predicate(&pred);

        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            rapier_filter,
        );
        for (handle, col, hit) in pipeline.intersect_ray(ray, max_distance, true) {
            if !hit.time_of_impact.is_finite() {
                continue;
            }
            let normal = hit.normal;
            if !filter.matches_normal(normal) {
                continue;
            }
            let Some(col_ent) = resolve_collider_entity(&self.ecs_sync, handle) else {
                continue;
            };
            let point = ray.point_at(hit.time_of_impact);
            out.push(Hit2D {
                collider_entity: col_ent,
                body_entity: resolve_body_entity(col, &self.ecs_sync),
                point,
                normal,
                distance: hit.time_of_impact,
                fraction: (hit.time_of_impact / max_distance).clamp(0.0, 1.0),
                centroid: point,
                collider_handle: handle,
            });
        }
        sort_hits(out);
    }

    /// Convenience allocating variant returning all sorted raycast hits.
    #[must_use]
    pub fn raycast_all_2d(
        &self,
        origin: Vec2,
        direction: Vec2,
        max_distance: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Vec<Hit2D> {
        let mut out = Vec::new();
        self.raycast_all_2d_into(origin, direction, max_distance, filter, settings, &mut out);
        out
    }

    /// Sweeps a `ColliderShape2D` linearly and returns the earliest valid hit.
    #[must_use]
    pub fn shape_cast_2d(
        &self,
        shape: &ColliderShape2D,
        sweep: ShapeSweep2D,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Option<Hit2D> {
        let mut out = Vec::new();
        self.shape_cast_all_2d_into(shape, sweep, filter, settings, &mut out);
        out.into_iter().next()
    }

    /// Sweeps a circle linearly and returns the closest hit.
    #[must_use]
    pub fn circle_cast_2d(
        &self,
        origin: Vec2,
        radius: f32,
        direction: Vec2,
        max_distance: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Option<Hit2D> {
        self.shape_cast_2d(
            &ColliderShape2D::Circle {
                radius,
                edge_radius: 0.0,
            },
            ShapeSweep2D::new(origin, direction, max_distance),
            filter,
            settings,
        )
    }

    /// Sweeps an oriented box linearly and returns the closest hit.
    #[must_use]
    pub fn box_cast_2d(
        &self,
        half_extents: Vec2,
        sweep: ShapeSweep2D,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Option<Hit2D> {
        self.shape_cast_2d(
            &ColliderShape2D::Cuboid {
                half_extents: [half_extents.x, half_extents.y],
                edge_radius: 0.0,
            },
            sweep,
            filter,
            settings,
        )
    }

    /// Sweeps an oriented capsule linearly and returns the closest hit.
    #[must_use]
    pub fn capsule_cast_2d(
        &self,
        half_height: f32,
        radius: f32,
        horizontal: bool,
        sweep: ShapeSweep2D,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Option<Hit2D> {
        self.shape_cast_2d(
            &ColliderShape2D::Capsule {
                half_height,
                radius,
                horizontal,
                edge_radius: 0.0,
            },
            sweep,
            filter,
            settings,
        )
    }

    /// Sweeps `shape` linearly along `sweep.direction * sweep.max_distance` and appends all sorted hits into `out`.
    pub fn shape_cast_all_2d_into(
        &self,
        shape: &ColliderShape2D,
        sweep: ShapeSweep2D,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<Hit2D>,
    ) {
        out.clear();
        if !valid_ray_inputs(sweep.origin, sweep.direction, sweep.max_distance)
            || !sweep.angle_rad.is_finite()
        {
            return;
        }
        let Ok(rapier_shape) = build_rapier_shape(shape, Vec2::ONE) else {
            return;
        };
        let normalized_sweep = ShapeSweep2D {
            direction: sweep.direction.normalize(),
            ..sweep
        };
        self.cast_shared_shape_into(&rapier_shape, normalized_sweep, filter, settings, out);
    }

    /// Sweeps every collider owned by `body_entity` along `direction` (excluding own colliders),
    /// matching `Rigidbody2D.Cast` semantics without heap allocation when `out` is reused.
    pub fn cast_body_colliders_2d_into(
        &self,
        body_entity: Entity,
        direction: Vec2,
        max_distance: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<Hit2D>,
    ) {
        out.clear();
        if !valid_ray_inputs(Vec2::ZERO, direction, max_distance) {
            return;
        }
        let Some(rb_handle) = self.ecs_sync.body_handle(body_entity.to_bits().get()) else {
            return;
        };
        let Some(rb) = self.rigid_body_set.get(rb_handle) else {
            return;
        };
        let mut adjusted_filter = *filter;
        adjusted_filter.exclude_body = Some(body_entity);
        let dir_norm = direction.normalize();
        let mut scratch = Vec::new();
        for &col_h in rb.colliders() {
            let Some(col) = self.collider_set.get(col_h) else {
                continue;
            };
            if !col.is_enabled() {
                continue;
            }
            let pos = col.position();
            let sweep = ShapeSweep2D::new(pos.translation, dir_norm, max_distance)
                .with_angle(pos.rotation.angle());
            self.cast_shared_shape_into(
                col.shared_shape(),
                sweep,
                &adjusted_filter,
                settings,
                &mut scratch,
            );
            out.append(&mut scratch);
        }
        sort_hits(out);
    }

    /// Convenience allocating variant returning all sorted hits for `cast_body_colliders_2d_into`.
    #[must_use]
    pub fn cast_body_colliders_2d(
        &self,
        body_entity: Entity,
        direction: Vec2,
        max_distance: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Vec<Hit2D> {
        let mut out = Vec::new();
        self.cast_body_colliders_2d_into(
            body_entity,
            direction,
            max_distance,
            filter,
            settings,
            &mut out,
        );
        out
    }

    fn cast_shared_shape_into(
        &self,
        shape: &SharedShape,
        sweep: ShapeSweep2D,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<Hit2D>,
    ) {
        out.clear();
        let (s, c) = sincos_f32(sweep.angle_rad);
        let rot = Rot2::from_cos_sin_unchecked(c, s);
        let start_pose = Pose::from_parts(sweep.origin, rot);
        let end_pose = Pose::from_parts(sweep.origin + sweep.direction * sweep.max_distance, rot);
        let swept_aabb = shape
            .compute_aabb(&start_pose)
            .merged(&shape.compute_aabb(&end_pose));
        let start_in = filter.effective_start_in_colliders(settings);
        let rapier_filter = filter.base_rapier_filter(settings);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            rapier_filter,
        );
        let options = ShapeCastOptions {
            max_time_of_impact: sweep.max_distance,
            target_distance: 0.0,
            stop_at_penetration: true,
            compute_impact_geometry_on_penetration: true,
        };

        for (handle, col) in pipeline.intersect_aabb_conservative(swept_aabb) {
            if !filter.matches_collider(
                handle,
                col,
                &self.rigid_body_set,
                &self.hooks,
                &self.ecs_sync,
                settings,
            ) {
                continue;
            }
            if !start_in
                && intersection_test(&start_pose, shape.as_ref(), col.position(), col.shape())
                    .is_ok_and(|res| res.intersecting)
            {
                continue;
            }
            let Ok(Some(hit)) = rapier2d::parry::query::cast_shapes(
                col.position(),
                Vec2::ZERO,
                col.shape(),
                &start_pose,
                sweep.direction,
                shape.as_ref(),
                options,
            ) else {
                continue;
            };
            if !hit.time_of_impact.is_finite() {
                continue;
            }
            let world_normal = col.position().rotation * hit.normal1;
            if !filter.matches_normal(world_normal) {
                continue;
            }
            let Some(col_ent) = resolve_collider_entity(&self.ecs_sync, handle) else {
                continue;
            };
            let world_point = *col.position() * hit.witness1;
            out.push(Hit2D {
                collider_entity: col_ent,
                body_entity: resolve_body_entity(col, &self.ecs_sync),
                point: world_point,
                normal: world_normal,
                distance: hit.time_of_impact,
                fraction: (hit.time_of_impact / sweep.max_distance).clamp(0.0, 1.0),
                centroid: sweep.origin + sweep.direction * hit.time_of_impact,
                collider_handle: handle,
            });
        }
        sort_hits(out);
    }

    /// Returns the first collider overlapping `point` (deterministically ordered by entity).
    #[must_use]
    pub fn overlap_point_2d(
        &self,
        point: Vec2,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Option<OverlapHit2D> {
        let mut out = Vec::new();
        self.overlap_point_all_2d_into(point, filter, settings, &mut out);
        out.into_iter().next()
    }

    /// Appends all colliders overlapping `point` into `out`, sorted by `collider_entity`,
    /// returning the total number of matched colliders without truncation.
    pub fn overlap_point_all_2d_into(
        &self,
        point: Vec2,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<OverlapHit2D>,
    ) -> usize {
        out.clear();
        if !point.x.is_finite() || !point.y.is_finite() {
            return 0;
        }
        let rapier_filter = filter.base_rapier_filter(settings);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            rapier_filter,
        );
        for (handle, col) in pipeline.intersect_point(point) {
            if !filter.matches_collider(
                handle,
                col,
                &self.rigid_body_set,
                &self.hooks,
                &self.ecs_sync,
                settings,
            ) {
                continue;
            }
            if let Some(col_ent) = resolve_collider_entity(&self.ecs_sync, handle) {
                out.push(OverlapHit2D {
                    collider_entity: col_ent,
                    body_entity: resolve_body_entity(col, &self.ecs_sync),
                    collider_handle: handle,
                    is_sensor: col.is_sensor(),
                });
            }
        }
        out.sort_by_key(|h| h.collider_entity.to_bits().get());
        out.len()
    }

    /// Appends all colliders overlapping `shape` at `(position, angle_rad)` into `out`,
    /// sorted deterministically by ascending `collider_entity` without truncation.
    pub fn overlap_shape_2d_into(
        &self,
        shape: &ColliderShape2D,
        position: Vec2,
        angle_rad: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<OverlapHit2D>,
    ) -> usize {
        out.clear();
        if !position.x.is_finite() || !position.y.is_finite() || !angle_rad.is_finite() {
            return 0;
        }
        let Ok(rapier_shape) = build_rapier_shape(shape, Vec2::ONE) else {
            return 0;
        };
        let (s, c) = sincos_f32(angle_rad);
        let pose = Pose::from_parts(position, Rot2::from_cos_sin_unchecked(c, s));
        let rapier_filter = filter.base_rapier_filter(settings);
        let pipeline = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.rigid_body_set,
            &self.collider_set,
            rapier_filter,
        );
        for (handle, col) in pipeline.intersect_shape(pose, rapier_shape.as_ref()) {
            if !filter.matches_collider(
                handle,
                col,
                &self.rigid_body_set,
                &self.hooks,
                &self.ecs_sync,
                settings,
            ) {
                continue;
            }
            if let Some(col_ent) = resolve_collider_entity(&self.ecs_sync, handle) {
                out.push(OverlapHit2D {
                    collider_entity: col_ent,
                    body_entity: resolve_body_entity(col, &self.ecs_sync),
                    collider_handle: handle,
                    is_sensor: col.is_sensor(),
                });
            }
        }
        out.sort_by_key(|h| h.collider_entity.to_bits().get());
        out.len()
    }

    /// Zero-allocation helper checking all colliders overlapping a circle.
    pub fn overlap_circle_2d_into(
        &self,
        center: Vec2,
        radius: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<OverlapHit2D>,
    ) -> usize {
        self.overlap_shape_2d_into(
            &ColliderShape2D::Circle {
                radius,
                edge_radius: 0.0,
            },
            center,
            0.0,
            filter,
            settings,
            out,
        )
    }

    /// Zero-allocation helper checking all colliders overlapping an oriented box.
    pub fn overlap_box_2d_into(
        &self,
        center: Vec2,
        half_extents: Vec2,
        angle_rad: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<OverlapHit2D>,
    ) -> usize {
        self.overlap_shape_2d_into(
            &ColliderShape2D::Cuboid {
                half_extents: [half_extents.x, half_extents.y],
                edge_radius: 0.0,
            },
            center,
            angle_rad,
            filter,
            settings,
            out,
        )
    }

    /// Zero-allocation helper checking all colliders overlapping a world capsule segment `[p0, p1]`.
    pub fn overlap_capsule_2d_into(
        &self,
        p0: Vec2,
        p1: Vec2,
        radius: f32,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<OverlapHit2D>,
    ) -> usize {
        out.clear();
        if !p0.x.is_finite()
            || !p0.y.is_finite()
            || !p1.x.is_finite()
            || !p1.y.is_finite()
            || !radius.is_finite()
            || radius <= 0.0
        {
            return 0;
        }
        let delta = p1 - p0;
        let len_sq = delta.length_squared();
        let center = (p0 + p1) * 0.5;
        if len_sq <= 1e-12 {
            return self.overlap_circle_2d_into(center, radius, filter, settings, out);
        }
        let half_height = 0.5 * sqrt_f32(len_sq);
        let angle_rad = atan2_f32(delta.y, delta.x);
        self.overlap_shape_2d_into(
            &ColliderShape2D::Capsule {
                half_height,
                radius,
                horizontal: true,
                edge_radius: 0.0,
            },
            center,
            angle_rad,
            filter,
            settings,
            out,
        )
    }
}

#[inline]
fn valid_ray_inputs(origin: Vec2, direction: Vec2, max_distance: f32) -> bool {
    origin.x.is_finite()
        && origin.y.is_finite()
        && direction.x.is_finite()
        && direction.y.is_finite()
        && max_distance.is_finite()
        && max_distance > 0.0
        && direction.length_squared() > 1e-12
}

#[inline]
pub(crate) fn resolve_collider_entity(
    sync: &EcsSyncState2D,
    handle: ColliderHandle,
) -> Option<Entity> {
    sync.collider_to_entity
        .get(&handle.into_raw_parts())
        .copied()
        .and_then(Entity::from_bits)
}

#[inline]
fn sort_hits(hits: &mut [Hit2D]) {
    hits.sort_by(|a, b| {
        a.distance.total_cmp(&b.distance).then_with(|| {
            a.collider_entity
                .to_bits()
                .get()
                .cmp(&b.collider_entity.to_bits().get())
        })
    });
}
