// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Strict 6-step animation frame pipeline uniting Step-1 script command ingestion, Step-2
//! controller evaluation, Step-3 `rayon` isolated parallel pose/frame evaluation merged in
//! deterministic ascending `Entity::to_bits()` order, Step-4 fixed-step root motion physics,
//! Step-5 `alpha`-interpolated & cached IK queries, and Step-6 script callback ordering.

use super::assets::AnimatorAssetStore;
use super::ik_cache::{IkInterpolationCache, IkPassMetrics};
use super::pose_3d::{
    WorkerPose3DParams, capture_combined_snapshot, evaluate_pose_3d_worker,
    restore_combined_snapshot,
};
use super::root_motion::{
    PendingRootMotion, RootMotionAccumulator, RootMotionEntityState, RootMotionEvalContext,
    extract_entity_root_motion_isolated,
};
#[cfg(feature = "2d")]
use super::skeleton_2d::{
    MeshSkin2DEvalJob, collect_mesh_skin_2d_job, evaluate_mesh_skin_2d_worker,
    merge_mesh_skin_2d_job,
};
#[cfg(feature = "2d")]
use super::step_events::merge_2d_curves_into_snapshot;
use super::step_events::{populate_read_snapshot, queue_step6_events};
#[cfg(feature = "2d")]
use ae_2d::animation::{
    AUTHORED_POS_X, AUTHORED_POS_Y, AUTHORED_ROTATION, AUTHORED_SCALE_X, AUTHORED_SCALE_Y,
    EvaluatedSprite2DPose, SpriteEvaluator2D,
};
#[cfg(feature = "2d")]
use ae_2d::skeleton::{IkScratch2D, SkeletalEvaluator2D};
use ae_animation::{MotionQuery, PoseEvaluator, PoseRuntimeSnapshot, Skeleton, SkinningPalette};
use ae_animator::{
    AnimatorEvalOutput, CompiledClipOverrideTable, LayerId, MontagePlayRequest, StableNodeId,
};
use ae_ecs::{Entity, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::{
    Animator, AnimatorComponentSnapshot, AnimatorCullingMode, AssetGuid, Position, Rotation,
};
#[cfg(feature = "2d")]
use ae_plugin_api::{Scale, SpriteRenderer};
use ae_scripting::{
    AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand, AnimatorScriptEvent,
};
use ae_transform::glam::{Quat, Vec3};
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

/// Telemetry counters captured across a full animation evaluation frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AnimatorStepMetrics {
    /// Total animated entities stepped across Step 2 & Step 3.
    pub entities_evaluated: usize,
    /// Number of Step-6 events, window transitions, and state enter/exit hooks queued.
    pub step6_events_emitted: usize,
    /// Latest Step-5 IK raycast & cache breakdown.
    pub ik: IkPassMetrics,
}

#[derive(Debug, Clone)]
struct EvalJob {
    entity_bits: u64,
    entity: Entity,
    controller_guid: AssetGuid,
    override_guid: Option<AssetGuid>,
    entity_pos: Vec3,
    entity_rot: Quat,
    eff_dt: f32,
    apply_root_motion: bool,
    skip_visual_apply: bool,
    skip_ik_for_lod_pose: bool,
    eval_output: AnimatorEvalOutput,
    tracker: RootMotionEntityState,
    root_delta: PendingRootMotion,
    skeleton_3d: Option<Arc<Skeleton>>,
    pose_3d: Option<PoseEvaluator>,
    motion_query: MotionQuery,
    #[cfg(feature = "2d")]
    pose_2d: EvaluatedSprite2DPose,
    #[cfg(feature = "2d")]
    mesh_skin_2d: Option<MeshSkin2DEvalJob>,
}

type EntityPrevStateGuids = Vec<((LayerId, u32), StableNodeId)>;

/// Owned runtime animation coordinator embedded directly in [`crate::SimulationHost`].
///
/// Enforces strict 6-step frame boundaries while keeping all hot `rayon` worker evaluations free
/// of shared locks, strings inside hot evaluation state machines, and non-deterministic ordering.
#[derive(Debug, Clone, Default)]
pub struct AnimatorPipeline {
    /// Registered compiled controllers, variant overrides, montages, and sprite clip libraries.
    pub assets: AnimatorAssetStore,
    /// Step-3 extracted deltas, Step-4 fixed-dt accumulator, and named `MotionWarping` targets.
    pub root_motion: RootMotionAccumulator,
    /// Step-4 transform snapshot pair and Step-5 interpolated/cached IK probe state.
    pub ik_cache: IkInterpolationCache,
    skeleton_cache: HashMap<u64, Arc<Skeleton>>,
    last_skeleton_revision: Option<u64>,
    pose_evaluators: HashMap<u64, PoseEvaluator>,
    motion_queries: HashMap<u64, MotionQuery>,
    #[cfg(feature = "2d")]
    skeletal_2d_evaluators: HashMap<u64, (SkeletalEvaluator2D, IkScratch2D)>,
    prev_state_guids: HashMap<u64, EntityPrevStateGuids>,
    pending_script_events: Vec<AnimatorScriptEvent>,
    ordered_entities_scratch: Vec<(u64, Entity)>,
    active_read_bits_scratch: Vec<u64>,
    job_scratch: Vec<EvalJob>,
    job_pool: Vec<EvalJob>,
    last_metrics: AnimatorStepMetrics,
}

impl AnimatorPipeline {
    /// Creates an empty [`AnimatorPipeline`] with default IK raycast budget (`16` rays/frame).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies Step-1 script animator commands cleanly in exact FIFO emission order.
    pub fn apply_script_commands(&mut self, world: &mut World, commands: &[AnimatorScriptCommand]) {
        for cmd in commands {
            self.apply_single_command(world, cmd);
        }
    }

    /// Executes Step 2 (`Animator::evaluate`) and Step 3 (`rayon` per-entity pose evaluation
    /// merged in ascending `Entity::to_bits()` order), populating `read_cache` for script queries
    /// and staging chronological [`AnimatorScriptEvent`] callbacks for Step 6.
    pub fn evaluate_and_merge(
        &mut self,
        world: &mut World,
        read_cache: &mut AnimatorReadCache,
        dt: f32,
    ) {
        self.pending_script_events.clear();
        while let Some(mut old_job) = self.job_scratch.pop() {
            old_job.skeleton_3d = None;
            old_job.pose_3d = None;
            old_job.eval_output.clear();
            self.job_pool.push(old_job);
        }

        self.collect_and_step_controllers(world, dt);

        if self.job_scratch.is_empty() {
            read_cache.clear_entries();
            self.last_metrics.entities_evaluated = 0;
            self.last_metrics.step6_events_emitted = 0;
            return;
        }

        let assets = &self.assets;
        let root_motion = &self.root_motion;
        self.job_scratch.par_iter_mut().for_each(|job| {
            run_worker_pose_evaluation(job, assets, root_motion);
        });

        let evaluated = self.job_scratch.len();
        self.merge_worker_outputs(world, read_cache);

        self.last_metrics.entities_evaluated = evaluated;
        self.last_metrics.step6_events_emitted = self.pending_script_events.len();
    }

    /// Consumes accumulated `RootMotionDelta` values during Step-4 `fixed_dt` physics ticks,
    /// capturing pre-step and post-step transforms for Step-5 interpolation.
    pub fn record_pre_fixed_step(&mut self, world: &World) {
        self.ik_cache.record_pre_physics_step(world);
    }

    /// Consumes buffered `RootMotionDelta` into `CharacterController` / `Position` / `Rotation`.
    pub fn consume_fixed_root_motion(
        &mut self,
        world: &mut World,
        physics_world: &mut PhysicsWorld,
        fixed_dt: f32,
    ) {
        self.root_motion
            .consume_fixed_step(world, physics_world, fixed_dt);
    }

    /// Snapshots post-step transforms after `PhysicsWorld::step` finishes.
    pub fn record_post_fixed_step(&mut self, world: &World) {
        self.ik_cache.record_post_physics_step(world);
    }

    /// Executes Step-5 `alpha`-interpolated & cached IK queries respecting `ik_raycast_budget`,
    /// `last_ground_hit`, and `Animator::skip_ik_pass`.
    pub fn run_step5_ik_pass(
        &mut self,
        world: &World,
        physics_world: &PhysicsWorld,
        alpha: f32,
    ) -> IkPassMetrics {
        let ik = self.ik_cache.run_interpolated_ik_pass_with_poses(
            world,
            physics_world,
            alpha,
            &self.skeleton_cache,
            &mut self.pose_evaluators,
        );
        self.last_metrics.ik = ik;
        ik
    }

    /// Takes the ordered Step-6 `AnimatorScriptEvent` queue (strictly sorted by ascending
    /// `Entity::to_bits()`) ready for [`ae_scripting::ScriptManager::dispatch_extension_hooks`].
    pub fn take_step6_events(&mut self) -> Vec<AnimatorScriptEvent> {
        std::mem::take(&mut self.pending_script_events)
    }

    /// Returns telemetry counters captured during the latest animation frame.
    #[must_use]
    pub const fn last_metrics(&self) -> AnimatorStepMetrics {
        self.last_metrics
    }

    /// Clears all transient frame queues, cached read/IK/root/3D-pose states when changing modes.
    pub fn reset_for_mode_transition(&mut self) {
        self.root_motion.clear();
        self.ik_cache.clear();
        self.skeleton_cache.clear();
        self.last_skeleton_revision = None;
        self.pose_evaluators.clear();
        self.motion_queries.clear();
        #[cfg(feature = "2d")]
        self.skeletal_2d_evaluators.clear();
        self.prev_state_guids.clear();
        self.pending_script_events.clear();
        self.ordered_entities_scratch.clear();
        self.active_read_bits_scratch.clear();
        self.job_scratch.clear();
        self.job_pool.clear();
        self.last_metrics = AnimatorStepMetrics::default();
    }

    /// Updates the live Motion Matching query trajectory & tags consumed by any `MotionMatch` node
    /// inside an active `PoseGraph` bound to `entity`.
    pub fn set_motion_query(&mut self, entity: Entity, query: MotionQuery) {
        self.motion_queries.insert(entity.to_bits().get(), query);
    }

    /// Returns the most recently evaluated 3D [`PoseEvaluator`] state for `entity`, if present.
    #[must_use]
    pub fn pose_evaluator_for(&self, entity: Entity) -> Option<&PoseEvaluator> {
        self.pose_evaluators.get(&entity.to_bits().get())
    }

    /// Returns the most recently evaluated GPU [`SkinningPalette`] for `entity`, if present.
    #[must_use]
    pub fn skinning_palette_for(&self, entity: Entity) -> Option<&SkinningPalette> {
        self.pose_evaluator_for(entity)
            .map(PoseEvaluator::skinning_palette)
    }

    /// Captures a unified [`AnimatorComponentSnapshot`] uniting `ae_animator::AnimatorSnapshot`
    /// with any active 3D `ae_animation::PoseRuntimeSnapshot`.
    #[must_use]
    pub fn capture_animator_snapshot(
        &self,
        world: &World,
        entity: Entity,
    ) -> Option<AnimatorComponentSnapshot> {
        let pe = self.pose_evaluators.get(&entity.to_bits().get());
        world
            .inspect::<Animator, _>(entity, |anim| capture_combined_snapshot(anim, pe))
            .ok()
            .flatten()
    }

    /// Restores both `Animator` state-machine runtime and 3D `PoseEvaluator` runtime from a unified
    /// [`AnimatorComponentSnapshot`].
    pub fn restore_animator_snapshot(
        &mut self,
        world: &mut World,
        entity: Entity,
        snapshot: &AnimatorComponentSnapshot,
    ) -> bool {
        let Ok(anim) = world.get_mut::<Animator>(entity) else {
            return false;
        };
        let pe = self
            .pose_evaluators
            .entry(entity.to_bits().get())
            .or_default();
        restore_combined_snapshot(anim, Some(pe), snapshot, &self.assets)
    }

    fn apply_single_command(&mut self, world: &mut World, cmd: &AnimatorScriptCommand) {
        if !world.contains(cmd.entity) {
            return;
        }
        match &cmd.action {
            AnimatorScriptAction::SetWarpTarget {
                target,
                position,
                rotation,
            } => {
                self.root_motion
                    .set_warp_target(cmd.entity, target.clone(), *position, *rotation);
                return;
            }
            AnimatorScriptAction::ClearWarpTarget { target } => {
                self.root_motion.clear_warp_target(cmd.entity, target);
                return;
            }
            _ => {}
        }

        let Ok(anim) = world.get_mut::<Animator>(cmd.entity) else {
            return;
        };
        let Some(reg) = self.assets.controller(anim.controller_guid) else {
            return;
        };
        let compiled = &reg.compiled;
        let montages = self.assets.montages();
        let inst = anim.ensure_runtime(compiled);

        match &cmd.action {
            AnimatorScriptAction::SetBool { param, value } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.set_bool(id, *value);
                }
            }
            AnimatorScriptAction::SetInt { param, value } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.set_int(id, *value);
                }
            }
            AnimatorScriptAction::SetFloat { param, value } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.set_float(id, *value);
                }
            }
            AnimatorScriptAction::SetTrigger { param } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.set_trigger(id);
                }
            }
            AnimatorScriptAction::ResetTrigger { param } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.reset_trigger(id);
                }
            }
            AnimatorScriptAction::MontagePlay {
                montage,
                section,
                play_rate,
            } => {
                if let Some(montage_id) = self.assets.find_montage_id(montage) {
                    let start_section = section.as_deref().and_then(|s| {
                        montage_id
                            .index()
                            .and_then(|i| montages.get(i))
                            .and_then(|m| m.find_section(s))
                    });
                    let safe_rate = if play_rate.is_finite() {
                        *play_rate
                    } else {
                        1.0
                    };
                    inst.play_montage(
                        MontagePlayRequest {
                            montage_id,
                            start_section,
                            play_rate: safe_rate,
                        },
                        montages,
                    );
                }
            }
            AnimatorScriptAction::MontageJumpToSection { montage, section } => {
                if let Some(montage_id) = self.assets.find_montage_id(montage)
                    && let Some(sec_id) = montage_id
                        .index()
                        .and_then(|i| montages.get(i))
                        .and_then(|m| m.find_section(section))
                {
                    let _ = inst.jump_to_montage_section(montage_id, sec_id, montages);
                }
            }
            AnimatorScriptAction::MontageSetNextSection {
                montage,
                from_section,
                next_section,
            } => {
                if let Some(montage_id) = self.assets.find_montage_id(montage)
                    && let Some(compiled_montage) = montage_id.index().and_then(|i| montages.get(i))
                    && let Some(from_id) = compiled_montage.find_section(from_section)
                {
                    let next_id = next_section
                        .as_deref()
                        .and_then(|n| compiled_montage.find_section(n));
                    let _ = inst.set_next_montage_section(montage_id, from_id, next_id);
                }
            }
            AnimatorScriptAction::MontageStop { montage, blend_out } => {
                if let Some(montage_id) = self.assets.find_montage_id(montage) {
                    inst.stop_montage(montage_id, *blend_out, montages);
                }
            }
            AnimatorScriptAction::SetWarpTarget { .. }
            | AnimatorScriptAction::ClearWarpTarget { .. } => {}
        }
    }

    fn collect_and_step_controllers(&mut self, world: &mut World, dt: f32) {
        let mut ordered_entities = std::mem::take(&mut self.ordered_entities_scratch);
        ordered_entities.clear();
        ordered_entities.extend(
            world
                .query::<(Entity, &Animator)>()
                .iter()
                .map(|(entity, _)| (entity.to_bits().get(), entity)),
        );
        ordered_entities.sort_unstable_by_key(|(bits, _)| *bits);

        let assets = &self.assets;
        let montages = assets.montages();
        if assets.has_3d_pose_assets() {
            let rev = world.structural_revision();
            if self.last_skeleton_revision != Some(rev) {
                self.last_skeleton_revision = Some(rev);
                for &(entity_bits, entity) in &ordered_entities {
                    if !self.skeleton_cache.contains_key(&entity_bits)
                        && let Ok(skel) = world.get_cloned::<Skeleton>(entity)
                    {
                        self.skeleton_cache.insert(entity_bits, Arc::new(skel));
                    }
                }
            }
        }

        for &(entity_bits, entity) in &ordered_entities {
            let entity_pos = world
                .get_copied::<Position>(entity)
                .map_or(Vec3::ZERO, |p| Vec3::new(p.x, p.y, p.z));
            let entity_rot = world
                .get_copied::<Rotation>(entity)
                .map_or(Quat::IDENTITY, |r| {
                    Quat::from_xyzw(r.x, r.y, r.z, r.w).normalize()
                });
            let skeleton_3d = if assets.has_3d_pose_assets() {
                if let Some(cached) = self.skeleton_cache.get(&entity_bits) {
                    Some(Arc::clone(cached))
                } else if let Ok(skel) = world.get_cloned::<Skeleton>(entity) {
                    let arc = Arc::new(skel);
                    self.skeleton_cache.insert(entity_bits, Arc::clone(&arc));
                    Some(arc)
                } else {
                    None
                }
            } else {
                None
            };

            let Ok(anim) = world.get_mut::<Animator>(entity) else {
                continue;
            };
            let Some(reg) = assets.controller(anim.controller_guid) else {
                continue;
            };
            if anim.culling_mode == AnimatorCullingMode::CullCompletely {
                continue;
            }

            let controller_guid = anim.controller_guid;
            let override_guid = anim.override_guid;
            let apply_root_motion = anim.apply_root_motion;
            let skip_visual_apply = anim.culling_mode == AnimatorCullingMode::CullUpdateTransforms;
            let skip_ik_for_lod_pose =
                anim.skip_ik_pass || !self.ik_cache.has_biped_ik(entity_bits);
            let eff_dt = anim.effective_dt(dt);

            let pose_3d = if skeleton_3d.is_some() {
                let mut pe = self
                    .pose_evaluators
                    .remove(&entity_bits)
                    .unwrap_or_else(|| {
                        let mut created = PoseEvaluator::new();
                        if let Some(ref snap) = anim.snapshot
                            && let Some(ref bytes) = snap.pose_runtime_bytes
                            && let Ok(decoded) = PoseRuntimeSnapshot::from_bytes(bytes)
                        {
                            let _ = created.restore_snapshot(&decoded);
                        }
                        created
                    });
                let _ = &mut pe;
                Some(pe)
            } else {
                None
            };

            let overrides: &CompiledClipOverrideTable = assets
                .override_table(override_guid)
                .filter(|t| t.base_controller_guid == reg.compiled.guid)
                .unwrap_or(&reg.default_table);

            let inst = anim.ensure_runtime(&reg.compiled);
            capture_prev_state_guids(
                entity_bits,
                &inst.layers,
                &reg.compiled,
                &mut self.prev_state_guids,
            );

            let mut eval_output =
                self.job_pool
                    .pop()
                    .map_or_else(AnimatorEvalOutput::default, |mut pooled| {
                        pooled.eval_output.clear();
                        pooled.eval_output
                    });
            inst.evaluate(&reg.compiled, overrides, montages, eff_dt, &mut eval_output);

            let tracker = self.root_motion.snapshot_tracker(entity_bits);
            #[cfg(feature = "2d")]
            let mesh_skin_2d = collect_mesh_skin_2d_job(
                world,
                entity,
                entity_bits,
                assets,
                skip_visual_apply,
                &mut self.skeletal_2d_evaluators,
            );
            self.job_scratch.push(EvalJob {
                entity_bits,
                entity,
                controller_guid,
                override_guid,
                entity_pos,
                entity_rot,
                eff_dt,
                apply_root_motion,
                skip_visual_apply,
                skip_ik_for_lod_pose,
                eval_output,
                tracker,
                root_delta: PendingRootMotion::default(),
                skeleton_3d,
                pose_3d,
                motion_query: self
                    .motion_queries
                    .get(&entity_bits)
                    .copied()
                    .unwrap_or_default(),
                #[cfg(feature = "2d")]
                pose_2d: EvaluatedSprite2DPose::default(),
                #[cfg(feature = "2d")]
                mesh_skin_2d,
            });
        }
        self.ordered_entities_scratch = ordered_entities;
    }

    fn merge_worker_outputs(&mut self, world: &mut World, read_cache: &mut AnimatorReadCache) {
        let mut jobs = std::mem::take(&mut self.job_scratch);
        self.active_read_bits_scratch.clear();
        for job in &mut jobs {
            if let Some(pe) = job.pose_3d.take() {
                self.pose_evaluators.insert(job.entity_bits, pe);
            }
            self.root_motion.merge_worker_result(
                job.entity_bits,
                job.tracker.clone(),
                job.root_delta,
            );

            #[cfg(feature = "2d")]
            if !job.skip_visual_apply {
                apply_2d_pose_to_entity(world, job.entity, &job.pose_2d, &self.assets);
            }
            #[cfg(feature = "2d")]
            if let Some(sk_job) = job.mesh_skin_2d.take() {
                merge_mesh_skin_2d_job(
                    world,
                    job.entity,
                    job.entity_bits,
                    sk_job,
                    job.skip_visual_apply,
                    &mut self.skeletal_2d_evaluators,
                );
            }

            let Some(reg) = self.assets.controller(job.controller_guid) else {
                continue;
            };
            if let Ok(anim) = world.get_mut::<Animator>(job.entity)
                && let Some(ref inst) = anim.runtime
            {
                self.active_read_bits_scratch.push(job.entity_bits);
                let snap = read_cache.entry_reused_mut(job.entity_bits);
                populate_read_snapshot(inst, reg, &job.eval_output, snap);
                #[cfg(feature = "2d")]
                merge_2d_curves_into_snapshot(&job.pose_2d, reg, snap);

                queue_step6_events(
                    job.entity_bits,
                    &job.eval_output,
                    inst,
                    reg,
                    self.prev_state_guids
                        .get(&job.entity_bits)
                        .map(Vec::as_slice),
                    &mut self.pending_script_events,
                );
            }
        }
        read_cache.retain_sorted_entities(&self.active_read_bits_scratch);
        self.job_scratch = jobs;
    }
}

fn run_worker_pose_evaluation(
    job: &mut EvalJob,
    assets: &AnimatorAssetStore,
    root_motion: &RootMotionAccumulator,
) {
    let Some(reg) = assets.controller(job.controller_guid) else {
        return;
    };
    let overrides: &CompiledClipOverrideTable = assets
        .override_table(job.override_guid)
        .filter(|t| t.base_controller_guid == reg.compiled.guid)
        .unwrap_or(&reg.default_table);

    #[cfg(feature = "2d")]
    if let Some(lib) = assets.sprite_library(job.controller_guid) {
        let mut eval_2d = SpriteEvaluator2D::new();
        eval_2d.evaluate_into(lib, &job.eval_output, &mut job.pose_2d);
    }
    #[cfg(feature = "2d")]
    if let Some(sk_job) = job.mesh_skin_2d.as_mut() {
        evaluate_mesh_skin_2d_worker(
            sk_job,
            assets,
            job.controller_guid,
            &job.eval_output,
            job.skip_visual_apply,
        );
    }

    if let (Some(skel), Some(pe)) = (job.skeleton_3d.as_ref(), job.pose_3d.as_mut()) {
        if job.eval_output.pose_reused_from_cache
            && !job.apply_root_motion
            && job.skip_ik_for_lod_pose
            && pe.skinning_palette().len() == skel.len()
        {
            job.root_delta = PendingRootMotion::default();
            return;
        }
        job.root_delta = evaluate_pose_3d_worker(
            pe,
            &WorkerPose3DParams {
                skeleton: skel,
                controller_guid: job.controller_guid,
                eval_output: &job.eval_output,
                overrides,
                assets,
                warp_targets: root_motion.warp_targets_for(job.entity_bits),
                warp_names: Some(&reg.names.warp_names),
                entity_pos: job.entity_pos,
                entity_rot: job.entity_rot,
                apply_root_motion: job.apply_root_motion,
                dt: job.eff_dt,
                motion_query: job.motion_query,
            },
        );
        return;
    }

    job.root_delta = extract_entity_root_motion_isolated(
        &RootMotionEvalContext {
            eff_dt: job.eff_dt,
            entity_pos: job.entity_pos,
            entity_rot: job.entity_rot,
            apply_root_motion: job.apply_root_motion,
            overrides,
            assets,
            warp_targets: root_motion.warp_targets_for(job.entity_bits),
            warp_names: Some(&reg.names.warp_names),
        },
        &job.eval_output,
        &mut job.tracker,
    );
}

#[cfg(feature = "2d")]
fn apply_2d_pose_to_entity(
    world: &mut World,
    entity: Entity,
    pose: &EvaluatedSprite2DPose,
    assets: &AnimatorAssetStore,
) {
    if !pose.has_visual_frame && pose.transform.authored_mask == 0 && pose.color.authored_mask == 0
    {
        return;
    }

    if let Ok(sprite) = world.get_mut::<SpriteRenderer>(entity) {
        if pose.has_visual_frame {
            sprite.uv_rect = pose.uv_rect;
            sprite.flip_x = pose.flip_x;
            sprite.flip_y = pose.flip_y;
            if let Some(pivot) = pose.pivot {
                sprite.pivot = pivot;
            }
            if let Some(tex_guid) = pose.texture_guid
                && let Some(handle) = assets.texture_handle(tex_guid)
            {
                sprite.texture = Some(handle);
            }
        }
        for (idx, val) in pose.color.tint.iter().enumerate() {
            if (pose.color.authored_mask & (1 << idx)) != 0 && val.is_finite() {
                sprite.tint[idx] = *val;
            }
        }
    }

    let mask = pose.transform.authored_mask;
    if (mask & (AUTHORED_POS_X | AUTHORED_POS_Y)) != 0
        && let Ok(pos) = world.get_mut::<Position>(entity)
    {
        if (mask & AUTHORED_POS_X) != 0 && pose.transform.position[0].is_finite() {
            pos.x = pose.transform.position[0];
        }
        if (mask & AUTHORED_POS_Y) != 0 && pose.transform.position[1].is_finite() {
            pos.y = pose.transform.position[1];
        }
    }
    if (mask & AUTHORED_ROTATION) != 0
        && pose.transform.rotation_rad.is_finite()
        && let Ok(rot) = world.get_mut::<Rotation>(entity)
    {
        let q = Quat::from_rotation_z(pose.transform.rotation_rad);
        rot.x = q.x;
        rot.y = q.y;
        rot.z = q.z;
        rot.w = q.w;
    }
    if (mask & (AUTHORED_SCALE_X | AUTHORED_SCALE_Y)) != 0
        && let Ok(scale) = world.get_mut::<Scale>(entity)
    {
        if (mask & AUTHORED_SCALE_X) != 0 && pose.transform.scale[0].is_finite() {
            scale.x = pose.transform.scale[0];
        }
        if (mask & AUTHORED_SCALE_Y) != 0 && pose.transform.scale[1].is_finite() {
            scale.y = pose.transform.scale[1];
        }
    }
}

fn capture_prev_state_guids(
    entity_bits: u64,
    layers: &[ae_animator::LayerRuntime],
    compiled: &ae_animator::CompiledAnimatorController,
    prev_map: &mut HashMap<u64, EntityPrevStateGuids>,
) {
    let entry = prev_map.entry(entity_bits).or_default();
    entry.clear();
    for (layer_idx, layer_rt) in layers.iter().enumerate() {
        let lid = LayerId(layer_idx as u32);
        for frame in &layer_rt.stack {
            if let Some(state_guid) = frame
                .machine_id
                .index()
                .and_then(|mi| compiled.state_machines.get(mi))
                .and_then(|m| frame.state_id.index().and_then(|si| m.states.get(si)))
                .map(|s| s.guid)
            {
                entry.push(((lid, frame.state_id.0), state_guid));
            }
        }
    }
}
