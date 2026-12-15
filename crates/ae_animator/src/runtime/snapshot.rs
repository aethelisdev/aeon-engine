// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic save/load snapshot (`AnimatorSnapshot`) and hot-reload GUID reconciliation.

use super::instance::AnimatorInstance;
use super::params::{ParameterBank, RuntimeParamValue};
use super::state_machine::{
    ActiveMachineFrame, LayerRuntime, close_stack_windows, enter_machine_recursive, lookup_state,
};
use super::sync::SyncGroupTracker;
use crate::compiled::CompiledAnimatorController;
use crate::diagnostics::{CompileDiagnostic, DiagnosticCode, DiagnosticLocation};
use crate::events::close_open_windows;
use crate::ids::ANIMATOR_FORMAT_VERSION;
use crate::montage::MontagePlayer;
use crate::output::{AnimatorEvalOutput, EventDispatch, StatePhase, StateTransitionDispatch};
use serde::{Deserialize, Serialize};

/// Serializable full runtime state of an [`AnimatorInstance`] for save/load and rollback.
///
/// Captures layer stacks, normalized phases, active transitions, open event windows, damped float
/// parameter pairs, active/queued montages, sync group leader phases, and LOD accumulators on a
/// single binary/platform architecture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorSnapshot {
    /// Snapshot schema format version.
    pub format_version: u32,
    /// Persistent GUID of the controller captured in this snapshot.
    pub controller_guid: u64,
    /// Live parameter array including damped float `(current, target)` state and pending triggers.
    pub params: ParameterBank,
    /// Layer stacks, normalized timestamps, crossfades, and open event window masks.
    pub layers: Vec<LayerRuntime>,
    /// Active and queued montages with open window masks and section overrides.
    pub montages: MontagePlayer,
    /// Synchronized leader cycle phases per sync group.
    pub sync: SyncGroupTracker,
    /// LOD tick interval (`1`, `2`, `4`, etc.).
    pub update_interval: u8,
    /// Distance LOD hint indicating whether downstream 3D IK should be skipped.
    pub skip_ik_pass: bool,
    /// Global playback speed multiplier captured in this snapshot.
    pub speed: f32,
    /// Current LOD step modulus counter.
    pub frame_counter: u8,
    /// Accumulated `dt` pending next LOD evaluation frame.
    pub accumulated_dt: f32,
    /// Last evaluated output cached for skipped LOD frames.
    pub last_cached_output: AnimatorEvalOutput,
}

/// Captures a deterministic snapshot of `inst`.
#[must_use]
pub fn capture_snapshot(inst: &AnimatorInstance) -> AnimatorSnapshot {
    AnimatorSnapshot {
        format_version: ANIMATOR_FORMAT_VERSION,
        controller_guid: inst.controller_guid,
        params: inst.params.clone(),
        layers: inst.layers.clone(),
        montages: inst.montages.clone(),
        sync: inst.sync.clone(),
        update_interval: inst.update_interval,
        skip_ik_pass: inst.skip_ik_pass,
        speed: inst.speed,
        frame_counter: inst.frame_counter,
        accumulated_dt: inst.accumulated_dt,
        last_cached_output: inst.last_cached_output.clone(),
    }
}

/// Restores `inst` from `snapshot`, validating schema version compatibility cleanly.
pub fn restore_snapshot(inst: &mut AnimatorInstance, snapshot: &AnimatorSnapshot) -> bool {
    if snapshot.format_version > ANIMATOR_FORMAT_VERSION {
        return false;
    }
    inst.controller_guid = snapshot.controller_guid;
    inst.params = snapshot.params.clone();
    inst.layers = snapshot.layers.clone();
    inst.montages = snapshot.montages.clone();
    inst.sync = snapshot.sync.clone();
    inst.update_interval = snapshot.update_interval.max(1);
    inst.skip_ik_pass = snapshot.skip_ik_pass;
    inst.speed = if snapshot.speed.is_finite() {
        snapshot.speed
    } else {
        1.0
    };
    inst.frame_counter = snapshot.frame_counter;
    inst.accumulated_dt = if snapshot.accumulated_dt.is_finite() {
        snapshot.accumulated_dt.max(0.0)
    } else {
        0.0
    };
    inst.last_cached_output = snapshot.last_cached_output.clone();
    inst.pending_events.clear();
    inst.pending_transitions.clear();
    true
}

/// Reconciles live `inst` state when `old_compiled` hot-reloads into `new_compiled`.
///
/// Matches parameters and states by persistent `GUID`, preserving normalized phases across index
/// shifts. If an active state's GUID was deleted or a parameter changed type, emits diagnostics,
/// fires `WindowEnd` for open windows and `StatePhase::Exit`, and safely resets to entry state.
pub fn reconcile_hot_reload(
    inst: &mut AnimatorInstance,
    old_compiled: &CompiledAnimatorController,
    new_compiled: &CompiledAnimatorController,
    diags: &mut Vec<CompileDiagnostic>,
) {
    reconcile_parameters(inst, old_compiled, new_compiled, diags);
    reconcile_layers(inst, old_compiled, new_compiled, diags);
    inst.controller_guid = new_compiled.guid;
    inst.last_cached_output.clear();
}

fn reconcile_parameters(
    inst: &mut AnimatorInstance,
    old_compiled: &CompiledAnimatorController,
    new_compiled: &CompiledAnimatorController,
    diags: &mut Vec<CompileDiagnostic>,
) {
    let mut new_params = ParameterBank::from_compiled(new_compiled);
    for (old_idx, old_def) in old_compiled.parameters.iter().enumerate() {
        let Some(old_val) = inst.params.values.get(old_idx).copied() else {
            continue;
        };
        let Some(new_id) = new_compiled.find_param_by_guid(old_def.guid) else {
            continue;
        };
        let Some(new_idx) = new_id.index() else {
            continue;
        };
        let Some(new_slot) = new_params.values.get_mut(new_idx) else {
            continue;
        };
        match (old_val, *new_slot) {
            (RuntimeParamValue::Bool(b), RuntimeParamValue::Bool(_)) => {
                *new_slot = RuntimeParamValue::Bool(b);
            }
            (RuntimeParamValue::Int(i), RuntimeParamValue::Int(_)) => {
                *new_slot = RuntimeParamValue::Int(i);
            }
            (
                RuntimeParamValue::Float {
                    current, target, ..
                },
                RuntimeParamValue::Float { damp_time, .. },
            ) => {
                *new_slot = RuntimeParamValue::Float {
                    current,
                    target,
                    damp_time,
                };
            }
            (RuntimeParamValue::Trigger(t), RuntimeParamValue::Trigger(_)) => {
                *new_slot = RuntimeParamValue::Trigger(t);
            }
            _ => {
                diags.push(CompileDiagnostic::warning(
                    DiagnosticCode::ParameterTypeMismatch,
                    DiagnosticLocation {
                        param_guid: Some(old_def.guid),
                        ..Default::default()
                    },
                    "Hot-reload changed parameter type; reset value to new default",
                ));
            }
        }
    }
    inst.params = new_params;
}

fn reconcile_layers(
    inst: &mut AnimatorInstance,
    old_compiled: &CompiledAnimatorController,
    new_compiled: &CompiledAnimatorController,
    diags: &mut Vec<CompileDiagnostic>,
) {
    let old_layers = &mut inst.layers;
    let out_events = &mut inst.pending_events;
    let out_transitions = &mut inst.pending_transitions;
    let mut new_layers = Vec::with_capacity(new_compiled.layers.len());

    for (new_layer_idx, new_layer) in new_compiled.layers.iter().enumerate() {
        let old_layer_pos = old_compiled
            .layers
            .iter()
            .position(|l| l.guid == new_layer.guid);

        let Some(old_idx) = old_layer_pos else {
            new_layers.push(LayerRuntime::from_layer(
                new_compiled,
                new_layer_idx,
                out_transitions,
            ));
            continue;
        };
        let Some(old_runtime) = old_layers.get_mut(old_idx) else {
            new_layers.push(LayerRuntime::from_layer(
                new_compiled,
                new_layer_idx,
                out_transitions,
            ));
            continue;
        };

        // Close any active crossfade source windows cleanly on reload.
        if let Some(ref mut tr) = old_runtime.transition {
            close_stack_windows(old_compiled, &mut tr.from_stack, out_events);
        }

        let mut mapped_stack = Vec::new();
        let mut fallback_needed = old_runtime.stack.is_empty();

        for old_frame in &mut old_runtime.stack {
            let Some(old_st) = lookup_state(old_compiled, old_frame.machine_id, old_frame.state_id)
            else {
                fallback_needed = true;
                break;
            };
            let Some(old_machine_guid) = old_compiled
                .state_machines
                .get(old_frame.machine_id.index().unwrap_or(usize::MAX))
                .map(|m| m.guid)
            else {
                fallback_needed = true;
                break;
            };

            let matched = new_compiled
                .state_machines
                .iter()
                .enumerate()
                .find(|(_, m)| m.guid == old_machine_guid)
                .and_then(|(m_idx, m)| {
                    m.states
                        .iter()
                        .enumerate()
                        .find(|(_, s)| s.guid == old_st.guid)
                        .map(|(s_idx, s)| {
                            (
                                crate::ids::StateMachineId(m_idx as u32),
                                crate::ids::StateId(s_idx as u32),
                                s,
                            )
                        })
                });

            let Some((new_mid, new_sid, new_st)) = matched else {
                // Active state GUID was deleted in new controller -> close windows, notify Exit, and fall back.
                close_open_windows(
                    &old_st.event_windows,
                    &mut old_frame.open_windows,
                    out_events,
                );
                out_transitions.push(StateTransitionDispatch {
                    layer_id: new_layer.layer_id,
                    state_id: old_frame.state_id,
                    phase: StatePhase::Exit,
                });
                diags.push(CompileDiagnostic::warning(
                    DiagnosticCode::MissingEntryState,
                    DiagnosticLocation {
                        layer_guid: Some(new_layer.guid),
                        node_guid: Some(old_st.guid),
                        ..Default::default()
                    },
                    "Hot-reload removed active state; fell back to machine entry state and closed open windows",
                ));
                fallback_needed = true;
                break;
            };

            // Map surviving open event windows by EventId; close orphaned open windows cleanly.
            let mut new_open = vec![false; new_st.event_windows.len()];
            for (ow_idx, &was_open) in old_frame.open_windows.iter().enumerate() {
                if !was_open {
                    continue;
                }
                if let Some(ow) = old_st.event_windows.get(ow_idx) {
                    if let Some(nw_idx) = new_st
                        .event_windows
                        .iter()
                        .position(|nw| nw.event_id == ow.event_id)
                    {
                        new_open[nw_idx] = true;
                    } else {
                        out_events.push(EventDispatch {
                            event_id: ow.event_id,
                            phase: crate::EventPhase::WindowEnd,
                            float_val: ow.float_val,
                            int_val: ow.int_val,
                        });
                    }
                }
            }

            mapped_stack.push(ActiveMachineFrame {
                machine_id: new_mid,
                state_id: new_sid,
                normalized_time: old_frame.normalized_time,
                loop_count: old_frame.loop_count,
                is_finished: old_frame.is_finished,
                is_paused: old_frame.is_paused,
                blend_2d_hint: 0,
                open_windows: new_open,
                is_first_tick: old_frame.is_first_tick,
            });
        }

        if fallback_needed {
            // Close any already-mapped parent frames that are being replaced by fresh entry.
            close_stack_windows(new_compiled, &mut mapped_stack, out_events);
            mapped_stack.clear();
            enter_machine_recursive(
                new_compiled,
                new_layer.layer_id,
                new_layer.root_machine,
                0.0,
                &mut mapped_stack,
                out_transitions,
            );
        }

        new_layers.push(LayerRuntime {
            stack: mapped_stack,
            transition: None,
            pending_inertial: None,
            weight: new_layer.default_weight,
        });
    }

    inst.layers = new_layers;
}
