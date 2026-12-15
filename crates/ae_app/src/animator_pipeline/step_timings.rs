// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Populates per-layer [`LayerAnimatorStateSnapshot`] telemetry and layer-isolated
//! `(layer_id, state_hash)` duration metadata inside [`EntityAnimatorSnapshot`].

use super::assets::RegisteredController;
use ae_animator::{
    ActiveMachineFrame, AnimatorInstance, ClipSlotId, CompiledAnimatorController,
    CompiledClipOverrideTable, CompiledState, CompiledStateMotion, LayerRuntime, StateId,
    StateMachineId, compute_state_clip_duration,
};
use ae_scripting::{
    AnimatorBlend1DSample, AnimatorDirectChannelSample, AnimatorStateDurationSource,
    AnimatorStateTimingSnapshot, EntityAnimatorSnapshot, LayerAnimatorStateSnapshot,
};

fn resolve_frame_name<'a>(
    frame: Option<&ActiveMachineFrame>,
    reg: &'a RegisteredController,
) -> (&'a str, u64) {
    let Some(frame) = frame else {
        return ("", 0);
    };
    let Some(st) = frame
        .machine_id
        .index()
        .and_then(|mi| reg.compiled.state_machines.get(mi))
        .and_then(|m| frame.state_id.index().and_then(|si| m.states.get(si)))
    else {
        return ("", 0);
    };
    let name = reg
        .names
        .state_names_by_guid
        .get(&st.guid)
        .map_or("", String::as_str);
    (name, st.name_hash)
}

fn overwrite_string(dst: &mut String, src: &str) {
    if dst != src {
        dst.clear();
        dst.push_str(src);
    }
}

fn fill_layer_slot(
    slot: &mut LayerAnimatorStateSnapshot,
    layer_id: u32,
    layer_rt: &LayerRuntime,
    reg: &RegisteredController,
) {
    slot.layer_id = layer_id;
    let active_tr = layer_rt.transition.as_ref();
    let cur_frame = active_tr
        .and_then(|tr| tr.from_stack.last())
        .or_else(|| layer_rt.stack.last());
    let (cur_name, cur_hash) = resolve_frame_name(cur_frame, reg);
    overwrite_string(&mut slot.state_name, cur_name);
    slot.state_hash = cur_hash;

    if let Some(tr) = active_tr {
        let (next_name, next_hash) = resolve_frame_name(layer_rt.stack.last(), reg);
        overwrite_string(&mut slot.next_state_name, next_name);
        slot.next_state_hash = next_hash;
        slot.is_transitioning = true;
        slot.transition_progress = if tr.duration > 1.0e-5 {
            (tr.elapsed / tr.duration).clamp(0.0, 1.0)
        } else {
            1.0
        };
    } else {
        slot.next_state_name.clear();
        slot.next_state_hash = 0;
        slot.is_transitioning = false;
        slot.transition_progress = 0.0;
    }

    if let Some(cf) = cur_frame {
        slot.normalized_time = cf.normalized_time;
        slot.loop_count = cf.loop_count;
        slot.total_normalized_time = f64::from(cf.loop_count) + f64::from(cf.normalized_time);
        slot.is_paused = cf.is_paused;
        slot.is_finished = cf.is_finished;
    } else {
        slot.normalized_time = 0.0;
        slot.loop_count = 0;
        slot.total_normalized_time = 0.0;
        slot.is_paused = false;
        slot.is_finished = false;
    }
}

/// Refreshes per-layer state telemetry on `snap` while reusing existing `String`/`Vec` buffers.
pub(super) fn populate_layer_snapshots(
    inst: &AnimatorInstance,
    reg: &RegisteredController,
    snap: &mut EntityAnimatorSnapshot,
) {
    snap.instance_speed = inst.speed;
    let layer_count = inst.layers.len();
    if snap.layers.len() < layer_count {
        snap.layers
            .resize_with(layer_count, LayerAnimatorStateSnapshot::default);
    }
    for (idx, layer_rt) in inst.layers.iter().enumerate() {
        let layer_id = reg
            .compiled
            .layers
            .get(idx)
            .map_or(idx as u32, |l| l.layer_id.0);
        fill_layer_slot(&mut snap.layers[idx], layer_id, layer_rt, reg);
    }
    snap.layers.truncate(layer_count);
}

#[inline]
fn slot_dur(slot: ClipSlotId, overrides: &CompiledClipOverrideTable) -> f32 {
    slot.index()
        .and_then(|i| overrides.slot_durations.get(i).copied())
        .filter(|d| d.is_finite() && *d > 0.0)
        .unwrap_or(1.0)
}

fn build_duration_source(
    st: &CompiledState,
    inst: &AnimatorInstance,
    reg: &RegisteredController,
    overrides: &CompiledClipOverrideTable,
    blend_weights_scratch: &mut Vec<(ClipSlotId, f32, f32)>,
) -> AnimatorStateDurationSource {
    match &st.motion {
        CompiledStateMotion::Clip(slot) => {
            AnimatorStateDurationSource::Fixed(slot_dur(*slot, overrides))
        }
        CompiledStateMotion::BlendTree1D { param, points, .. } => {
            let p_name = reg.names.param_name(*param).unwrap_or("");
            let mut out_pts = Vec::with_capacity(points.len());
            for pt in points {
                out_pts.push(AnimatorBlend1DSample {
                    threshold: pt.threshold,
                    duration_secs: slot_dur(pt.clip_slot, overrides),
                });
            }
            AnimatorStateDurationSource::Blend1D {
                param_name: p_name.to_owned(),
                param_hash: ae_scripting::animator_name_hash(p_name),
                points: out_pts,
            }
        }
        CompiledStateMotion::BlendTree2D(_) => {
            let mut hint = 0u32;
            let evaluated = compute_state_clip_duration(
                st,
                overrides,
                &|pid| inst.params.get_float(pid),
                &mut hint,
                blend_weights_scratch,
            );
            AnimatorStateDurationSource::Fixed(evaluated)
        }
        CompiledStateMotion::BlendTreeDirect { entries } => {
            let mut channels = Vec::with_capacity(entries.len());
            for entry in entries {
                let p_name = reg.names.param_name(entry.weight_param).unwrap_or("");
                channels.push(AnimatorDirectChannelSample {
                    weight_param: p_name.to_owned(),
                    weight_param_hash: ae_scripting::animator_name_hash(p_name),
                    duration_secs: slot_dur(entry.clip_slot, overrides),
                });
            }
            let fallback_secs = entries
                .first()
                .map_or(1.0, |e| slot_dur(e.clip_slot, overrides));
            AnimatorStateDurationSource::Direct {
                channels,
                fallback_secs,
            }
        }
        _ => AnimatorStateDurationSource::Fixed(1.0),
    }
}

fn collect_machine_state_timings(
    layer_id: u32,
    root_machine: StateMachineId,
    inst: &AnimatorInstance,
    reg: &RegisteredController,
    overrides: &CompiledClipOverrideTable,
    blend_weights_scratch: &mut Vec<(ClipSlotId, f32, f32)>,
    out: &mut Vec<AnimatorStateTimingSnapshot>,
) {
    let compiled: &CompiledAnimatorController = &reg.compiled;
    let mut visited = [false; 64];
    let mut stack = vec![root_machine];
    while let Some(mid) = stack.pop() {
        let Some(m_idx) = mid.index() else {
            continue;
        };
        if m_idx < visited.len() {
            if visited[m_idx] {
                continue;
            }
            visited[m_idx] = true;
        }
        let Some(machine) = compiled.state_machines.get(m_idx) else {
            continue;
        };
        for (s_idx, st) in machine.states.iter().enumerate() {
            if let CompiledStateMotion::SubStateMachine(child_mid) = st.motion {
                stack.push(child_mid);
                continue;
            }
            let _ = StateId(s_idx as u32);
            let speed_param = st
                .speed_param
                .and_then(|pid| reg.names.param_name(pid))
                .unwrap_or("");
            out.push(AnimatorStateTimingSnapshot {
                layer_id,
                state_hash: st.name_hash,
                base_speed: st.speed,
                speed_param: speed_param.to_owned(),
                speed_param_hash: if speed_param.is_empty() {
                    0
                } else {
                    ae_scripting::animator_name_hash(speed_param)
                },
                duration_source: build_duration_source(
                    st,
                    inst,
                    reg,
                    overrides,
                    blend_weights_scratch,
                ),
            });
        }
    }
}

/// Populates sorted `(layer_id, state_hash)` timing descriptors for `anim_clip_duration` and
/// write-through `anim_state_effective_duration` queries.
pub(super) fn populate_state_timings(
    inst: &AnimatorInstance,
    reg: &RegisteredController,
    overrides: &CompiledClipOverrideTable,
    blend_weights_scratch: &mut Vec<(ClipSlotId, f32, f32)>,
    snap: &mut EntityAnimatorSnapshot,
) {
    snap.state_timings.clear();
    for layer_def in &reg.compiled.layers {
        collect_machine_state_timings(
            layer_def.layer_id.0,
            layer_def.root_machine,
            inst,
            reg,
            overrides,
            blend_weights_scratch,
            &mut snap.state_timings,
        );
    }
    snap.state_timings
        .sort_unstable_by_key(|t| (t.layer_id, t.state_hash));
    snap.state_timings
        .dedup_by_key(|t| (t.layer_id, t.state_hash));
}
