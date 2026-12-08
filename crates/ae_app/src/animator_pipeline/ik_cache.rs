// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Step-5 `alpha`-interpolated entity transform snapshots paired with movement-threshold
//! `last_ground_hit` caching, per-frame `ik_raycast_budget` enforcement, and `skip_ik_pass` LOD.

use ae_ecs::{Entity, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::{Animator, AnimatorCullingMode, Position, Rotation};
use ae_transform::glam::{Quat, Vec3};
use std::collections::HashMap;

/// Configuration bounds governing the Step-5 interpolated & cached IK pass.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IkPassConfig {
    /// Maximum physics ground raycasts issued across all animated entities per render frame.
    pub ik_raycast_budget: usize,
    /// Spatial movement threshold (meters) below which cached `last_ground_hit` results are reused.
    pub move_threshold_m: f32,
    /// Vertical origin offset above the entity's interpolated transform origin.
    pub probe_origin_offset_y: f32,
    /// Maximum downward raycast probe distance in meters.
    pub probe_max_distance_m: f32,
}

impl Default for IkPassConfig {
    fn default() -> Self {
        Self {
            ik_raycast_budget: 16,
            move_threshold_m: 0.01,
            probe_origin_offset_y: 0.6,
            probe_max_distance_m: 1.5,
        }
    }
}

/// Previous and current fixed-physics step entity transforms used for `alpha` pose interpolation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformSnapshot {
    /// World/root position before the latest fixed physics step.
    pub prev_pos: Vec3,
    /// World/root position after the latest fixed physics step.
    pub curr_pos: Vec3,
    /// World/root orientation before the latest fixed physics step.
    pub prev_rot: Quat,
    /// World/root orientation after the latest fixed physics step.
    pub curr_rot: Quat,
}

impl TransformSnapshot {
    /// Returns the `(position, rotation)` interpolated at sub-step fraction `alpha` in `[0.0, 1.0]`.
    #[must_use]
    pub fn sample_interpolated(&self, alpha: f32) -> (Vec3, Quat) {
        let t = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        (
            self.prev_pos.lerp(self.curr_pos, t),
            self.prev_rot.slerp(self.curr_rot, t).normalize(),
        )
    }
}

/// Cached physics ground probe contact stored per entity between Step-5 IK passes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedGroundHit {
    /// World-space contact point on the ground collider.
    pub point: [f32; 3],
    /// Surface contact normal.
    pub normal: [f32; 3],
    /// Raycast hit distance from the IK probe origin.
    pub distance: f32,
}

/// Per-entity cached ground probe state and computed foot-placement vertical offset.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EntityIkState {
    /// Entity interpolated position when the most recent fresh raycast was issued.
    pub last_probe_pos: Vec3,
    /// True once at least one ground probe query has executed for this entity.
    pub has_probe_pos: bool,
    /// Cached ground contact hit reused while the entity stays within `move_threshold_m`.
    pub last_ground_hit: Option<CachedGroundHit>,
    /// Resolved vertical pelvis/root offset ready for downstream Faz-7 IK constraint solvers.
    pub resolved_pelvis_offset_y: f32,
    /// Interpolated world-space position observed on the most recent Step-5 pass.
    pub last_interpolated_pos: Vec3,
}

/// Telemetry counters recorded during a single Step-5 IK pass.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct IkPassMetrics {
    /// Animated entities inspected during Step 5.
    pub entities_processed: usize,
    /// Entities bypassed due to `Animator::skip_ik_pass` LOD or off-screen transform culling.
    pub entities_skipped_lod: usize,
    /// Ground lookups served directly from `last_ground_hit` with `0` physics queries.
    pub cache_hits: usize,
    /// Live physics raycasts issued this frame (strictly `<= ik_raycast_budget`).
    pub raycasts_executed: usize,
    /// Stale-cache entities deferred to subsequent frames once `ik_raycast_budget` was reached.
    pub budget_deferred: usize,
}

/// Coordinates Step-4 fixed-step transform snapshotting and Step-5 interpolated & cached IK queries.
#[derive(Debug, Clone, Default)]
pub struct IkInterpolationCache {
    /// Active raycast budget and threshold settings.
    pub config: IkPassConfig,
    snapshots: HashMap<u64, TransformSnapshot>,
    ik_states: HashMap<u64, EntityIkState>,
    last_metrics: IkPassMetrics,
}

impl IkInterpolationCache {
    /// Creates an [`IkInterpolationCache`] with default budget (`16` rays/frame, `1 cm` threshold).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates an [`IkInterpolationCache`] with custom [`IkPassConfig`].
    #[must_use]
    pub fn with_config(config: IkPassConfig) -> Self {
        Self {
            config,
            ..Default::default()
        }
    }

    /// Snapshots entity positions and orientations before a fixed physics step executes.
    pub fn record_pre_physics_step(&mut self, world: &World) {
        for (entity, _, pos, rot) in world
            .query::<(Entity, &Animator, &Position, Option<&Rotation>)>()
            .iter()
        {
            let p = Vec3::new(pos.x, pos.y, pos.z);
            let q = rot.map_or(Quat::IDENTITY, |r| {
                Quat::from_xyzw(r.x, r.y, r.z, r.w).normalize()
            });
            let bits = entity.to_bits().get();
            self.snapshots
                .entry(bits)
                .and_modify(|s| {
                    s.prev_pos = p;
                    s.prev_rot = q;
                })
                .or_insert(TransformSnapshot {
                    prev_pos: p,
                    curr_pos: p,
                    prev_rot: q,
                    curr_rot: q,
                });
        }
    }

    /// Snapshots entity positions and orientations immediately after a fixed physics step completes.
    pub fn record_post_physics_step(&mut self, world: &World) {
        for (entity, _, pos, rot) in world
            .query::<(Entity, &Animator, &Position, Option<&Rotation>)>()
            .iter()
        {
            let p = Vec3::new(pos.x, pos.y, pos.z);
            let q = rot.map_or(Quat::IDENTITY, |r| {
                Quat::from_xyzw(r.x, r.y, r.z, r.w).normalize()
            });
            let bits = entity.to_bits().get();
            self.snapshots
                .entry(bits)
                .and_modify(|s| {
                    s.curr_pos = p;
                    s.curr_rot = q;
                })
                .or_insert(TransformSnapshot {
                    prev_pos: p,
                    curr_pos: p,
                    prev_rot: q,
                    curr_rot: q,
                });
        }
    }

    /// Samples an entity's `alpha`-interpolated transform or falls back cleanly to live ECS components.
    #[must_use]
    pub fn sample_interpolated_transform(
        &self,
        world: &World,
        entity: Entity,
        alpha: f32,
    ) -> Option<(Vec3, Quat)> {
        if let Some(snap) = self.snapshots.get(&entity.to_bits().get()) {
            return Some(snap.sample_interpolated(alpha));
        }
        let pos = world.get_copied::<Position>(entity).ok()?;
        let rot = world
            .get_copied::<Rotation>(entity)
            .map_or(Quat::IDENTITY, |r| {
                Quat::from_xyzw(r.x, r.y, r.z, r.w).normalize()
            });
        Some((Vec3::new(pos.x, pos.y, pos.z), rot))
    }

    /// Executes Step-5 interpolated & cached IK probes across all animated entities sorted in
    /// ascending `Entity::to_bits()` order, strictly honoring `ik_raycast_budget`, movement
    /// thresholds, and `Animator::skip_ik_pass` LOD hints.
    pub fn run_interpolated_ik_pass(
        &mut self,
        world: &World,
        physics_world: &PhysicsWorld,
        alpha: f32,
    ) -> IkPassMetrics {
        let mut metrics = IkPassMetrics::default();
        let mut entities: Vec<(u64, Entity, bool)> = world
            .query::<(Entity, &Animator)>()
            .iter()
            .map(|(entity, anim)| {
                let skip = !anim.enabled
                    || anim.skip_ik_pass
                    || anim.culling_mode != AnimatorCullingMode::AlwaysAnimate;
                (entity.to_bits().get(), entity, skip)
            })
            .collect();
        entities.sort_unstable_by_key(|(bits, _, _)| *bits);

        let threshold = if self.config.move_threshold_m.is_finite() {
            self.config.move_threshold_m.max(0.0)
        } else {
            0.01
        };
        let threshold_sq = threshold * threshold;
        let offset_y = self.config.probe_origin_offset_y.max(0.05);
        let max_dist = self.config.probe_max_distance_m.max(0.1);

        for (bits, entity, skip_lod) in entities {
            if skip_lod {
                metrics.entities_skipped_lod += 1;
                continue;
            }
            let Some((interp_pos, _)) = self.sample_interpolated_transform(world, entity, alpha)
            else {
                continue;
            };
            metrics.entities_processed += 1;

            let state = self.ik_states.entry(bits).or_default();
            state.last_interpolated_pos = interp_pos;

            let within_threshold = state.has_probe_pos
                && (interp_pos - state.last_probe_pos).length_squared() <= threshold_sq;
            if within_threshold {
                metrics.cache_hits += 1;
                continue;
            }

            if metrics.raycasts_executed >= self.config.ik_raycast_budget {
                metrics.budget_deferred += 1;
                continue;
            }

            let origin = interp_pos + Vec3::new(0.0, offset_y, 0.0);
            metrics.raycasts_executed += 1;
            state.has_probe_pos = true;
            state.last_probe_pos = interp_pos;
            if let Some(hit) =
                physics_world.raycast_filtered(origin, -Vec3::Y, max_dist, Some(entity), true)
            {
                state.resolved_pelvis_offset_y = hit.point[1] - interp_pos.y;
                state.last_ground_hit = Some(CachedGroundHit {
                    point: hit.point,
                    normal: hit.normal,
                    distance: hit.distance,
                });
            } else {
                state.last_ground_hit = None;
                state.resolved_pelvis_offset_y = 0.0;
            }
        }

        self.last_metrics = metrics;
        metrics
    }

    /// Reads the latest cached IK state for `entity`.
    #[must_use]
    pub fn entity_state(&self, entity: Entity) -> Option<&EntityIkState> {
        self.ik_states.get(&entity.to_bits().get())
    }

    /// Returns telemetry counters captured on the most recent Step-5 IK pass.
    #[must_use]
    pub const fn last_metrics(&self) -> IkPassMetrics {
        self.last_metrics
    }

    /// Clears all snapshots, ground caches, and metrics on Play/Edit mode transitions.
    pub fn clear(&mut self) {
        self.snapshots.clear();
        self.ik_states.clear();
        self.last_metrics = IkPassMetrics::default();
    }
}