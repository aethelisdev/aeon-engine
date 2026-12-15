// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Point-projection, inter-shape distance, touching predicates, and live contact manifold queries.

use ae_ecs::Entity;
use ae_plugin_api::{CollisionManifoldEvent2D, ContactPoint2D, Physics2DSettings};
use glam::Vec2;
use rapier2d::parry::query::{ClosestPoints, closest_points};
use rapier2d::prelude::ColliderHandle;

use crate::events::{build_collision_manifold_event, resolve_body_entity};
use crate::hooks::normalize_collider_pair;
use crate::queries::spatial::resolve_collider_entity;
use crate::queries::types::{ContactFilter2D, ContactInfo2D, DistanceResult2D};
use crate::world::Physics2DWorld;

impl Physics2DWorld {
    /// Projects `point` onto the surface/interior of `entity`'s collider (`curr_isometry` SSOT).
    #[must_use]
    pub fn closest_point_2d(&self, entity: Entity, point: Vec2) -> Option<Vec2> {
        if !point.x.is_finite() || !point.y.is_finite() {
            return None;
        }
        let col_h = self.ecs_sync.collider_handle(entity.to_bits().get())?;
        let col = self.collider_set.get(col_h)?;
        let proj = col.shape().project_point(col.position(), point, true);
        Some(proj.point)
    }

    /// Computes closest world witness points and separation distance between `entity_a` and `entity_b`.
    #[must_use]
    pub fn distance_2d(&self, entity_a: Entity, entity_b: Entity) -> Option<DistanceResult2D> {
        let h_a = self.ecs_sync.collider_handle(entity_a.to_bits().get())?;
        let h_b = self.ecs_sync.collider_handle(entity_b.to_bits().get())?;
        let col_a = self.collider_set.get(h_a)?;
        let col_b = self.collider_set.get(h_b)?;
        let Ok(cp) = closest_points(
            col_a.position(),
            col_a.shape(),
            col_b.position(),
            col_b.shape(),
            f32::MAX,
        ) else {
            return None;
        };
        let (point_a, point_b, intersecting) = match cp {
            ClosestPoints::WithinMargin(wa, wb) => (wa, wb, false),
            ClosestPoints::Intersecting => {
                let p_a = col_a.position().translation;
                let p_b = col_b.position().translation;
                (p_a, p_b, true)
            }
            ClosestPoints::Disjoint => return None,
        };
        let delta = point_b - point_a;
        let dist_abs = crate::determinism::sqrt_f32(delta.length_squared());
        let normal = if dist_abs > 1e-6 {
            delta / dist_abs
        } else {
            Vec2::X
        };
        let distance = if intersecting { -dist_abs } else { dist_abs };
        Some(DistanceResult2D {
            point_a,
            point_b,
            distance,
            normal,
            collider_entity: entity_b,
            body_entity: resolve_body_entity(col_b, &self.ecs_sync),
        })
    }

    /// Returns `true` when `entity_a` and `entity_b` share an active solid contact or sensor overlap.
    #[must_use]
    pub fn is_touching(&self, entity_a: Entity, entity_b: Entity) -> bool {
        let Some(h_a) = self.ecs_sync.collider_handle(entity_a.to_bits().get()) else {
            return false;
        };
        let Some(h_b) = self.ecs_sync.collider_handle(entity_b.to_bits().get()) else {
            return false;
        };
        let Some(col_a) = self.collider_set.get(h_a) else {
            return false;
        };
        let Some(col_b) = self.collider_set.get(h_b) else {
            return false;
        };
        if !col_a.is_enabled() || !col_b.is_enabled() {
            return false;
        }
        if self
            .narrow_phase
            .contact_pair(h_a, h_b)
            .is_some_and(|p| p.has_any_active_contact())
        {
            return true;
        }
        if self.narrow_phase.intersection_pair(h_a, h_b) == Some(true) {
            return true;
        }
        let key = normalize_collider_pair(h_a, h_b);
        self.ecs_sync.events.active_solid_contacts.contains(&key)
            || self.ecs_sync.events.active_sensor_overlaps.contains(&key)
    }

    /// Returns `true` when `entity` is touching any collider accepted by `filter`.
    #[must_use]
    pub fn is_touching_layers(
        &self,
        entity: Entity,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> bool {
        let mut out = Vec::new();
        self.get_contacts_2d_into(entity, filter, settings, &mut out);
        !out.is_empty()
    }

    /// Appends all active solved contacts and optional sensor overlaps for `entity` into `out`.
    pub fn get_contacts_2d_into(
        &self,
        entity: Entity,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
        out: &mut Vec<ContactInfo2D>,
    ) {
        out.clear();
        let Some(h_self) = self.ecs_sync.collider_handle(entity.to_bits().get()) else {
            return;
        };
        if !self
            .collider_set
            .get(h_self)
            .is_some_and(|c| c.is_enabled())
        {
            return;
        }

        for pair in self.narrow_phase.contact_pairs_with(h_self) {
            if !pair.has_any_active_contact() {
                continue;
            }
            let other_h = if pair.collider1 == h_self {
                pair.collider2
            } else {
                pair.collider1
            };
            let Some(other_col) = self.collider_set.get(other_h) else {
                continue;
            };
            if !filter.matches_collider(
                other_h,
                other_col,
                &self.rigid_body_set,
                &self.hooks,
                &self.ecs_sync,
                settings,
            ) {
                continue;
            }
            let Some(manifold) = build_collision_manifold_event(
                &self.rigid_body_set,
                &self.collider_set,
                &self.ecs_sync,
                pair,
            ) else {
                continue;
            };
            let Some(info) = contact_info_from_manifold(
                entity,
                other_h,
                other_col.is_sensor(),
                &manifold,
                filter,
                &self.ecs_sync,
                self,
            ) else {
                continue;
            };
            out.push(info);
        }

        if filter.effective_use_triggers(settings) {
            for (h1, h2, intersecting) in self.narrow_phase.intersection_pairs_with(h_self) {
                if !intersecting {
                    continue;
                }
                let other_h = if h1 == h_self { h2 } else { h1 };
                let Some(other_col) = self.collider_set.get(other_h) else {
                    continue;
                };
                if !filter.matches_collider(
                    other_h,
                    other_col,
                    &self.rigid_body_set,
                    &self.hooks,
                    &self.ecs_sync,
                    settings,
                ) {
                    continue;
                }
                let Some(other_ent) = resolve_collider_entity(&self.ecs_sync, other_h) else {
                    continue;
                };
                out.push(ContactInfo2D {
                    other_collider_entity: other_ent,
                    other_body_entity: resolve_body_entity(other_col, &self.ecs_sync),
                    is_sensor: true,
                    contacts: [ContactPoint2D::default(); 2],
                    contact_count: 0,
                });
            }
        }

        out.sort_by_key(|c| c.other_collider_entity.to_bits().get());
    }

    /// Convenience allocating variant returning all active contacts for `entity`.
    #[must_use]
    pub fn get_contacts_2d(
        &self,
        entity: Entity,
        filter: &ContactFilter2D,
        settings: &Physics2DSettings,
    ) -> Vec<ContactInfo2D> {
        let mut out = Vec::new();
        self.get_contacts_2d_into(entity, filter, settings, &mut out);
        out
    }
}

fn contact_info_from_manifold(
    self_ent: Entity,
    other_h: ColliderHandle,
    is_sensor: bool,
    manifold: &CollisionManifoldEvent2D,
    filter: &ContactFilter2D,
    sync: &crate::sync::state::EcsSyncState2D,
    world: &Physics2DWorld,
) -> Option<ContactInfo2D> {
    let other_col = world.collider_set.get(other_h)?;
    let other_ent = resolve_collider_entity(sync, other_h)?;
    let flip = manifold.collider_a != self_ent;
    let mut contacts = manifold.contacts;
    let count = usize::from(manifold.contact_count).min(2);
    let mut kept = 0u8;
    for i in 0..count {
        let mut pt = contacts[i];
        if flip {
            pt.normal = [-pt.normal[0], -pt.normal[1]];
            pt.relative_velocity = [-pt.relative_velocity[0], -pt.relative_velocity[1]];
        }
        if filter.matches_normal(Vec2::new(pt.normal[0], pt.normal[1])) {
            contacts[usize::from(kept)] = pt;
            kept += 1;
        }
    }
    if kept == 0 {
        return None;
    }
    Some(ContactInfo2D {
        other_collider_entity: other_ent,
        other_body_entity: resolve_body_entity(other_col, sync),
        is_sensor,
        contacts,
        contact_count: kept,
    })
}
