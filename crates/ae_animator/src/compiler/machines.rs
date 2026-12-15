// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! State machine, blend space, transition, and override table compilation passes.

use super::tables::{
    SymbolTables, build_name_hash_table, compile_clip_slots, compile_curves, compile_curves_list,
    compile_event_windows_list, compile_events_list, compile_layers, compile_parameters,
    compile_warp_windows_list, resolve_bool_param, resolve_float_param, sanitize_finite,
};
use crate::asset::{
    AnimatorControllerAsset, AnimatorOverrideAsset, BlendPoint2DAsset, ConditionMode, StateAsset,
    StateMachineAsset, StateMotionAsset, TransitionAsset, TransitionDestination, TransitionOrigin,
};
use crate::blend_space::{CompiledBlendPoint2D, CompiledBlendSpace2D, triangulate_blend_space_2d};
use crate::compiled::{
    CompiledAnimatorController, CompiledBlendPoint1D, CompiledClipOverrideTable, CompiledCondition,
    CompiledDirectBlendEntry, CompiledParamDefault, CompiledState, CompiledStateMachine,
    CompiledStateMotion, CompiledTransition, CompiledTransitionTarget,
};
use crate::diagnostics::{CompileDiagnostic, DiagnosticCode, DiagnosticLocation};
use crate::ids::{
    ANIMATOR_FORMAT_VERSION, EventId, StableEventId, StableMachineId, StableNodeId, StableParamId,
    StateId, StateMachineId,
};
use std::collections::BTreeMap;

/// Compiles an [`AnimatorControllerAsset`] into a zero-string runtime controller and a non-fatal
/// diagnostic list.
///
/// Guarantees zero panics even on corrupt, cyclic, `NaN`-containing, or newer-version assets.
#[must_use]
pub fn compile_controller(
    asset: &AnimatorControllerAsset,
) -> (CompiledAnimatorController, Vec<CompileDiagnostic>) {
    let mut diags = Vec::new();
    if asset.format_version > ANIMATOR_FORMAT_VERSION {
        diags.push(CompileDiagnostic::error(
            DiagnosticCode::UnsupportedFormatVersion,
            DiagnosticLocation::default(),
            format!(
                "Asset format_version {} exceeds engine max {}",
                asset.format_version, ANIMATOR_FORMAT_VERSION
            ),
        ));
        return (empty_compiled_controller(asset), diags);
    }

    let mut tables = SymbolTables::new();
    let param_tables = compile_parameters(asset, &mut tables, &mut diags);
    let clip_tables = compile_clip_slots(asset, &mut tables, &mut diags);
    let curve_guid_map = compile_curves(asset, &mut tables);

    // Pre-index all state machines by GUID so SubStateMachine nodes can resolve forward references.
    for (idx, machine) in asset.state_machines.iter().enumerate() {
        if !machine.guid.is_valid() || tables.machines.contains_key(&machine.guid) {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::DuplicateStableGuid,
                DiagnosticLocation {
                    machine_guid: Some(machine.guid),
                    ..Default::default()
                },
                "State machine has invalid or duplicate GUID; skipped duplicate slot",
            ));
            continue;
        }
        tables
            .machines
            .insert(machine.guid, StateMachineId(idx as u32));
    }

    let cyclic_machines = detect_cyclic_machines(asset, &tables);
    let state_machines = compile_state_machines(asset, &mut tables, &cyclic_machines, &mut diags);
    let layers = compile_layers(&asset.layers, &mut tables, &mut diags);

    if layers.is_empty() {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::EmptyController,
            DiagnosticLocation::default(),
            "Controller contains no valid layers; evaluation will emit neutral output",
        ));
    }

    let mut event_guid_map: Vec<(StableEventId, EventId)> =
        tables.events.iter().map(|(&g, &id)| (g, id)).collect();
    event_guid_map.sort_by_key(|(g, _)| *g);
    tables.event_name_hashes.sort_by_key(|(h, _)| *h);
    tables.curve_name_hashes.sort_by_key(|(h, _)| *h);

    let compiled = CompiledAnimatorController {
        format_version: asset.format_version,
        codec_id: asset.codec_id,
        guid: asset.guid,
        parameters: param_tables.parameters,
        default_clip_assets: clip_tables.assets,
        default_clip_durations: clip_tables.durations,
        pose_graph_guids: tables.pose_graph_guids,
        state_machines,
        layers,
        param_guid_map: param_tables.guid_map,
        clip_guid_map: clip_tables.guid_map,
        event_guid_map,
        curve_guid_map,
        param_name_hashes: param_tables.name_hashes,
        slot_name_hashes: build_name_hash_table(&tables.slots),
        event_name_hashes: tables.event_name_hashes,
        curve_name_hashes: tables.curve_name_hashes,
        warp_name_hashes: build_name_hash_table(&tables.warps),
        sync_group_name_hashes: build_name_hash_table(&tables.sync_groups),
    };
    (compiled, diags)
}

/// Compiles an [`AnimatorOverrideAsset`] against a base [`CompiledAnimatorController`].
#[must_use]
pub fn compile_override(
    override_asset: &AnimatorOverrideAsset,
    base: &CompiledAnimatorController,
) -> (CompiledClipOverrideTable, Vec<CompileDiagnostic>) {
    let mut diags = Vec::new();
    let mut table = base.default_clip_table();
    if override_asset.format_version > ANIMATOR_FORMAT_VERSION {
        diags.push(CompileDiagnostic::error(
            DiagnosticCode::UnsupportedFormatVersion,
            DiagnosticLocation::default(),
            format!(
                "Override format_version {} exceeds engine max {}",
                override_asset.format_version, ANIMATOR_FORMAT_VERSION
            ),
        ));
        return (table, diags);
    }

    for entry in &override_asset.overrides {
        let Ok(found) = base
            .clip_guid_map
            .binary_search_by_key(&entry.clip_slot_guid, |(g, _)| *g)
        else {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::MissingClipSlot,
                DiagnosticLocation::default(),
                "Override entry references a clip slot GUID absent from base controller",
            ));
            continue;
        };
        let slot_id = base.clip_guid_map[found].1;
        if let Some(idx) = slot_id.index()
            && idx < table.slot_to_asset_guid.len()
        {
            table.slot_to_asset_guid[idx] = entry.override_clip_asset_guid;
        }
    }
    (table, diags)
}

fn empty_compiled_controller(asset: &AnimatorControllerAsset) -> CompiledAnimatorController {
    CompiledAnimatorController {
        format_version: asset.format_version,
        codec_id: asset.codec_id,
        guid: asset.guid,
        parameters: Vec::new(),
        default_clip_assets: Vec::new(),
        default_clip_durations: Vec::new(),
        pose_graph_guids: Vec::new(),
        state_machines: Vec::new(),
        layers: Vec::new(),
        param_guid_map: Vec::new(),
        clip_guid_map: Vec::new(),
        event_guid_map: Vec::new(),
        curve_guid_map: Vec::new(),
        param_name_hashes: Vec::new(),
        slot_name_hashes: Vec::new(),
        event_name_hashes: Vec::new(),
        curve_name_hashes: Vec::new(),
        warp_name_hashes: Vec::new(),
        sync_group_name_hashes: Vec::new(),
    }
}

fn detect_cyclic_machines(asset: &AnimatorControllerAsset, tables: &SymbolTables) -> Vec<bool> {
    let count = asset.state_machines.len();
    let mut cyclic = vec![false; count];
    let mut state = vec![0u8; count];

    for start in 0..count {
        if state[start] == 0 {
            dfs_cycle(start, asset, tables, &mut state, &mut cyclic);
        }
    }
    cyclic
}

fn dfs_cycle(
    idx: usize,
    asset: &AnimatorControllerAsset,
    tables: &SymbolTables,
    visit_state: &mut [u8],
    cyclic: &mut [bool],
) {
    visit_state[idx] = 1;
    for st in &asset.state_machines[idx].states {
        if let StateMotionAsset::SubStateMachine(child_guid) = st.motion
            && let Some(&child_id) = tables.machines.get(&child_guid)
            && let Some(child_idx) = child_id.index()
            && child_idx < asset.state_machines.len()
        {
            if visit_state[child_idx] == 1 {
                cyclic[child_idx] = true;
            } else if visit_state[child_idx] == 0 {
                dfs_cycle(child_idx, asset, tables, visit_state, cyclic);
            }
        }
    }
    visit_state[idx] = 2;
}

fn compile_state_machines(
    asset: &AnimatorControllerAsset,
    tables: &mut SymbolTables,
    cyclic_machines: &[bool],
    diags: &mut Vec<CompileDiagnostic>,
) -> Vec<CompiledStateMachine> {
    let mut out = Vec::with_capacity(asset.state_machines.len());
    for machine in &asset.state_machines {
        out.push(compile_single_machine(
            machine,
            tables,
            cyclic_machines,
            diags,
        ));
    }
    out
}

fn compile_single_machine(
    machine: &StateMachineAsset,
    tables: &mut SymbolTables,
    cyclic_machines: &[bool],
    diags: &mut Vec<CompileDiagnostic>,
) -> CompiledStateMachine {
    let mut state_map: BTreeMap<StableNodeId, StateId> = BTreeMap::new();
    let mut states = Vec::with_capacity(machine.states.len());
    let mut state_name_hashes = Vec::with_capacity(machine.states.len());

    for st in &machine.states {
        if !st.guid.is_valid() || state_map.contains_key(&st.guid) {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::DuplicateStableGuid,
                DiagnosticLocation {
                    machine_guid: Some(machine.guid),
                    node_guid: Some(st.guid),
                    ..Default::default()
                },
                "State has invalid or duplicate GUID; skipped",
            ));
            continue;
        }
        let sid = StateId(states.len() as u32);
        let compiled_state = compile_state(machine.guid, st, tables, cyclic_machines, diags);
        state_map.insert(st.guid, sid);
        state_name_hashes.push((compiled_state.name_hash, sid));
        states.push(compiled_state);
    }
    state_name_hashes.sort_by_key(|&(h, id)| (h, id.0));
    state_name_hashes.dedup_by_key(|(h, _)| *h);

    let entry_state = machine.entry_state_guid.and_then(|g| {
        let resolved = state_map.get(&g).copied();
        if resolved.is_none() {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::MissingEntryState,
                DiagnosticLocation {
                    machine_guid: Some(machine.guid),
                    node_guid: Some(g),
                    ..Default::default()
                },
                "State machine entry GUID does not match any state in machine",
            ));
        }
        resolved
    });

    let mut per_state_transitions = vec![Vec::new(); states.len()];
    let mut any_state_transitions = Vec::new();

    for tr in &machine.transitions {
        let Some(compiled_tr) = compile_transition(machine.guid, tr, &state_map, tables, diags)
        else {
            continue;
        };
        match tr.origin {
            TransitionOrigin::AnyState => any_state_transitions.push(compiled_tr),
            TransitionOrigin::State(src_guid) => {
                if let Some(&src_id) = state_map.get(&src_guid)
                    && let Some(idx) = src_id.index()
                {
                    per_state_transitions[idx].push(compiled_tr);
                }
            }
        }
    }

    for bucket in &mut per_state_transitions {
        bucket.sort_by_key(|a| std::cmp::Reverse(a.priority));
    }
    any_state_transitions.sort_by_key(|a| std::cmp::Reverse(a.priority));

    CompiledStateMachine {
        guid: machine.guid,
        entry_state,
        states,
        state_name_hashes,
        per_state_transitions,
        any_state_transitions,
    }
}

fn compile_state(
    machine_guid: StableMachineId,
    st: &StateAsset,
    tables: &mut SymbolTables,
    cyclic_machines: &[bool],
    diags: &mut Vec<CompileDiagnostic>,
) -> CompiledState {
    let loc = DiagnosticLocation {
        machine_guid: Some(machine_guid),
        node_guid: Some(st.guid),
        ..Default::default()
    };

    let motion = compile_motion(loc, &st.motion, tables, cyclic_machines, diags);
    let speed = sanitize_finite(st.speed, 1.0, loc, "state speed", diags);
    let cycle_offset =
        sanitize_finite(st.cycle_offset, 0.0, loc, "state cycle_offset", diags).clamp(0.0, 1.0);

    let speed_param = resolve_float_param(loc, st.speed_param_guid, tables, diags);
    let motion_time_param = resolve_float_param(loc, st.motion_time_param_guid, tables, diags);
    let cycle_offset_param = resolve_float_param(loc, st.cycle_offset_param_guid, tables, diags);
    let mirror_param = resolve_bool_param(loc, st.mirror_param_guid, tables, diags);

    let events = compile_events_list(&st.events, loc, tables, diags);
    let event_windows = compile_event_windows_list(&st.event_windows, loc, tables, diags);
    let curves = compile_curves_list(&st.curves, loc, tables, diags);
    let warp_windows = compile_warp_windows_list(&st.warp_windows, loc, tables, diags);

    CompiledState {
        guid: st.guid,
        name_hash: crate::ids::stable_guid_from_bytes(st.name.as_bytes()),
        motion,
        speed,
        speed_param,
        motion_time_param,
        cycle_offset,
        cycle_offset_param,
        mirror: st.mirror,
        mirror_param,
        looping: st.looping,
        sync_group: tables.intern_sync_group(st.sync_group.as_deref()),
        root_motion_mode: st.root_motion_mode,
        warp_target: tables.intern_warp(st.warp_target.as_deref()),
        events,
        event_windows,
        curves,
        warp_windows,
    }
}

fn compile_motion(
    loc: DiagnosticLocation,
    motion: &StateMotionAsset,
    tables: &mut SymbolTables,
    cyclic_machines: &[bool],
    diags: &mut Vec<CompileDiagnostic>,
) -> CompiledStateMotion {
    match motion {
        StateMotionAsset::Clip(clip_guid) => match tables.clips.get(clip_guid).copied() {
            Some(slot) => CompiledStateMotion::Clip(slot),
            None => {
                diags.push(CompileDiagnostic::warning(
                    DiagnosticCode::MissingClipSlot,
                    loc,
                    "State references missing clip slot GUID; using Bind/Reference Pose fallback",
                ));
                CompiledStateMotion::MissingFallback
            }
        },
        StateMotionAsset::BlendTree1D {
            param_guid,
            sync_group,
            points,
        } => {
            let Some(param) = resolve_float_param(loc, Some(*param_guid), tables, diags) else {
                return CompiledStateMotion::MissingFallback;
            };
            let mut compiled_pts = Vec::with_capacity(points.len());
            for pt in points {
                if let Some(&clip_slot) = tables.clips.get(&pt.clip_guid) {
                    compiled_pts.push(CompiledBlendPoint1D {
                        clip_slot,
                        threshold: sanitize_finite(pt.threshold, 0.0, loc, "1D threshold", diags),
                        speed: sanitize_finite(pt.speed, 1.0, loc, "1D point speed", diags),
                    });
                } else {
                    diags.push(CompileDiagnostic::warning(
                        DiagnosticCode::MissingClipSlot,
                        loc,
                        "1D blend tree point references missing clip GUID; skipped point",
                    ));
                }
            }
            compiled_pts.sort_by(|a, b| a.threshold.total_cmp(&b.threshold));
            CompiledStateMotion::BlendTree1D {
                param,
                sync_group: tables.intern_sync_group(sync_group.as_deref()),
                points: compiled_pts,
            }
        }
        StateMotionAsset::BlendTree2D {
            param_x_guid,
            param_y_guid,
            sync_group,
            points,
        } => compile_blend_tree_2d(
            loc,
            *param_x_guid,
            *param_y_guid,
            sync_group.as_deref(),
            points,
            tables,
            diags,
        ),
        StateMotionAsset::BlendTreeDirect { entries } => {
            let mut compiled_entries = Vec::with_capacity(entries.len());
            for e in entries {
                let Some(&clip_slot) = tables.clips.get(&e.clip_guid) else {
                    diags.push(CompileDiagnostic::warning(
                        DiagnosticCode::MissingClipSlot,
                        loc,
                        "Direct blend tree entry references missing clip GUID; skipped",
                    ));
                    continue;
                };
                if let Some(weight_param) =
                    resolve_float_param(loc, Some(e.weight_param_guid), tables, diags)
                {
                    compiled_entries.push(CompiledDirectBlendEntry {
                        clip_slot,
                        weight_param,
                    });
                }
            }
            CompiledStateMotion::BlendTreeDirect {
                entries: compiled_entries,
            }
        }
        StateMotionAsset::SubStateMachine(machine_guid) => {
            let Some(&machine_id) = tables.machines.get(machine_guid) else {
                diags.push(CompileDiagnostic::error(
                    DiagnosticCode::InvalidSubStateMachine,
                    loc,
                    "Sub-state machine references missing machine GUID; fallback applied",
                ));
                return CompiledStateMotion::MissingFallback;
            };
            if let Some(idx) = machine_id.index()
                && cyclic_machines.get(idx).copied().unwrap_or(false)
            {
                diags.push(CompileDiagnostic::error(
                    DiagnosticCode::InvalidSubStateMachine,
                    loc,
                    "Cyclic sub-state machine reference detected; broken with fallback",
                ));
                return CompiledStateMotion::MissingFallback;
            }
            CompiledStateMotion::SubStateMachine(machine_id)
        }
        StateMotionAsset::PoseGraph { graph_guid } => {
            CompiledStateMotion::PoseGraph(tables.intern_pose_graph(*graph_guid))
        }
    }
}

fn compile_blend_tree_2d(
    loc: DiagnosticLocation,
    param_x_guid: StableParamId,
    param_y_guid: StableParamId,
    sync_group: Option<&str>,
    points: &[BlendPoint2DAsset],
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> CompiledStateMotion {
    let Some(param_x) = resolve_float_param(loc, Some(param_x_guid), tables, diags) else {
        return CompiledStateMotion::MissingFallback;
    };
    let Some(param_y) = resolve_float_param(loc, Some(param_y_guid), tables, diags) else {
        return CompiledStateMotion::MissingFallback;
    };

    let mut compiled_pts = Vec::with_capacity(points.len());
    for pt in points {
        let Some(&clip_slot) = tables.clips.get(&pt.clip_guid) else {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::MissingClipSlot,
                loc,
                "2D blend space point references missing clip GUID; skipped point",
            ));
            continue;
        };
        compiled_pts.push(CompiledBlendPoint2D {
            clip_slot,
            position: [
                sanitize_finite(pt.position[0], 0.0, loc, "2D point x", diags),
                sanitize_finite(pt.position[1], 0.0, loc, "2D point y", diags),
            ],
            speed: sanitize_finite(pt.speed, 1.0, loc, "2D point speed", diags),
        });
    }

    let (triangles, hull_edges, is_degenerate) = triangulate_blend_space_2d(&compiled_pts);
    if is_degenerate {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::DegenerateBlendSpace,
            loc,
            "2D blend space is degenerate (fewer than 3 non-collinear points); using segment/point fallback",
        ));
    }

    CompiledStateMotion::BlendTree2D(CompiledBlendSpace2D {
        param_x,
        param_y,
        sync_group: tables.intern_sync_group(sync_group),
        points: compiled_pts,
        triangles,
        hull_edges,
    })
}

fn compile_transition(
    machine_guid: StableMachineId,
    tr: &TransitionAsset,
    state_map: &BTreeMap<StableNodeId, StateId>,
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> Option<CompiledTransition> {
    let origin_node = match tr.origin {
        TransitionOrigin::State(src_guid) => {
            if !state_map.contains_key(&src_guid) {
                diags.push(CompileDiagnostic::error(
                    DiagnosticCode::BrokenTransitionEndpoint,
                    DiagnosticLocation {
                        machine_guid: Some(machine_guid),
                        node_guid: Some(src_guid),
                        ..Default::default()
                    },
                    "Transition origin state GUID not found in state machine",
                ));
                return None;
            }
            Some(src_guid)
        }
        TransitionOrigin::AnyState => None,
    };

    let target = match tr.destination {
        TransitionDestination::Exit => CompiledTransitionTarget::Exit,
        TransitionDestination::State(dst_guid) => {
            let Some(&dst_id) = state_map.get(&dst_guid) else {
                diags.push(CompileDiagnostic::error(
                    DiagnosticCode::BrokenTransitionEndpoint,
                    DiagnosticLocation {
                        machine_guid: Some(machine_guid),
                        node_guid: origin_node.or(Some(dst_guid)),
                        ..Default::default()
                    },
                    "Transition destination state GUID not found in state machine",
                ));
                return None;
            };
            CompiledTransitionTarget::State(dst_id)
        }
    };

    let loc = DiagnosticLocation {
        machine_guid: Some(machine_guid),
        node_guid: origin_node,
        ..Default::default()
    };

    let mut conditions = Vec::with_capacity(tr.conditions.len());
    let mut has_broken_condition = false;
    for cond in &tr.conditions {
        let Some(&(param, param_def)) = tables.params.get(&cond.param_guid) else {
            has_broken_condition = true;
            diags.push(CompileDiagnostic::error(
                DiagnosticCode::MissingParameter,
                DiagnosticLocation {
                    param_guid: Some(cond.param_guid),
                    ..loc
                },
                "Transition condition references missing parameter GUID",
            ));
            continue;
        };
        if !condition_matches_param_type(cond.mode, param_def) {
            has_broken_condition = true;
            diags.push(CompileDiagnostic::error(
                DiagnosticCode::ParameterTypeMismatch,
                DiagnosticLocation {
                    param_guid: Some(cond.param_guid),
                    ..loc
                },
                "Transition condition operator is incompatible with parameter type",
            ));
            continue;
        }
        conditions.push(CompiledCondition {
            param,
            mode: cond.mode,
            threshold: sanitize_finite(cond.threshold, 0.0, loc, "condition threshold", diags),
        });
    }

    Some(CompiledTransition {
        target,
        has_exit_time: tr.has_exit_time,
        exit_time: sanitize_finite(tr.exit_time, 1.0, loc, "transition exit_time", diags).max(0.0),
        duration: sanitize_finite(tr.duration, 0.15, loc, "transition duration", diags).max(0.0),
        can_transition_to_self: tr.can_transition_to_self,
        priority: tr.priority,
        mute: tr.mute,
        solo: tr.solo,
        interruption_source: tr.interruption_source,
        ordered_interruption: tr.ordered_interruption,
        blend_mode: tr.blend_mode,
        blend_curve: tr.blend_curve,
        blend_profile_id: tables.intern_profile(tr.blend_profile.as_deref()),
        conditions,
        has_broken_condition,
    })
}

const fn condition_matches_param_type(mode: ConditionMode, def: CompiledParamDefault) -> bool {
    matches!(
        (mode, def),
        (ConditionMode::Trigger, CompiledParamDefault::Trigger)
            | (
                ConditionMode::IfTrue | ConditionMode::IfFalse,
                CompiledParamDefault::Bool(_),
            )
            | (
                ConditionMode::Equals
                    | ConditionMode::NotEquals
                    | ConditionMode::Greater
                    | ConditionMode::GreaterOrEqual
                    | ConditionMode::Less
                    | ConditionMode::LessOrEqual,
                CompiledParamDefault::Int(_),
            )
            | (
                ConditionMode::Greater
                    | ConditionMode::GreaterOrEqual
                    | ConditionMode::Less
                    | ConditionMode::LessOrEqual,
                CompiledParamDefault::Float { .. },
            )
    )
}
