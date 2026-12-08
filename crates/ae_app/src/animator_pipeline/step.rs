// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Strict 6-step animation frame pipeline uniting Step-1 script command ingestion, Step-2
//! controller evaluation, Step-3 `rayon` isolated parallel pose/frame evaluation merged in
//! deterministic ascending `Entity::to_bits()` order, Step-4 fixed-step root motion physics,
//! Step-5 `alpha`-interpolated & cached IK queries, and Step-6 script callback ordering.

use super::assets::{AnimatorAssetStore, RegisteredController};
use super::ik_cache::{IkInterpolationCache, IkPassMetrics};
use super::root_motion::{
    PendingRootMotion, RootMotionAccumulator, RootMotionEntityState, RootMotionEvalContext,
    extract_entity_root_motion_isolated,
};
#[cfg(feature = "2d")]
use ae_2d::animation::{
    AUTHORED_POS_X, AUTHORED_POS_Y, AUTHORED_ROTATION, AUTHORED_SCALE_X, AUTHORED_SCALE_Y,
    EvaluatedSprite2DPose, SpriteEvaluator2D,
};
use ae_animator::{
    AnimatorEvalOutput, CompiledClipOverrideTable, LayerId, MontagePlayRequest, StableNodeId,
    StatePhase,
};
use ae_ecs::{Entity, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::{Animator, AnimatorCullingMode, AssetGuid, Position, Rotation};
#[cfg(feature = "2d")]
use ae_plugin_api::{Scale, SpriteRenderer};
use ae_scripting::{
    AnimationWindowPhase, AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand,
    AnimatorScriptEvent, AnimatorStatePhase, EntityAnimatorSnapshot,
};
use ae_transform::glam::{Quat, Vec3};
use rayon::prelude::*;
use std::collections::HashMap;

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
    #[cfg(feature = "2d")]
    skip_visual_apply: bool,
    eval_output: AnimatorEvalOutput,
    tracker: RootMotionEntityState,
    root_delta: PendingRootMotion,
    #[cfg(feature = "2d")]
    pose_2d: EvaluatedSprite2DPose,
}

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
    prev_state_guids: HashMap<u64, HashMap<(LayerId, u32), StableNodeId>>,
    pending_script_events: Vec<AnimatorScriptEvent>,
    job_scratch: Vec<EvalJob>,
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
        self.job_scratch.clear();
        read_cache.clear_entries();

        self.collect_and_step_controllers(world, dt);

        if self.job_scratch.is_empty() {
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
        let ik = self
            .ik_cache
            .run_interpolated_ik_pass(world, physics_world, alpha);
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

    /// Clears all transient frame queues, cached read/IK/root states when changing modes.
    pub fn reset_for_mode_transition(&mut self) {
        self.root_motion.clear();
        self.ik_cache.clear();
        self.prev_state_guids.clear();
        self.pending_script_events.clear();
        self.job_scratch.clear();
        self.last_metrics = AnimatorStepMetrics::default();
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
        let mut ordered_entities: Vec<(u64, Entity)> = world
            .query::<(Entity, &Animator)>()
            .iter()
            .map(|(entity, _)| (entity.to_bits().get(), entity))
            .collect();
        ordered_entities.sort_unstable_by_key(|(bits, _)| *bits);

        let assets = &self.assets;
        let montages = assets.montages();

        for (entity_bits, entity) in ordered_entities {
            let entity_pos = world
                .get_copied::<Position>(entity)
                .map_or(Vec3::ZERO, |p| Vec3::new(p.x, p.y, p.z));
            let entity_rot = world
                .get_copied::<Rotation>(entity)
                .map_or(Quat::IDENTITY, |r| {
                    Quat::from_xyzw(r.x, r.y, r.z, r.w).normalize()
                });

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
            #[cfg(feature = "2d")]
            let skip_visual_apply = anim.culling_mode == AnimatorCullingMode::CullUpdateTransforms;
            let eff_dt = anim.effective_dt(dt);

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

            let mut eval_output = AnimatorEvalOutput::default();
            inst.evaluate(&reg.compiled, overrides, montages, eff_dt, &mut eval_output);

            let tracker = self.root_motion.snapshot_tracker(entity_bits);
            self.job_scratch.push(EvalJob {
                entity_bits,
                entity,
                controller_guid,
                override_guid,
                entity_pos,
                entity_rot,
                eff_dt,
                apply_root_motion,
                #[cfg(feature = "2d")]
                skip_visual_apply,
                eval_output,
                tracker,
                root_delta: PendingRootMotion::default(),
                #[cfg(feature = "2d")]
                pose_2d: EvaluatedSprite2DPose::default(),
            });
        }
    }

    fn merge_worker_outputs(&mut self, world: &mut World, read_cache: &mut AnimatorReadCache) {
        let jobs = std::mem::take(&mut self.job_scratch);
        for job in &jobs {
            self.root_motion.merge_worker_result(
                job.entity_bits,
                job.tracker.clone(),
                job.root_delta,
            );

            #[cfg(feature = "2d")]
            if !job.skip_visual_apply {
                apply_2d_pose_to_entity(world, job.entity, &job.pose_2d, &self.assets);
            }

            let Some(reg) = self.assets.controller(job.controller_guid) else {
                continue;
            };
            if let Ok(anim) = world.get_mut::<Animator>(job.entity)
                && let Some(ref inst) = anim.runtime
            {
                let snap = read_cache.entry_mut(job.entity_bits);
                populate_read_snapshot(inst, reg, &job.eval_output, snap);
                #[cfg(feature = "2d")]
                merge_2d_curves_into_snapshot(&job.pose_2d, reg, snap);

                queue_step6_events(
                    job.entity_bits,
                    &job.eval_output,
                    inst,
                    reg,
                    self.prev_state_guids.get(&job.entity_bits),
                    &mut self.pending_script_events,
                );
            }
        }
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
    prev_map: &mut HashMap<u64, HashMap<(LayerId, u32), StableNodeId>>,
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
                entry.insert((lid, frame.state_id.0), state_guid);
            }
        }
    }
}

fn populate_read_snapshot(
    inst: &ae_animator::AnimatorInstance,
    reg: &RegisteredController,
    eval_output: &AnimatorEvalOutput,
    snap: &mut EntityAnimatorSnapshot,
) {
    for (idx, desc) in reg.compiled.parameters.iter().enumerate() {
        let name = reg
            .names
            .param_name(ae_animator::ParamId(idx as u32))
            .unwrap_or("");
        if name.is_empty() {
            continue;
        }
        let pid = ae_animator::ParamId(idx as u32);
        match desc.default_value {
            ae_animator::CompiledParamDefault::Bool(_) => {
                snap.bool_params
                    .push((name.to_owned(), inst.params.get_bool(pid)));
            }
            ae_animator::CompiledParamDefault::Int(_) => {
                snap.int_params
                    .push((name.to_owned(), inst.params.get_int(pid)));
            }
            ae_animator::CompiledParamDefault::Float { .. } => {
                snap.float_params
                    .push((name.to_owned(), inst.params.get_float(pid)));
            }
            ae_animator::CompiledParamDefault::Trigger => {
                snap.bool_params
                    .push((name.to_owned(), inst.params.get_trigger(pid)));
            }
        }
    }

    for curve in &eval_output.curves {
        if let Some(name) = reg.names.curve_name(curve.curve_id)
            && !name.is_empty()
        {
            snap.curves.push((name.to_owned(), curve.value));
        }
    }

    for (layer_idx, layer_rt) in inst.layers.iter().enumerate() {
        for frame in &layer_rt.stack {
            let state_name = frame
                .machine_id
                .index()
                .and_then(|mi| reg.compiled.state_machines.get(mi))
                .and_then(|m| frame.state_id.index().and_then(|si| m.states.get(si)))
                .and_then(|s| reg.names.state_names_by_guid.get(&s.guid))
                .map(String::as_str)
                .unwrap_or("");
            if !state_name.is_empty() {
                snap.active_states
                    .push((layer_idx as u32, state_name.to_owned()));
            }
        }
    }
}

#[cfg(feature = "2d")]
fn merge_2d_curves_into_snapshot(
    pose: &EvaluatedSprite2DPose,
    reg: &RegisteredController,
    snap: &mut EntityAnimatorSnapshot,
) {
    for curve in &pose.curves {
        let Some(name) = reg.names.curve_name(curve.curve_id) else {
            continue;
        };
        if let Some((_, existing)) = snap.curves.iter_mut().find(|(n, _)| n == name) {
            *existing = curve.value;
        } else {
            snap.curves.push((name.to_owned(), curve.value));
        }
    }
}

fn queue_step6_events(
    entity_bits: u64,
    eval_output: &AnimatorEvalOutput,
    inst: &ae_animator::AnimatorInstance,
    reg: &RegisteredController,
    prev_guids: Option<&HashMap<(LayerId, u32), StableNodeId>>,
    out: &mut Vec<AnimatorScriptEvent>,
) {
    for trans in &eval_output.transitions {
        let state_name = resolve_transition_state_name(trans, inst, reg, prev_guids);
        let phase = match trans.phase {
            StatePhase::Enter => AnimatorStatePhase::Enter,
            StatePhase::Exit => AnimatorStatePhase::Exit,
        };
        out.push(AnimatorScriptEvent::StateTransition {
            entity_bits,
            layer_id: trans.layer_id.0,
            state_name,
            state_id: trans.state_id.0,
            phase,
        });
    }

    for ev in &eval_output.events {
        let event_name = reg.names.event_name(ev.event_id).to_owned();
        if ev.phase == ae_animator::EventPhase::Point {
            out.push(AnimatorScriptEvent::PointEvent {
                entity_bits,
                event_name,
                event_id: ev.event_id.0,
                float_val: ev.float_val,
                int_val: ev.int_val,
            });
        } else {
            let phase = match ev.phase {
                ae_animator::EventPhase::Point => AnimationWindowPhase::Point,
                ae_animator::EventPhase::WindowStart => AnimationWindowPhase::Start,
                ae_animator::EventPhase::WindowTick => AnimationWindowPhase::Tick,
                ae_animator::EventPhase::WindowEnd => AnimationWindowPhase::End,
            };
            out.push(AnimatorScriptEvent::EventWindow {
                entity_bits,
                event_name,
                event_id: ev.event_id.0,
                phase,
                float_val: ev.float_val,
                int_val: ev.int_val,
            });
        }
    }
}

fn resolve_transition_state_name(
    trans: &ae_animator::StateTransitionDispatch,
    inst: &ae_animator::AnimatorInstance,
    reg: &RegisteredController,
    prev_guids: Option<&HashMap<(LayerId, u32), StableNodeId>>,
) -> String {
    if trans.phase == StatePhase::Enter
        && let Some(layer_rt) = trans.layer_id.index().and_then(|i| inst.layers.get(i))
    {
        for frame in layer_rt.stack.iter().rev() {
            if frame.state_id == trans.state_id
                && let Some(name) = frame
                    .machine_id
                    .index()
                    .and_then(|mi| reg.compiled.state_machines.get(mi))
                    .and_then(|m| frame.state_id.index().and_then(|si| m.states.get(si)))
                    .and_then(|s| reg.names.state_names_by_guid.get(&s.guid))
            {
                return name.clone();
            }
        }
    } else if trans.phase == StatePhase::Exit
        && let Some(guid) = prev_guids.and_then(|m| m.get(&(trans.layer_id, trans.state_id.0)))
        && let Some(name) = reg.names.state_names_by_guid.get(guid)
    {
        return name.clone();
    }

    reg.names
        .root_state_names
        .get(&(trans.layer_id, trans.state_id))
        .cloned()
        .unwrap_or_default()
}