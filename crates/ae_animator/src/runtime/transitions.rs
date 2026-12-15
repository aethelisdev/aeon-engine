// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! State machine transition evaluation, AnyState guards, interruption policies, and phase matching.

use super::params::ParameterBank;
use super::state_machine::{
    ActiveMachineFrame, ActiveTransition, LayerRuntime, LayerStepCtx, LayerStepOut,
    close_stack_windows, close_stack_with_transitions, enter_machine_recursive, lookup_state,
};
use crate::asset::{InterruptionSource, TransitionBlendMode};
use crate::compiled::{CompiledTransition, CompiledTransitionTarget};
use crate::ids::StateId;
use crate::output::{InertializationRequest, StatePhase, StateTransitionDispatch};

/// Evaluates outgoing or interrupting transitions for the active layer stack.
pub(super) fn try_evaluate_transitions(
    layer: &mut LayerRuntime,
    ctx: &mut LayerStepCtx<'_>,
    out: &mut LayerStepOut<'_>,
) -> bool {
    let active_norm = layer.stack.last().map_or(0.0, |f| f.normalized_time);

    if let Some(ref tr) = layer.transition {
        return try_interrupt_transition(layer, tr.interruption_source, ctx, out);
    }

    let depth_count = layer.stack.len();
    for depth in (0..depth_count).rev() {
        let frame = &layer.stack[depth];
        let Some(m_idx) = frame.machine_id.index() else {
            continue;
        };
        let Some(machine) = ctx.compiled.state_machines.get(m_idx) else {
            continue;
        };
        let frame_state = frame.state_id;
        let frame_norm = if depth == depth_count - 1 {
            active_norm
        } else {
            frame.normalized_time
        };

        if let Some(tr_idx) = find_firing_transition(
            &machine.any_state_transitions,
            ctx.params,
            frame_norm,
            Some(frame_state),
            true,
        ) {
            let tr = &machine.any_state_transitions[tr_idx];
            execute_transition(layer, depth, tr, ctx, out);
            return true;
        }

        if let Some(s_idx) = frame_state.index()
            && let Some(bucket) = machine.per_state_transitions.get(s_idx)
            && let Some(tr_idx) =
                find_firing_transition(bucket, ctx.params, frame_norm, None, false)
        {
            let tr = &bucket[tr_idx];
            execute_transition(layer, depth, tr, ctx, out);
            return true;
        }
    }
    false
}

fn try_interrupt_transition(
    layer: &mut LayerRuntime,
    source: InterruptionSource,
    ctx: &mut LayerStepCtx<'_>,
    out: &mut LayerStepOut<'_>,
) -> bool {
    if source == InterruptionSource::None {
        return false;
    }
    let Some(ref active_tr) = layer.transition else {
        return false;
    };
    let check_current_first = matches!(
        source,
        InterruptionSource::CurrentState | InterruptionSource::CurrentThenNext
    );
    let check_both = matches!(
        source,
        InterruptionSource::CurrentThenNext | InterruptionSource::NextThenCurrent
    );
    let active_prio = active_tr.ordered_interruption.then_some(active_tr.priority);

    if check_current_first {
        if let Some(src_frame) = active_tr.from_stack.last()
            && let Some(m_idx) = src_frame.machine_id.index()
            && let Some(machine) = ctx.compiled.state_machines.get(m_idx)
            && let Some(s_idx) = src_frame.state_id.index()
            && let Some(bucket) = machine.per_state_transitions.get(s_idx)
            && let Some(ti) =
                find_interrupting_tr(bucket, ctx.params, src_frame.normalized_time, active_prio)
        {
            let depth = active_tr.from_stack.len() - 1;
            let tr = &bucket[ti];
            execute_transition(layer, depth, tr, ctx, out);
            return true;
        }
        if !check_both {
            return false;
        }
    }

    if let Some(dst_frame) = layer.stack.last()
        && let Some(m_idx) = dst_frame.machine_id.index()
        && let Some(machine) = ctx.compiled.state_machines.get(m_idx)
    {
        if let Some(ti) = find_interrupting_tr(
            &machine.any_state_transitions,
            ctx.params,
            dst_frame.normalized_time,
            active_prio,
        ) {
            let depth = layer.stack.len() - 1;
            let tr = &machine.any_state_transitions[ti];
            let blocks_self = !tr.can_transition_to_self
                && matches!(tr.target, CompiledTransitionTarget::State(s) if s == dst_frame.state_id);
            if !blocks_self {
                execute_transition(layer, depth, tr, ctx, out);
                return true;
            }
        }
        if let Some(s_idx) = dst_frame.state_id.index()
            && let Some(bucket) = machine.per_state_transitions.get(s_idx)
            && let Some(ti) =
                find_interrupting_tr(bucket, ctx.params, dst_frame.normalized_time, active_prio)
        {
            let depth = layer.stack.len() - 1;
            let tr = &bucket[ti];
            execute_transition(layer, depth, tr, ctx, out);
            return true;
        }
    }
    false
}

fn find_interrupting_tr(
    bucket: &[CompiledTransition],
    params: &ParameterBank,
    norm_time: f32,
    min_priority: Option<i32>,
) -> Option<usize> {
    let any_solo = bucket.iter().any(|t| !t.mute && t.solo);
    for (idx, tr) in bucket.iter().enumerate() {
        if tr.mute || (any_solo && !tr.solo) || tr.has_broken_condition {
            continue;
        }
        if let Some(min_p) = min_priority
            && tr.priority <= min_p
        {
            continue;
        }
        if tr.has_exit_time && norm_time < tr.exit_time {
            continue;
        }
        if params.conditions_satisfied(&tr.conditions) {
            return Some(idx);
        }
    }
    None
}

fn find_firing_transition(
    bucket: &[CompiledTransition],
    params: &ParameterBank,
    norm_time: f32,
    current_state_for_any: Option<StateId>,
    is_any_state: bool,
) -> Option<usize> {
    let any_solo = bucket.iter().any(|t| !t.mute && t.solo);
    for (idx, tr) in bucket.iter().enumerate() {
        if tr.mute || (any_solo && !tr.solo) || tr.has_broken_condition {
            continue;
        }
        if is_any_state
            && !tr.can_transition_to_self
            && let (Some(cur), CompiledTransitionTarget::State(dst)) =
                (current_state_for_any, tr.target)
            && cur == dst
        {
            continue;
        }
        if tr.has_exit_time && norm_time < tr.exit_time {
            continue;
        }
        if params.conditions_satisfied(&tr.conditions) {
            return Some(idx);
        }
    }
    None
}

fn execute_transition(
    layer: &mut LayerRuntime,
    depth: usize,
    tr: &CompiledTransition,
    ctx: &mut LayerStepCtx<'_>,
    out: &mut LayerStepOut<'_>,
) {
    let compiled = ctx.compiled;
    let layer_def = compiled.layers[ctx.layer_idx];
    let layer_id = layer_def.layer_id;

    // Only consume triggers AFTER transition is confirmed to fire!
    ctx.params.consume_transition_triggers(&tr.conditions);

    let prev_stack = if tr.duration > 1e-5 && tr.blend_mode == TransitionBlendMode::Crossfade {
        Some(layer.stack.clone())
    } else {
        None
    };
    let src_machine = layer.stack[depth].machine_id;
    let src_state = layer.stack[depth].state_id;

    close_stack_with_transitions(
        compiled,
        layer_id,
        &mut layer.stack,
        depth,
        out.events,
        out.transitions,
    );

    match tr.target {
        CompiledTransitionTarget::Exit => {
            if depth == 0 {
                enter_machine_recursive(
                    compiled,
                    layer_id,
                    layer_def.root_machine,
                    0.0,
                    &mut layer.stack,
                    out.transitions,
                );
            } else {
                let pm = layer.stack[depth - 1].machine_id;
                enter_machine_recursive(
                    compiled,
                    layer_id,
                    pm,
                    0.0,
                    &mut layer.stack,
                    out.transitions,
                );
            }
        }
        CompiledTransitionTarget::State(dst_state) => {
            enter_target_state(
                layer,
                src_machine,
                src_state,
                dst_state,
                ctx,
                out.transitions,
            );
        }
    }

    if let Some(mut old_tr) = layer.transition.take() {
        close_stack_windows(compiled, &mut old_tr.from_stack, out.events);
    }

    let target_state_id = layer.stack.last().map_or(StateId(0), |f| f.state_id);
    if tr.duration > 1e-5 {
        if tr.blend_mode == TransitionBlendMode::Inertialization {
            layer.pending_inertial = Some(InertializationRequest {
                duration: tr.duration,
                blend_profile_id: tr.blend_profile_id,
            });
        } else if let Some(from_stack) = prev_stack {
            layer.transition = Some(ActiveTransition {
                from_stack,
                target_state: target_state_id,
                elapsed: 0.0,
                duration: tr.duration,
                blend_mode: tr.blend_mode,
                blend_curve: tr.blend_curve,
                blend_profile_id: tr.blend_profile_id,
                interruption_source: tr.interruption_source,
                ordered_interruption: tr.ordered_interruption,
                priority: tr.priority,
                pending_inertial_request: false,
            });
        }
    } else {
        layer.pending_inertial = None;
    }
}

fn enter_target_state(
    layer: &mut LayerRuntime,
    src_machine: crate::ids::StateMachineId,
    src_state: StateId,
    dst_state: StateId,
    ctx: &mut LayerStepCtx<'_>,
    out_transitions: &mut Vec<StateTransitionDispatch>,
) {
    let compiled = ctx.compiled;
    let layer_def = compiled.layers[ctx.layer_idx];
    let layer_id = layer_def.layer_id;
    let layer_sync = layer_def.sync_group;
    let target_st = lookup_state(compiled, src_machine, dst_state);
    let src_sync = lookup_state(compiled, src_machine, src_state).and_then(|s| s.sync_group);
    let dst_sync = target_st.and_then(|s| s.sync_group);
    let phase_match = match (src_sync.or(layer_sync), dst_sync.or(layer_sync)) {
        (Some(a), Some(b)) if a == b => ctx.sync.current_phase(Some(a)).unwrap_or(0.0),
        _ => target_st.map_or(0.0, |s| {
            s.cycle_offset_param
                .map_or(s.cycle_offset, |p| ctx.params.get_float(p).rem_euclid(1.0))
        }),
    };

    if let Some(st) = target_st {
        layer.stack.push(ActiveMachineFrame {
            machine_id: src_machine,
            state_id: dst_state,
            normalized_time: phase_match,
            blend_2d_hint: 0,
            open_windows: vec![false; st.event_windows.len()],
            is_first_tick: true,
        });
        out_transitions.push(StateTransitionDispatch {
            layer_id,
            state_id: dst_state,
            phase: StatePhase::Enter,
        });
        if let crate::compiled::CompiledStateMotion::SubStateMachine(child_m) = st.motion {
            enter_machine_recursive(
                compiled,
                layer_id,
                child_m,
                phase_match,
                &mut layer.stack,
                out_transitions,
            );
        }
    }
}
