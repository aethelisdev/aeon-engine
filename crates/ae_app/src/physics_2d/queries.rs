// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Zero-clone `Sync` bridge adapting [`ae_2d::physics::Physics2DWorld`] spatial queries onto
//! [`ae_scripting::Physics2DQueryBackend`] while script callbacks execute in `Mode2D`.

use ae_2d::physics::{
    ContactFilter2D, Hit2D, Physics2DDebugRay, Physics2DWorld, QuerySensorMode2D, ShapeSweep2D,
};
use ae_ecs::Entity;
use ae_physics::glam::Vec2;
use ae_plugin_api::Physics2DSettings;
use ae_scripting::{
    Physics2DOverlapHit, Physics2DQueryBackend, Physics2DQueryFilter, Physics2DRayHit,
};
use std::sync::Mutex;

const DEFAULT_DEBUG_RAY_TTL_FRAMES: u8 = 8;

/// Owned `(Physics2DWorld, Physics2DSettings)` pair temporarily swapped with
/// [`ae_2d::physics::PhysicsWorld2DSet::main_mut`] during script execution (`0` clones).
#[derive(Default)]
pub(super) struct Physics2DQueryContainer {
    pub world: Physics2DWorld,
    pub settings: Physics2DSettings,
    pub record_debug_rays: bool,
    pub recorded_rays: Mutex<Vec<Physics2DDebugRay>>,
}

impl Physics2DQueryContainer {
    fn push_debug_ray(&self, origin: [f32; 2], fallback_end: [f32; 2], hit: Option<&Hit2D>) {
        if !self.record_debug_rays {
            return;
        }
        let end = hit.map_or(fallback_end, |h| [h.point.x, h.point.y]);
        let entry = Physics2DDebugRay {
            origin,
            end,
            hit_point: hit.map(|h| [h.point.x, h.point.y]),
            hit_normal: hit.map(|h| [h.normal.x, h.normal.y]),
            ttl_frames: DEFAULT_DEBUG_RAY_TTL_FRAMES,
        };
        if let Ok(mut buf) = self.recorded_rays.lock() {
            buf.push(entry);
        }
    }
}

fn to_contact_filter(f: Physics2DQueryFilter) -> ContactFilter2D {
    let sensor_mode = f.sensor_mode.and_then(|m| match m {
        0 => Some(QuerySensorMode2D::SolidsOnly),
        1 => Some(QuerySensorMode2D::All),
        2 => Some(QuerySensorMode2D::SensorsOnly),
        _ => None,
    });
    ContactFilter2D {
        layer_mask: f.layer_mask,
        use_triggers: f.use_triggers,
        sensor_mode,
        start_in_colliders: f.start_in_colliders,
        min_normal_angle_deg: None,
        max_normal_angle_deg: None,
        exclude_entity: f.exclude_entity_bits.and_then(Entity::from_bits),
        exclude_body: f.exclude_body_bits.and_then(Entity::from_bits),
        include_dynamic: f.include_dynamic,
        include_kinematic: f.include_kinematic,
        include_fixed: f.include_fixed,
    }
}

fn to_ray_hit(hit: Hit2D) -> Physics2DRayHit {
    Physics2DRayHit {
        collider_entity_bits: hit.collider_entity.to_bits().get(),
        body_entity_bits: hit.body_entity.map(|e| e.to_bits().get()),
        point: [hit.point.x, hit.point.y],
        normal: [hit.normal.x, hit.normal.y],
        distance: hit.distance,
        fraction: hit.fraction,
        centroid: [hit.centroid.x, hit.centroid.y],
    }
}

impl Physics2DQueryBackend for Physics2DQueryContainer {
    fn raycast_2d(
        &self,
        origin: [f32; 2],
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        let hit = self.world.raycast_2d(
            Vec2::new(origin[0], origin[1]),
            Vec2::new(direction[0], direction[1]),
            max_distance,
            &to_contact_filter(filter),
            &self.settings,
        );
        if self.record_debug_rays {
            let dir = Vec2::new(direction[0], direction[1]).normalize_or_zero();
            let dist = if max_distance.is_finite() {
                max_distance.max(0.0)
            } else {
                0.0
            };
            self.push_debug_ray(
                origin,
                [origin[0] + dir.x * dist, origin[1] + dir.y * dist],
                hit.as_ref(),
            );
        }
        hit.map(to_ray_hit)
    }

    fn linecast_2d(
        &self,
        start: [f32; 2],
        end: [f32; 2],
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        let hit = self.world.linecast_2d(
            Vec2::new(start[0], start[1]),
            Vec2::new(end[0], end[1]),
            &to_contact_filter(filter),
            &self.settings,
        );
        self.push_debug_ray(start, end, hit.as_ref());
        hit.map(to_ray_hit)
    }

    fn circle_cast_2d(
        &self,
        origin: [f32; 2],
        radius: f32,
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        let hit = self.world.circle_cast_2d(
            Vec2::new(origin[0], origin[1]),
            radius,
            Vec2::new(direction[0], direction[1]),
            max_distance,
            &to_contact_filter(filter),
            &self.settings,
        );
        if self.record_debug_rays {
            let dir = Vec2::new(direction[0], direction[1]).normalize_or_zero();
            let dist = if max_distance.is_finite() {
                max_distance.max(0.0)
            } else {
                0.0
            };
            self.push_debug_ray(
                origin,
                [origin[0] + dir.x * dist, origin[1] + dir.y * dist],
                hit.as_ref(),
            );
        }
        hit.map(to_ray_hit)
    }

    fn box_cast_2d(
        &self,
        origin: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        direction: [f32; 2],
        max_distance: f32,
        filter: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        let hit = self.world.box_cast_2d(
            Vec2::new(half_extents[0], half_extents[1]),
            ShapeSweep2D::new(
                Vec2::new(origin[0], origin[1]),
                Vec2::new(direction[0], direction[1]),
                max_distance,
            )
            .with_angle(angle_rad),
            &to_contact_filter(filter),
            &self.settings,
        );
        if self.record_debug_rays {
            let dir = Vec2::new(direction[0], direction[1]).normalize_or_zero();
            let dist = if max_distance.is_finite() {
                max_distance.max(0.0)
            } else {
                0.0
            };
            self.push_debug_ray(
                origin,
                [origin[0] + dir.x * dist, origin[1] + dir.y * dist],
                hit.as_ref(),
            );
        }
        hit.map(to_ray_hit)
    }

    fn overlap_point_2d(
        &self,
        point: [f32; 2],
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        let mut raw = Vec::new();
        self.world.overlap_point_all_2d_into(
            Vec2::new(point[0], point[1]),
            &to_contact_filter(filter),
            &self.settings,
            &mut raw,
        );
        raw.into_iter()
            .map(|h| Physics2DOverlapHit {
                collider_entity_bits: h.collider_entity.to_bits().get(),
                body_entity_bits: h.body_entity.map(|e| e.to_bits().get()),
                is_sensor: h.is_sensor,
            })
            .collect()
    }

    fn overlap_circle_2d(
        &self,
        center: [f32; 2],
        radius: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        let mut raw = Vec::new();
        self.world.overlap_circle_2d_into(
            Vec2::new(center[0], center[1]),
            radius,
            &to_contact_filter(filter),
            &self.settings,
            &mut raw,
        );
        raw.into_iter()
            .map(|h| Physics2DOverlapHit {
                collider_entity_bits: h.collider_entity.to_bits().get(),
                body_entity_bits: h.body_entity.map(|e| e.to_bits().get()),
                is_sensor: h.is_sensor,
            })
            .collect()
    }

    fn overlap_box_2d(
        &self,
        center: [f32; 2],
        half_extents: [f32; 2],
        angle_rad: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        let mut raw = Vec::new();
        self.world.overlap_box_2d_into(
            Vec2::new(center[0], center[1]),
            Vec2::new(half_extents[0], half_extents[1]),
            angle_rad,
            &to_contact_filter(filter),
            &self.settings,
            &mut raw,
        );
        raw.into_iter()
            .map(|h| Physics2DOverlapHit {
                collider_entity_bits: h.collider_entity.to_bits().get(),
                body_entity_bits: h.body_entity.map(|e| e.to_bits().get()),
                is_sensor: h.is_sensor,
            })
            .collect()
    }

    fn overlap_capsule_2d(
        &self,
        p0: [f32; 2],
        p1: [f32; 2],
        radius: f32,
        filter: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        let mut raw = Vec::new();
        self.world.overlap_capsule_2d_into(
            Vec2::new(p0[0], p0[1]),
            Vec2::new(p1[0], p1[1]),
            radius,
            &to_contact_filter(filter),
            &self.settings,
            &mut raw,
        );
        raw.into_iter()
            .map(|h| Physics2DOverlapHit {
                collider_entity_bits: h.collider_entity.to_bits().get(),
                body_entity_bits: h.body_entity.map(|e| e.to_bits().get()),
                is_sensor: h.is_sensor,
            })
            .collect()
    }

    fn closest_point_2d(&self, entity_bits: u64, point: [f32; 2]) -> Option<[f32; 2]> {
        let entity = Entity::from_bits(entity_bits)?;
        self.world
            .closest_point_2d(entity, Vec2::new(point[0], point[1]))
            .map(|p| [p.x, p.y])
    }

    fn distance_2d(&self, entity_a_bits: u64, entity_b_bits: u64) -> Option<f32> {
        let a = Entity::from_bits(entity_a_bits)?;
        let b = Entity::from_bits(entity_b_bits)?;
        self.world.distance_2d(a, b).map(|res| res.distance)
    }

    fn is_touching_2d(&self, entity_a_bits: u64, entity_b_bits: u64) -> bool {
        let (Some(a), Some(b)) = (
            Entity::from_bits(entity_a_bits),
            Entity::from_bits(entity_b_bits),
        ) else {
            return false;
        };
        self.world.is_touching(a, b)
    }
}
