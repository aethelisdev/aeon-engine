// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Step-3 script read-cache serialization and Step-6 deterministic event/state dispatch helpers.

use super::assets::RegisteredController;
use super::step_timings::{populate_layer_snapshots, populate_state_timings};
#[cfg(feature = "2d")]
use ae_2d::animation::EvaluatedSprite2DPose;
use ae_animator::{
    AnimatorEvalOutput, ClipSlotId, CompiledClipOverrideTable, LayerId, StableNodeId, StatePhase,
};
use ae_scripting::{
    AnimationWindowPhase, AnimatorScriptEvent, AnimatorStatePhase, EntityAnimatorSnapshot,
};

#[inline]
fn set_named_slot<T: Copy>(slots: &mut Vec<(String, T)>, idx: &mut usize, name: &str, value: T) {
    if let Some((existing_name, existing_val)) = slots.get_mut(*idx) {
        if existing_name != name {
            existing_name.clear();
            existing_name.push_str(name);
        }
        *existing_val = value;
    } else {
        slots.push((name.to_owned(), value));
    }
    *idx += 1;
}

#[inline]
fn set_state_slot(slots: &mut Vec<(u32, String)>, idx: &mut usize, layer_id: u32, name: &str) {
    if let Some((existing_layer, existing_name)) = slots.get_mut(*idx) {
        *existing_layer = layer_id;
        if existing_name != name {
            existing_name.clear();
            existing_name.push_str(name);
        }
    } else {
        slots.push((layer_id, name.to_owned()));
    }
    *idx += 1;
}

pub(super) fn populate_read_snapshot(
    inst: &ae_animator::AnimatorInstance,
    reg: &RegisteredController,
    overrides: &CompiledClipOverrideTable,
    eval_output: &AnimatorEvalOutput,
    blend_weights_scratch: &mut Vec<(ClipSlotId, f32, f32)>,
    snap: &mut EntityAnimatorSnapshot,
) {
    let mut b_len = 0usize;
    let mut i_len = 0usize;
    let mut f_len = 0usize;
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
                set_named_slot(
                    &mut snap.bool_params,
                    &mut b_len,
                    name,
                    inst.params.get_bool(pid),
                );
            }
            ae_animator::CompiledParamDefault::Int(_) => {
                set_named_slot(
                    &mut snap.int_params,
                    &mut i_len,
                    name,
                    inst.params.get_int(pid),
                );
            }
            ae_animator::CompiledParamDefault::Float { .. } => {
                set_named_slot(
                    &mut snap.float_params,
                    &mut f_len,
                    name,
                    inst.params.get_float(pid),
                );
            }
            ae_animator::CompiledParamDefault::Trigger => {
                set_named_slot(
                    &mut snap.bool_params,
                    &mut b_len,
                    name,
                    inst.params.get_trigger(pid),
                );
            }
        }
    }
    snap.bool_params.truncate(b_len);
    snap.int_params.truncate(i_len);
    snap.float_params.truncate(f_len);

    let mut c_len = 0usize;
    for curve in &eval_output.curves {
        if let Some(name) = reg.names.curve_name(curve.curve_id)
            && !name.is_empty()
        {
            set_named_slot(&mut snap.curves, &mut c_len, name, curve.value);
        }
    }
    snap.curves.truncate(c_len);

    let mut s_len = 0usize;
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
                set_state_slot(
                    &mut snap.active_states,
                    &mut s_len,
                    layer_idx as u32,
                    state_name,
                );
            }
        }
    }
    snap.active_states.truncate(s_len);
    populate_layer_snapshots(inst, reg, snap);
    populate_state_timings(inst, reg, overrides, blend_weights_scratch, snap);
}

#[cfg(feature = "2d")]
pub(super) fn merge_2d_curves_into_snapshot(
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

pub(super) fn queue_step6_events(
    entity_bits: u64,
    eval_output: &AnimatorEvalOutput,
    inst: &ae_animator::AnimatorInstance,
    reg: &RegisteredController,
    prev_guids: Option<&[((LayerId, u32), StableNodeId)]>,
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
    prev_guids: Option<&[((LayerId, u32), StableNodeId)]>,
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
        && let Some((_, guid)) = prev_guids.and_then(|list| {
            list.iter()
                .find(|(k, _)| *k == (trans.layer_id, trans.state_id.0))
        })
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
