// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Step-5 `alpha`-interpolated entity transform snapshots paired with movement-threshold
//! `last_ground_hit` caching, per-frame `ik_raycast_budget` enforcement, and `skip_ik_pass` LOD.

use ae_animation::{
    BipedPelvisIkParams, IkSolveScratch, PoseEvaluator, Skeleton, solve_biped_pelvis_and_feet_ik,
};
use ae_ecs::{Entity, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::{Animator, AnimatorCullingMode, Position, Rotation};
use ae_transform::glam::{Mat4, Quat, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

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
    /// Left-foot world ground hit height cached for biped staircase/slope IK.
    pub left_ground_hit: Option<CachedGroundHit>,
    /// Right-foot world ground hit height cached for biped staircase/slope IK.
    pub right_ground_hit: Option<CachedGroundHit>,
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
    biped_configs: HashMap<u64, BipedPelvisIkParams>,
    entities_scratch: Vec<(u64, Entity, bool)>,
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

    /// Registers per-entity bipedal `Pelvis Offset + TwoBoneIK` foot-placement settings applied
    /// automatically at Step 5 against cached/budgeted physics raycasts.
    pub fn register_biped_ik(&mut self, entity: Entity, params: BipedPelvisIkParams) {
        self.biped_configs.insert(entity.to_bits().get(), params);
    }

    /// Removes registered bipedal IK settings for `entity`.
    pub fn unregister_biped_ik(&mut self, entity: Entity) {
        self.biped_configs.remove(&entity.to_bits().get());
    }

    /// Returns whether bipedal pelvis/feet IK is registered for `entity_bits`.
    #[must_use]
    pub fn has_biped_ik(&self, entity_bits: u64) -> bool {
        self.biped_configs.contains_key(&entity_bits)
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
        let empty_skels = HashMap::new();
        let mut empty_poses = HashMap::new();
        self.run_interpolated_ik_pass_with_poses(
            world,
            physics_world,
            alpha,
            &empty_skels,
            &mut empty_poses,
        )
    }

    /// Executes Step-5 interpolated ground probes and applies [`solve_biped_pelvis_and_feet_ik`]
    /// directly onto evaluated 3D [`PoseEvaluator`] buffers (recomputing GPU `SkinningPalette`).
    pub fn run_interpolated_ik_pass_with_poses(
        &mut self,
        world: &World,
        physics_world: &PhysicsWorld,
        alpha: f32,
        skeletons: &HashMap<u64, Arc<Skeleton>>,
        pose_evaluators: &mut HashMap<u64, PoseEvaluator>,
    ) -> IkPassMetrics {
        let mut metrics = IkPassMetrics::default();
        let mut entities = std::mem::take(&mut self.entities_scratch);
        entities.clear();
        entities.extend(
            world
                .query::<(Entity, &Animator)>()
                .iter()
                .map(|(entity, anim)| {
                    let skip = !anim.enabled
                        || anim.skip_ik_pass
                        || anim.culling_mode != AnimatorCullingMode::AlwaysAnimate;
                    (entity.to_bits().get(), entity, skip)
                }),
        );
        entities.sort_unstable_by_key(|(bits, _, _)| *bits);

        let threshold = if self.config.move_threshold_m.is_finite() {
            self.config.move_threshold_m.max(0.0)
        } else {
            0.01
        };
        let threshold_sq = threshold * threshold;
        let offset_y = self.config.probe_origin_offset_y.max(0.05);
        let max_dist = self.config.probe_max_distance_m.max(0.1);
        let mut ik_scratch = IkSolveScratch::default();

        for &(bits, entity, skip_lod) in &entities {
            if skip_lod {
                metrics.entities_skipped_lod += 1;
                continue;
            }
            let Some((interp_pos, interp_rot)) =
                self.sample_interpolated_transform(world, entity, alpha)
            else {
                continue;
            };
            metrics.entities_processed += 1;

            let state = self.ik_states.entry(bits).or_default();
            state.last_interpolated_pos = interp_pos;

            let within_threshold = state.has_probe_pos
                && (interp_pos - state.last_probe_pos).length_squared() <= threshold_sq;
            let biped_opt = self.biped_configs.get(&bits).copied();
            if within_threshold {
                metrics.cache_hits += 1;
            } else if metrics.raycasts_executed >= self.config.ik_raycast_budget {
                metrics.budget_deferred += 1;
            } else {
                probe_entity_ground(
                    &ProbeGroundCtx {
                        physics_world,
                        entity,
                        interp_pos,
                        interp_rot,
                        offset_y,
                        max_dist,
                        biped: biped_opt.as_ref(),
                        budget: self.config.ik_raycast_budget,
                        skeleton: skeletons.get(&bits).map(Arc::as_ref),
                        pose_eval: pose_evaluators.get(&bits),
                    },
                    &mut metrics,
                    &mut ik_scratch,
                    state,
                );
            }

            if let (Some(mut biped), Some(skel), Some(pe)) = (
                biped_opt,
                skeletons.get(&bits),
                pose_evaluators.get_mut(&bits),
            ) {
                if let Some(hit) = state.left_ground_hit {
                    biped.left_ground_y = Some(hit.point[1]);
                }
                if let Some(hit) = state.right_ground_hit {
                    biped.right_ground_y = Some(hit.point[1]);
                }
                let entity_world = Mat4::from_rotation_translation(interp_rot, interp_pos);
                state.resolved_pelvis_offset_y = solve_biped_pelvis_and_feet_ik(
                    skel,
                    entity_world,
                    &biped,
                    pe.final_pose_mut(),
                    &mut ik_scratch,
                );
                pe.refresh_skinning_palette(skel);
            }
        }

        self.entities_scratch = entities;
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

    /// Clears all snapshots, ground caches, biped IK configs, and metrics on Play/Edit mode resets.
    pub fn clear(&mut self) {
        self.snapshots.clear();
        self.ik_states.clear();
        self.biped_configs.clear();
        self.last_metrics = IkPassMetrics::default();
    }
}

struct ProbeGroundCtx<'a> {
    physics_world: &'a PhysicsWorld,
    entity: Entity,
    interp_pos: Vec3,
    interp_rot: Quat,
    offset_y: f32,
    max_dist: f32,
    biped: Option<&'a BipedPelvisIkParams>,
    budget: usize,
    skeleton: Option<&'a Skeleton>,
    pose_eval: Option<&'a PoseEvaluator>,
}

#[inline]
fn probe_entity_ground(
    ctx: &ProbeGroundCtx<'_>,
    metrics: &mut IkPassMetrics,
    ik_scratch: &mut IkSolveScratch,
    state: &mut EntityIkState,
) {
    state.has_probe_pos = true;
    state.last_probe_pos = ctx.interp_pos;

    if let (Some(bp), Some(skel), Some(pe)) = (ctx.biped, ctx.skeleton, ctx.pose_eval)
        && bp.left_foot < skel.len()
        && bp.right_foot < skel.len()
    {
        ik_scratch.local_mats.clear();
        ik_scratch.local_mats.extend(
            pe.final_pose()
                .joints
                .iter()
                .take(skel.len())
                .map(|j| j.to_mat4()),
        );
        skel.evaluate_global_transforms_into(
            &ik_scratch.local_mats,
            &mut ik_scratch.global_mats,
            &mut ik_scratch.eval_flags,
        );
        let entity_world = Mat4::from_rotation_translation(ctx.interp_rot, ctx.interp_pos);
        let l_foot_w = (entity_world * ik_scratch.global_mats[bp.left_foot])
            .w_axis
            .truncate();
        let r_foot_w = (entity_world * ik_scratch.global_mats[bp.right_foot])
            .w_axis
            .truncate();

        let l_origin = Vec3::new(l_foot_w.x, ctx.interp_pos.y + ctx.offset_y, l_foot_w.z);
        metrics.raycasts_executed += 1;
        state.left_ground_hit = ctx
            .physics_world
            .raycast_filtered(l_origin, -Vec3::Y, ctx.max_dist, Some(ctx.entity), true)
            .map(|h| CachedGroundHit {
                point: h.point,
                normal: h.normal,
                distance: h.distance,
            });

        if metrics.raycasts_executed < ctx.budget {
            let r_origin = Vec3::new(r_foot_w.x, ctx.interp_pos.y + ctx.offset_y, r_foot_w.z);
            metrics.raycasts_executed += 1;
            state.right_ground_hit = ctx
                .physics_world
                .raycast_filtered(r_origin, -Vec3::Y, ctx.max_dist, Some(ctx.entity), true)
                .map(|h| CachedGroundHit {
                    point: h.point,
                    normal: h.normal,
                    distance: h.distance,
                });
        }

        state.last_ground_hit = state.left_ground_hit.or(state.right_ground_hit);
        return;
    }

    let origin = ctx.interp_pos + Vec3::new(0.0, ctx.offset_y, 0.0);
    metrics.raycasts_executed += 1;
    if let Some(hit) =
        ctx.physics_world
            .raycast_filtered(origin, -Vec3::Y, ctx.max_dist, Some(ctx.entity), true)
    {
        state.resolved_pelvis_offset_y = hit.point[1] - ctx.interp_pos.y;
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
