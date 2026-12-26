// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Layer runtime evaluation, sub-state machine recursion, and clip/blend sample emission.

use super::params::ParameterBank;
use super::sync::SyncGroupTracker;
use super::transitions::try_evaluate_transitions;
use crate::asset::{BlendCurve, InterruptionSource, RootMotionMode, TransitionBlendMode};
use crate::compiled::{
    CompiledAnimatorController, CompiledClipOverrideTable, CompiledState, CompiledStateMotion,
};
use crate::curves::evaluate_blend_curve;
use crate::events::{
    EventSweepSpec, accumulate_curves, close_open_windows, emit_active_warps,
    sweep_events_and_windows,
};
use crate::ids::{BlendProfileId, ClipSlotId, LayerId, StateId, StateMachineId};
use crate::output::{
    ActiveWarpWindow, ClipSample, CurveSample, EventDispatch, InertializationRequest,
    LayerEvalState, PoseGraphSample, StatePhase, StateTransitionDispatch,
};
use serde::{Deserialize, Serialize};

const MAX_TRANSITION_HOPS_PER_STEP: usize = 4;
const MAX_SUBMACHINE_DEPTH: usize = 16;

/// Active playback frame of a single state inside a layer or nested sub-state machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveMachineFrame {
    /// State machine pool index.
    pub machine_id: StateMachineId,
    /// Currently active state within `machine_id`.
    pub state_id: StateId,
    /// Normalized playback timestamp (`[0.0, 1.0)` while looping, `[0.0, 1.0]` one-shot).
    pub normalized_time: f32,
    /// Completed full loop cycles since entering or restarting this state (`0` initially).
    pub loop_count: u32,
    /// Stepper-latched completion flag (`true` only when a non-looping step hits `0.0` or `duration`).
    pub is_finished: bool,
    /// Whether effective playback speed on the last evaluated step was near zero (`<= 1e-6`).
    pub is_paused: bool,
    /// Last computed 2D blend space triangle hint (cached per frame, outside snapshot equality).
    pub blend_2d_hint: u32,
    /// Tracks open event windows matching `CompiledState::event_windows`.
    pub open_windows: Vec<bool>,
    /// True on the very first evaluation tick in this state.
    pub is_first_tick: bool,
}

/// Active transition crossfade or inertialization decay tracked on a layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveTransition {
    /// Source machine frame snapshot being blended out.
    pub from_stack: Vec<ActiveMachineFrame>,
    /// Target state ID at the current top machine.
    pub target_state: StateId,
    /// Elapsed transition time in seconds.
    pub elapsed: f32,
    /// Total transition duration in seconds.
    pub duration: f32,
    /// Crossfade vs. Inertialization strategy.
    pub blend_mode: TransitionBlendMode,
    /// Easing curve.
    pub blend_curve: BlendCurve,
    /// Optional per-bone blend profile index.
    pub blend_profile_id: Option<BlendProfileId>,
    /// Interruption source policy while active.
    pub interruption_source: InterruptionSource,
    /// Ordered interruption priority gate.
    pub ordered_interruption: bool,
    /// Origin priority recorded for `ordered_interruption`.
    pub priority: i32,
    /// Emits `InertializationRequest` on the exact frame triggered.
    pub pending_inertial_request: bool,
}

/// Live evaluation state for a single controller layer.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LayerRuntime {
    /// Stack of active machine frames (`stack[0]` is layer root; deeper entries are SubStateMachines).
    pub stack: Vec<ActiveMachineFrame>,
    /// Optional in-flight dual-pose crossfade transition.
    pub transition: Option<ActiveTransition>,
    /// Pending inertialization request emitted once on the frame an inertial transition fires.
    pub pending_inertial: Option<InertializationRequest>,
    /// Effective layer weight (`0.0..=1.0`).
    pub weight: f32,
}

/// Reusable scratch buffers avoiding per-frame allocations during blend evaluation.
#[derive(Debug, Default, Clone)]
pub(super) struct EvalScratch {
    pub(super) blend_weights: Vec<(ClipSlotId, f32, f32)>,
}

/// Parameters controlling a single layer's step execution.
pub(super) struct LayerStepCtx<'a> {
    pub(super) compiled: &'a CompiledAnimatorController,
    pub(super) overrides: &'a CompiledClipOverrideTable,
    pub(super) layer_idx: usize,
    pub(super) dt: f32,
    pub(super) instance_speed: f32,
    pub(super) params: &'a mut ParameterBank,
    pub(super) sync: &'a mut SyncGroupTracker,
    pub(super) scratch: &'a mut EvalScratch,
}

/// Output slices filled during a single layer step.
pub(super) struct LayerStepOut<'a> {
    pub(super) layers: &'a mut Vec<LayerEvalState>,
    pub(super) samples: &'a mut Vec<ClipSample>,
    pub(super) pose_graphs: &'a mut Vec<PoseGraphSample>,
    pub(super) curves: &'a mut Vec<CurveSample>,
    pub(super) warps: &'a mut Vec<ActiveWarpWindow>,
    pub(super) events: &'a mut Vec<EventDispatch>,
    pub(super) transitions: &'a mut Vec<StateTransitionDispatch>,
}

impl LayerRuntime {
    /// Initializes a layer at its root machine's entry state and emits initial `StatePhase::Enter`.
    #[must_use]
    pub fn from_layer(
        compiled: &CompiledAnimatorController,
        layer_idx: usize,
        out_transitions: &mut Vec<StateTransitionDispatch>,
    ) -> Self {
        let mut stack = Vec::new();
        let Some(layer) = compiled.layers.get(layer_idx) else {
            return Self::default();
        };
        enter_machine_recursive(
            compiled,
            layer.layer_id,
            layer.root_machine,
            0.0,
            &mut stack,
            out_transitions,
        );
        Self {
            stack,
            transition: None,
            pending_inertial: None,
            weight: layer.default_weight,
        }
    }

    /// Advances this layer by `dt` seconds, resolving transitions and emitting samples/events.
    pub(super) fn step(&mut self, ctx: &mut LayerStepCtx<'_>, out: &mut LayerStepOut<'_>) {
        let Some(layer_def) = ctx.compiled.layers.get(ctx.layer_idx) else {
            return;
        };
        let layer_id = layer_def.layer_id;

        if self.stack.is_empty() {
            enter_machine_recursive(
                ctx.compiled,
                layer_id,
                layer_def.root_machine,
                0.0,
                &mut self.stack,
                out.transitions,
            );
            if self.stack.is_empty() {
                return;
            }
        }

        advance_stack_tail(ctx, &mut self.stack, true, out.events);

        if let Some(ref mut tr) = self.transition {
            advance_stack_tail(ctx, &mut tr.from_stack, false, out.events);
            tr.elapsed += ctx.dt;
        }

        let mut hops = 0usize;
        while hops < MAX_TRANSITION_HOPS_PER_STEP {
            if !try_evaluate_transitions(self, ctx, out) {
                break;
            }
            hops += 1;
            if let Some(ref tr) = self.transition {
                if tr.duration <= 1e-5 {
                    if let Some(mut tr) = self.transition.take() {
                        close_stack_windows(ctx.compiled, &mut tr.from_stack, out.events);
                    }
                } else {
                    break;
                }
            } else if self.pending_inertial.is_some() {
                break;
            }
        }

        let (t_mode, t_dur, b_prof, inertial_req, blend_factor) =
            resolve_crossfade_state(self, ctx.compiled, out.events);

        out.layers.push(LayerEvalState {
            layer_id,
            weight: self.weight,
            mask_id: layer_def.mask_id,
            blend_mode: layer_def.blend_mode,
            transition_blend_mode: t_mode,
            transition_duration: t_dur,
            blend_profile_id: b_prof,
            inertialization_request: inertial_req,
        });

        let layer_w = if self.weight.is_finite() {
            self.weight.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut active_transition = self.transition.take();
        if let Some(ref mut tr) = active_transition
            && tr.blend_mode == TransitionBlendMode::Crossfade
        {
            let from_w = (1.0 - blend_factor).clamp(0.0, 1.0) * layer_w;
            if from_w > 1e-4 {
                emit_stack_samples(
                    ctx.compiled,
                    layer_id,
                    from_w,
                    ctx.params,
                    ctx.scratch,
                    &mut tr.from_stack,
                    out,
                );
            }
        }
        self.transition = active_transition;
        let to_w = blend_factor.clamp(0.0, 1.0) * layer_w;
        if to_w > 1e-4 {
            emit_stack_samples(
                ctx.compiled,
                layer_id,
                to_w,
                ctx.params,
                ctx.scratch,
                &mut self.stack,
                out,
            );
        }
    }
}

fn resolve_crossfade_state(
    layer: &mut LayerRuntime,
    compiled: &CompiledAnimatorController,
    out_events: &mut Vec<EventDispatch>,
) -> (
    TransitionBlendMode,
    f32,
    Option<BlendProfileId>,
    Option<InertializationRequest>,
    f32,
) {
    let mut t_mode = TransitionBlendMode::Crossfade;
    let mut t_dur = 0.0f32;
    let mut b_prof = None;
    let mut inertial_req = None;
    let mut blend_factor = 1.0f32;

    if let Some(req) = layer.pending_inertial.take() {
        t_mode = TransitionBlendMode::Inertialization;
        t_dur = req.duration;
        b_prof = req.blend_profile_id;
        inertial_req = Some(req);
    } else if let Some(ref mut tr) = layer.transition {
        t_mode = tr.blend_mode;
        t_dur = tr.duration;
        b_prof = tr.blend_profile_id;
        if tr.pending_inertial_request {
            tr.pending_inertial_request = false;
            if tr.blend_mode == TransitionBlendMode::Inertialization {
                inertial_req = Some(InertializationRequest {
                    duration: tr.duration,
                    blend_profile_id: tr.blend_profile_id,
                });
            }
        }
        if tr.duration <= 1e-5 || tr.elapsed >= tr.duration {
            close_stack_windows(compiled, &mut tr.from_stack, out_events);
            layer.transition = None;
        } else if tr.blend_mode == TransitionBlendMode::Crossfade {
            let raw_t = (tr.elapsed / tr.duration).clamp(0.0, 1.0);
            blend_factor = evaluate_blend_curve(tr.blend_curve, raw_t);
        }
    }
    (t_mode, t_dur, b_prof, inertial_req, blend_factor)
}

pub(super) fn enter_machine_recursive(
    compiled: &CompiledAnimatorController,
    layer_id: LayerId,
    machine_id: StateMachineId,
    initial_norm: f32,
    stack: &mut Vec<ActiveMachineFrame>,
    out_transitions: &mut Vec<StateTransitionDispatch>,
) {
    let mut current_machine = machine_id;
    for _ in 0..MAX_SUBMACHINE_DEPTH {
        let Some(m_idx) = current_machine.index() else {
            return;
        };
        let Some(machine) = compiled.state_machines.get(m_idx) else {
            return;
        };
        let Some(entry_id) = machine.entry_state else {
            return;
        };
        let Some(s_idx) = entry_id.index() else {
            return;
        };
        let Some(st) = machine.states.get(s_idx) else {
            return;
        };

        let start_norm = if initial_norm.is_finite() {
            wrap_loop_norm(initial_norm)
        } else {
            st.cycle_offset
        };
        stack.push(ActiveMachineFrame {
            machine_id: current_machine,
            state_id: entry_id,
            normalized_time: start_norm,
            loop_count: 0,
            is_finished: false,
            is_paused: false,
            blend_2d_hint: 0,
            open_windows: vec![false; st.event_windows.len()],
            is_first_tick: true,
        });
        out_transitions.push(StateTransitionDispatch {
            layer_id,
            state_id: entry_id,
            phase: StatePhase::Enter,
        });

        if let CompiledStateMotion::SubStateMachine(child_m) = st.motion {
            current_machine = child_m;
        } else {
            return;
        }
    }
}

pub(super) fn close_stack_windows(
    compiled: &CompiledAnimatorController,
    stack: &mut [ActiveMachineFrame],
    out_events: &mut Vec<EventDispatch>,
) {
    for frame in stack.iter_mut().rev() {
        if let Some(st) = lookup_state(compiled, frame.machine_id, frame.state_id) {
            close_open_windows(&st.event_windows, &mut frame.open_windows, out_events);
        }
    }
}

pub(super) fn close_stack_with_transitions(
    compiled: &CompiledAnimatorController,
    layer_id: LayerId,
    stack: &mut Vec<ActiveMachineFrame>,
    from_depth: usize,
    out_events: &mut Vec<EventDispatch>,
    out_transitions: &mut Vec<StateTransitionDispatch>,
) {
    while stack.len() > from_depth {
        if let Some(mut frame) = stack.pop() {
            if let Some(st) = lookup_state(compiled, frame.machine_id, frame.state_id) {
                close_open_windows(&st.event_windows, &mut frame.open_windows, out_events);
            }
            out_transitions.push(StateTransitionDispatch {
                layer_id,
                state_id: frame.state_id,
                phase: StatePhase::Exit,
            });
        }
    }
}

fn advance_stack_tail(
    ctx: &mut LayerStepCtx<'_>,
    stack: &mut [ActiveMachineFrame],
    dominates_sync: bool,
    out_events: &mut Vec<EventDispatch>,
) {
    let Some(leaf) = stack.last_mut() else {
        return;
    };
    let Some(st) = lookup_state(ctx.compiled, leaf.machine_id, leaf.state_id) else {
        return;
    };

    if let Some(mt_param) = st.motion_time_param {
        let mt = ctx.params.get_float(mt_param);
        let prev = leaf.normalized_time;
        let next = if mt.is_finite() {
            mt.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let delta = (next - prev).max(0.0);
        sweep_events_and_windows(
            &EventSweepSpec {
                events: &st.events,
                windows: &st.event_windows,
                prev_norm: prev,
                delta_norm: delta,
                looping: false,
                is_first_tick: leaf.is_first_tick,
            },
            &mut leaf.open_windows,
            out_events,
        );
        leaf.is_first_tick = false;
        leaf.is_paused = false;
        leaf.normalized_time = next;
        return;
    }

    let inst_speed = if ctx.instance_speed.is_finite() {
        ctx.instance_speed
    } else {
        1.0
    };
    let raw_eff_speed =
        compute_state_effective_speed(st, inst_speed, &|id| ctx.params.get_float(id));
    let paused = !raw_eff_speed.is_finite() || raw_eff_speed.abs() <= 1.0e-6;
    leaf.is_paused = paused;

    let dur = compute_state_clip_duration(
        st,
        ctx.overrides,
        &|id| ctx.params.get_float(id),
        &mut leaf.blend_2d_hint,
        &mut ctx.scratch.blend_weights,
    );
    let delta_norm = if paused || ctx.dt <= 0.0 || !ctx.dt.is_finite() {
        0.0
    } else {
        (ctx.dt * raw_eff_speed) / dur.max(0.01)
    };

    let prev = leaf.normalized_time;
    sweep_events_and_windows(
        &EventSweepSpec {
            events: &st.events,
            windows: &st.event_windows,
            prev_norm: prev,
            delta_norm,
            looping: st.looping,
            is_first_tick: leaf.is_first_tick,
        },
        &mut leaf.open_windows,
        out_events,
    );
    leaf.is_first_tick = false;

    if !paused && delta_norm != 0.0 {
        let raw_next = prev + delta_norm;
        if st.looping {
            if delta_norm > 0.0 && raw_next >= 1.0 {
                let wraps = (raw_next.floor().max(0.0)) as u32;
                leaf.loop_count = leaf.loop_count.saturating_add(wraps);
            } else if delta_norm < 0.0 && raw_next <= 0.0 && (prev > 0.0 || raw_next <= -1.0) {
                let wraps = if prev == 0.0 {
                    ((-raw_next).floor().max(0.0)) as u32
                } else {
                    (-raw_next.div_euclid(1.0)) as u32
                };
                leaf.loop_count = leaf.loop_count.saturating_add(wraps);
            }
            leaf.normalized_time = wrap_loop_norm(raw_next);
            leaf.is_finished = false;
        } else if delta_norm > 0.0 {
            if raw_next >= 1.0 {
                leaf.normalized_time = 1.0;
                leaf.is_finished = true;
            } else {
                leaf.normalized_time = raw_next;
            }
        } else if prev > 0.0 && raw_next <= 0.0 {
            // Only mark reverse finish after real backward progression hits or crosses 0.0.
            leaf.normalized_time = 0.0;
            leaf.is_finished = true;
        } else {
            leaf.normalized_time = raw_next.max(0.0);
        }
    }

    let layer_sync = ctx
        .compiled
        .layers
        .get(ctx.layer_idx)
        .and_then(|l| l.sync_group);
    if dominates_sync && let Some(sg) = st.sync_group.or(layer_sync) {
        ctx.sync
            .submit_leader(sg, leaf.normalized_time, delta_norm, 1.0);
    }
}

fn emit_stack_samples(
    compiled: &CompiledAnimatorController,
    layer_id: LayerId,
    weight: f32,
    params: &ParameterBank,
    scratch: &mut EvalScratch,
    stack: &mut [ActiveMachineFrame],
    out: &mut LayerStepOut<'_>,
) {
    let Some(frame) = stack.last_mut() else {
        return;
    };
    let Some(st) = lookup_state(compiled, frame.machine_id, frame.state_id) else {
        return;
    };

    let mirror = st.mirror ^ st.mirror_param.is_some_and(|p| params.get_bool(p));
    accumulate_curves(&st.curves, frame.normalized_time, weight, out.curves);
    emit_active_warps(&st.warp_windows, frame.normalized_time, out.warps);

    match &st.motion {
        CompiledStateMotion::MissingFallback | CompiledStateMotion::SubStateMachine(_) => {}
        CompiledStateMotion::PoseGraph(graph_id) => {
            if weight > 1e-4 {
                out.pose_graphs.push(PoseGraphSample {
                    graph_id: *graph_id,
                    graph_guid: compiled.find_pose_graph_guid(*graph_id).unwrap_or(0),
                    layer_id,
                    normalized_time: frame.normalized_time,
                    weight,
                    root_motion_mode: st.root_motion_mode,
                    mirror,
                });
            }
        }
        CompiledStateMotion::Clip(slot) => {
            out.samples.push(ClipSample {
                clip_slot: *slot,
                layer_id,
                normalized_time: frame.normalized_time,
                weight,
                slot_id: None,
                root_motion_mode: st.root_motion_mode,
                mirror,
            });
        }
        CompiledStateMotion::BlendTree1D { param, points, .. } => {
            sample_blend_1d(params.get_float(*param), points, &mut scratch.blend_weights);
            push_weighted_clips(
                &scratch.blend_weights,
                layer_id,
                frame.normalized_time,
                weight,
                st.root_motion_mode,
                mirror,
                out.samples,
            );
        }
        CompiledStateMotion::BlendTree2D(bs) => {
            let px = params.get_float(bs.param_x);
            let py = params.get_float(bs.param_y);
            bs.sample_weights(
                [px, py],
                &mut frame.blend_2d_hint,
                &mut scratch.blend_weights,
            );
            push_weighted_clips(
                &scratch.blend_weights,
                layer_id,
                frame.normalized_time,
                weight,
                st.root_motion_mode,
                mirror,
                out.samples,
            );
        }
        CompiledStateMotion::BlendTreeDirect { entries } => {
            for e in entries {
                let w = params.get_float(e.weight_param).clamp(0.0, 1.0) * weight;
                if w > 1e-4 {
                    out.samples.push(ClipSample {
                        clip_slot: e.clip_slot,
                        layer_id,
                        normalized_time: frame.normalized_time,
                        weight: w,
                        slot_id: None,
                        root_motion_mode: st.root_motion_mode,
                        mirror,
                    });
                }
            }
        }
    }
}

fn push_weighted_clips(
    weights: &[(ClipSlotId, f32, f32)],
    layer_id: LayerId,
    normalized_time: f32,
    layer_weight: f32,
    root_motion_mode: RootMotionMode,
    mirror: bool,
    out_samples: &mut Vec<ClipSample>,
) {
    for &(clip_slot, w, _) in weights {
        let final_w = w * layer_weight;
        if final_w > 1e-4 {
            out_samples.push(ClipSample {
                clip_slot,
                layer_id,
                normalized_time,
                weight: final_w,
                slot_id: None,
                root_motion_mode,
                mirror,
            });
        }
    }
}

fn sample_blend_1d(
    value: f32,
    points: &[crate::compiled::CompiledBlendPoint1D],
    out: &mut Vec<(ClipSlotId, f32, f32)>,
) {
    out.clear();
    if points.is_empty() {
        return;
    }
    let v = if value.is_finite() { value } else { 0.0 };
    if points.len() == 1 || v <= points[0].threshold {
        out.push((points[0].clip_slot, 1.0, points[0].speed));
        return;
    }
    let last = points.len() - 1;
    if v >= points[last].threshold {
        out.push((points[last].clip_slot, 1.0, points[last].speed));
        return;
    }
    let idx = points
        .partition_point(|p| p.threshold <= v)
        .saturating_sub(1)
        .min(last - 1);
    let p0 = points[idx];
    let p1 = points[idx + 1];
    let span = p1.threshold - p0.threshold;
    if span <= 1e-6 {
        out.push((p0.clip_slot, 1.0, p0.speed));
        return;
    }
    let t = ((v - p0.threshold) / span).clamp(0.0, 1.0);
    if 1.0 - t > 1e-4 {
        out.push((p0.clip_slot, 1.0 - t, p0.speed));
    }
    if t > 1e-4 {
        out.push((p1.clip_slot, t, p1.speed));
    }
}

#[inline]
pub(super) fn wrap_loop_norm(raw: f32) -> f32 {
    let wrapped = raw.rem_euclid(1.0);
    if !wrapped.is_finite() || wrapped >= 1.0 {
        0.0
    } else {
        wrapped.max(0.0)
    }
}

fn slot_duration(slot: ClipSlotId, overrides: &CompiledClipOverrideTable) -> f32 {
    slot.index()
        .and_then(|i| overrides.slot_durations.get(i).copied())
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(1.0)
}

fn weighted_duration(
    weights: &[(ClipSlotId, f32, f32)],
    overrides: &CompiledClipOverrideTable,
) -> Option<f32> {
    let mut sum_w = 0.0f32;
    let mut sum_d = 0.0f32;
    for &(slot, w, _) in weights {
        if w > 1e-4 {
            sum_w += w;
            sum_d += w * slot_duration(slot, overrides);
        }
    }
    if sum_w > 1e-4 {
        Some(sum_d / sum_w)
    } else {
        None
    }
}

/// Computes effective playback speed (`instance_speed * st.speed * speed_param`), returning `0.0`
/// when non-finite.
#[inline]
#[must_use]
pub fn compute_state_effective_speed(
    st: &CompiledState,
    instance_speed: f32,
    get_float: &dyn Fn(crate::ids::ParamId) -> f32,
) -> f32 {
    let inst = if instance_speed.is_finite() {
        instance_speed
    } else {
        1.0
    };
    let mult = st.speed_param.map_or(1.0, get_float);
    let raw = inst * st.speed * mult;
    if raw.is_finite() { raw } else { 0.0 }
}

/// Computes effective clip duration in seconds for `st`, using live blend weights for `BlendTree*`.
#[must_use]
pub fn compute_state_clip_duration(
    st: &CompiledState,
    overrides: &CompiledClipOverrideTable,
    get_float: &dyn Fn(crate::ids::ParamId) -> f32,
    blend_2d_hint: &mut u32,
    blend_weights: &mut Vec<(ClipSlotId, f32, f32)>,
) -> f32 {
    match &st.motion {
        CompiledStateMotion::Clip(slot) => slot_duration(*slot, overrides),
        CompiledStateMotion::BlendTree1D { param, points, .. } => {
            sample_blend_1d(get_float(*param), points, blend_weights);
            weighted_duration(blend_weights, overrides).unwrap_or_else(|| {
                points
                    .first()
                    .map_or(1.0, |p| slot_duration(p.clip_slot, overrides))
            })
        }
        CompiledStateMotion::BlendTree2D(bs) => {
            let px = get_float(bs.param_x);
            let py = get_float(bs.param_y);
            bs.sample_weights([px, py], blend_2d_hint, blend_weights);
            weighted_duration(blend_weights, overrides).unwrap_or_else(|| {
                bs.points
                    .first()
                    .map_or(1.0, |p| slot_duration(p.clip_slot, overrides))
            })
        }
        CompiledStateMotion::BlendTreeDirect { entries } => {
            let mut sum_w = 0.0f32;
            let mut sum_d = 0.0f32;
            for entry in entries {
                let w = get_float(entry.weight_param).clamp(0.0, 1.0);
                if w > 1e-4 {
                    sum_w += w;
                    sum_d += w * slot_duration(entry.clip_slot, overrides);
                }
            }
            if sum_w > 1e-4 {
                sum_d / sum_w
            } else {
                entries
                    .first()
                    .map_or(1.0, |e| slot_duration(e.clip_slot, overrides))
            }
        }
        _ => 1.0,
    }
}

pub(super) fn lookup_state(
    compiled: &CompiledAnimatorController,
    machine_id: StateMachineId,
    state_id: StateId,
) -> Option<&CompiledState> {
    let m = compiled.state_machines.get(machine_id.index()?)?;
    m.states.get(state_id.index()?)
}
