// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Symbol interning tables, parameter/clip/curve/layer compilation, and numeric sanitization.

use crate::asset::{
    AnimEventDef, AnimEventWindowDef, AnimatorControllerAsset, LayerAsset, ParameterDefault,
};
use crate::compiled::{
    CompiledAnimEvent, CompiledAnimEventWindow, CompiledLayer, CompiledParamDefault,
    CompiledParameter,
};
use crate::curves::{CompiledFloatCurve, CompiledWarpWindow, FloatCurveAsset, WarpWindowAsset};
use crate::diagnostics::{CompileDiagnostic, DiagnosticCode, DiagnosticLocation};
use crate::ids::{
    BlendProfileId, ClipSlotId, CurveId, EventId, LayerId, MaskId, ParamId, PoseGraphId, SlotId,
    StableClipId, StableCurveId, StableEventId, StableLayerId, StableMachineId, StableParamId,
    StateMachineId, SyncGroupId, WarpTargetId, stable_guid_from_bytes,
};
use std::collections::BTreeMap;

pub(crate) struct SymbolTables {
    pub(crate) params: BTreeMap<StableParamId, (ParamId, CompiledParamDefault)>,
    pub(crate) clips: BTreeMap<StableClipId, ClipSlotId>,
    pub(crate) machines: BTreeMap<StableMachineId, StateMachineId>,
    pub(crate) events: BTreeMap<StableEventId, EventId>,
    pub(crate) curves: BTreeMap<StableCurveId, CurveId>,
    pub(crate) event_name_hashes: Vec<(u64, EventId)>,
    pub(crate) curve_name_hashes: Vec<(u64, CurveId)>,
    pub(crate) sync_groups: BTreeMap<String, SyncGroupId>,
    masks: BTreeMap<String, MaskId>,
    pub(crate) slots: BTreeMap<String, SlotId>,
    profiles: BTreeMap<String, BlendProfileId>,
    pub(crate) warps: BTreeMap<String, WarpTargetId>,
    pub(crate) pose_graph_guids: Vec<u64>,
}

impl SymbolTables {
    pub(crate) fn new() -> Self {
        Self {
            params: BTreeMap::new(),
            clips: BTreeMap::new(),
            machines: BTreeMap::new(),
            events: BTreeMap::new(),
            curves: BTreeMap::new(),
            event_name_hashes: Vec::new(),
            curve_name_hashes: Vec::new(),
            sync_groups: BTreeMap::new(),
            masks: BTreeMap::new(),
            slots: BTreeMap::new(),
            profiles: BTreeMap::new(),
            warps: BTreeMap::new(),
            pose_graph_guids: Vec::new(),
        }
    }

    pub(super) fn intern_sync_group(&mut self, name: Option<&str>) -> Option<SyncGroupId> {
        let trimmed = name.map(str::trim).filter(|s| !s.is_empty())?;
        if let Some(&id) = self.sync_groups.get(trimmed) {
            return Some(id);
        }
        let id = SyncGroupId(self.sync_groups.len() as u32);
        self.sync_groups.insert(trimmed.to_string(), id);
        Some(id)
    }

    pub(super) fn intern_mask(&mut self, name: Option<&str>) -> Option<MaskId> {
        let trimmed = name.map(str::trim).filter(|s| !s.is_empty())?;
        if let Some(&id) = self.masks.get(trimmed) {
            return Some(id);
        }
        let id = MaskId(self.masks.len() as u32);
        self.masks.insert(trimmed.to_string(), id);
        Some(id)
    }

    pub(super) fn intern_slot(&mut self, name: Option<&str>) -> Option<SlotId> {
        let trimmed = name.map(str::trim).filter(|s| !s.is_empty())?;
        if let Some(&id) = self.slots.get(trimmed) {
            return Some(id);
        }
        let id = SlotId(self.slots.len() as u32);
        self.slots.insert(trimmed.to_string(), id);
        Some(id)
    }

    pub(super) fn intern_profile(&mut self, name: Option<&str>) -> Option<BlendProfileId> {
        let trimmed = name.map(str::trim).filter(|s| !s.is_empty())?;
        if let Some(&id) = self.profiles.get(trimmed) {
            return Some(id);
        }
        let id = BlendProfileId(self.profiles.len() as u32);
        self.profiles.insert(trimmed.to_string(), id);
        Some(id)
    }

    pub(crate) fn intern_pose_graph(&mut self, graph_guid: u64) -> PoseGraphId {
        if let Some(existing) = self.pose_graph_guids.iter().position(|&g| g == graph_guid) {
            return PoseGraphId(existing as u32);
        }
        let id = PoseGraphId(self.pose_graph_guids.len() as u32);
        self.pose_graph_guids.push(graph_guid);
        id
    }

    pub(crate) fn intern_warp(&mut self, name: Option<&str>) -> Option<WarpTargetId> {
        let trimmed = name.map(str::trim).filter(|s| !s.is_empty())?;
        if let Some(&id) = self.warps.get(trimmed) {
            return Some(id);
        }
        let id = WarpTargetId(self.warps.len() as u32);
        self.warps.insert(trimmed.to_string(), id);
        Some(id)
    }

    pub(crate) fn intern_event(&mut self, guid: StableEventId, name: &str) -> EventId {
        let effective = if guid.is_valid() {
            guid
        } else {
            StableEventId(stable_guid_from_bytes(name.as_bytes()))
        };
        let hash = stable_guid_from_bytes(name.as_bytes());
        if let Some(&id) = self.events.get(&effective) {
            if !self.event_name_hashes.iter().any(|(h, _)| *h == hash) {
                self.event_name_hashes.push((hash, id));
            }
            return id;
        }
        let id = EventId(self.events.len() as u32);
        self.events.insert(effective, id);
        self.event_name_hashes.push((hash, id));
        id
    }

    pub(crate) fn intern_curve(&mut self, guid: StableCurveId, name: &str) -> CurveId {
        let effective = if guid.is_valid() {
            guid
        } else {
            StableCurveId(stable_guid_from_bytes(name.as_bytes()))
        };
        let hash = stable_guid_from_bytes(name.as_bytes());
        if let Some(&id) = self.curves.get(&effective) {
            if !self.curve_name_hashes.iter().any(|(h, _)| *h == hash) {
                self.curve_name_hashes.push((hash, id));
            }
            return id;
        }
        let id = CurveId(self.curves.len() as u32);
        self.curves.insert(effective, id);
        self.curve_name_hashes.push((hash, id));
        id
    }
}

pub(super) struct CompiledParamTables {
    pub(super) parameters: Vec<CompiledParameter>,
    pub(super) guid_map: Vec<(StableParamId, ParamId)>,
    pub(super) name_hashes: Vec<(u64, ParamId)>,
}

pub(super) fn compile_parameters(
    asset: &AnimatorControllerAsset,
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> CompiledParamTables {
    let mut compiled = Vec::with_capacity(asset.parameters.len());
    let mut name_hashes = Vec::with_capacity(asset.parameters.len());

    for param in &asset.parameters {
        if !param.guid.is_valid() || tables.params.contains_key(&param.guid) {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::DuplicateStableGuid,
                DiagnosticLocation {
                    param_guid: Some(param.guid),
                    ..Default::default()
                },
                "Parameter has invalid or duplicate GUID; skipped",
            ));
            continue;
        }
        let default_value = match param.default_value {
            ParameterDefault::Bool(b) => CompiledParamDefault::Bool(b),
            ParameterDefault::Int(i) => CompiledParamDefault::Int(i),
            ParameterDefault::Float { default, damp_time } => {
                let loc = DiagnosticLocation {
                    param_guid: Some(param.guid),
                    ..Default::default()
                };
                CompiledParamDefault::Float {
                    default: sanitize_finite(default, 0.0, loc, "parameter default", diags),
                    damp_time: sanitize_finite(damp_time, 0.0, loc, "parameter damp_time", diags)
                        .max(0.0),
                }
            }
            ParameterDefault::Trigger => CompiledParamDefault::Trigger,
        };
        let id = ParamId(compiled.len() as u32);
        tables.params.insert(param.guid, (id, default_value));
        compiled.push(CompiledParameter {
            guid: param.guid,
            default_value,
        });
        name_hashes.push((stable_guid_from_bytes(param.name.as_bytes()), id));
    }

    let mut guid_map: Vec<(StableParamId, ParamId)> =
        tables.params.iter().map(|(&g, &(id, _))| (g, id)).collect();
    guid_map.sort_by_key(|(g, _)| *g);
    name_hashes.sort_by_key(|(h, _)| *h);
    CompiledParamTables {
        parameters: compiled,
        guid_map,
        name_hashes,
    }
}

pub(super) struct CompiledClipTables {
    pub(super) assets: Vec<u64>,
    pub(super) durations: Vec<f32>,
    pub(super) guid_map: Vec<(StableClipId, ClipSlotId)>,
}

pub(super) fn compile_clip_slots(
    asset: &AnimatorControllerAsset,
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> CompiledClipTables {
    let mut assets = Vec::with_capacity(asset.clip_slots.len());
    let mut durations = Vec::with_capacity(asset.clip_slots.len());
    for slot in &asset.clip_slots {
        if !slot.guid.is_valid() || tables.clips.contains_key(&slot.guid) {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::DuplicateStableGuid,
                DiagnosticLocation::default(),
                "Clip slot has invalid or duplicate GUID; skipped",
            ));
            continue;
        }
        let id = ClipSlotId(assets.len() as u32);
        tables.clips.insert(slot.guid, id);
        assets.push(slot.default_clip_asset_guid);
        let dur = sanitize_finite(
            slot.duration_secs,
            1.0,
            DiagnosticLocation::default(),
            "clip duration_secs",
            diags,
        )
        .max(0.01);
        durations.push(dur);
    }
    let mut guid_map: Vec<(StableClipId, ClipSlotId)> =
        tables.clips.iter().map(|(&g, &id)| (g, id)).collect();
    guid_map.sort_by_key(|(g, _)| *g);
    CompiledClipTables {
        assets,
        durations,
        guid_map,
    }
}

pub(super) fn compile_curves(
    asset: &AnimatorControllerAsset,
    tables: &mut SymbolTables,
) -> Vec<(StableCurveId, CurveId)> {
    for (guid, name) in &asset.curve_names {
        let _ = tables.intern_curve(*guid, name);
    }
    let mut map: Vec<(StableCurveId, CurveId)> =
        tables.curves.iter().map(|(&g, &id)| (g, id)).collect();
    map.sort_by_key(|(g, _)| *g);
    map
}

pub(crate) fn compile_events_list(
    events: &[AnimEventDef],
    loc: DiagnosticLocation,
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> Vec<CompiledAnimEvent> {
    let mut out: Vec<CompiledAnimEvent> = events
        .iter()
        .map(|ev| CompiledAnimEvent {
            event_id: tables.intern_event(ev.guid, &ev.name),
            normalized_time: sanitize_finite(ev.normalized_time, 0.0, loc, "event time", diags)
                .clamp(0.0, 1.0),
            float_val: sanitize_finite(ev.float_val, 0.0, loc, "event float_val", diags),
            int_val: ev.int_val,
        })
        .collect();
    out.sort_by(|a, b| a.normalized_time.total_cmp(&b.normalized_time));
    out
}

pub(crate) fn compile_event_windows_list(
    windows: &[AnimEventWindowDef],
    loc: DiagnosticLocation,
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> Vec<CompiledAnimEventWindow> {
    let mut out: Vec<CompiledAnimEventWindow> = windows
        .iter()
        .map(|w| {
            let start =
                sanitize_finite(w.start_norm, 0.0, loc, "window start_norm", diags).clamp(0.0, 1.0);
            let end =
                sanitize_finite(w.end_norm, start, loc, "window end_norm", diags).clamp(start, 1.0);
            CompiledAnimEventWindow {
                event_id: tables.intern_event(w.guid, &w.name),
                start_norm: start,
                end_norm: end,
                float_val: sanitize_finite(w.float_val, 0.0, loc, "window float_val", diags),
                int_val: w.int_val,
            }
        })
        .collect();
    out.sort_by(|a, b| a.start_norm.total_cmp(&b.start_norm));
    out
}

pub(crate) fn compile_curves_list(
    curves: &[FloatCurveAsset],
    loc: DiagnosticLocation,
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> Vec<CompiledFloatCurve> {
    curves
        .iter()
        .map(|c| {
            let curve_id = tables.intern_curve(c.guid, &c.name);
            let mut keys: Vec<crate::curves::FloatCurveKey> = c
                .keys
                .iter()
                .map(|k| crate::curves::FloatCurveKey {
                    time_norm: sanitize_finite(k.time_norm, 0.0, loc, "curve key time", diags)
                        .clamp(0.0, 1.0),
                    value: sanitize_finite(k.value, 0.0, loc, "curve key value", diags),
                    in_tangent: sanitize_finite(k.in_tangent, 0.0, loc, "curve in_tangent", diags),
                    out_tangent: sanitize_finite(
                        k.out_tangent,
                        0.0,
                        loc,
                        "curve out_tangent",
                        diags,
                    ),
                    tangent_mode: k.tangent_mode,
                })
                .collect();
            keys.sort_by(|a, b| a.time_norm.total_cmp(&b.time_norm));
            CompiledFloatCurve { curve_id, keys }
        })
        .collect()
}

pub(crate) fn compile_warp_windows_list(
    warps: &[WarpWindowAsset],
    loc: DiagnosticLocation,
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> Vec<CompiledWarpWindow> {
    warps
        .iter()
        .filter_map(|w| {
            let target_id = tables.intern_warp(Some(&w.target_name))?;
            let start =
                sanitize_finite(w.start_norm, 0.0, loc, "warp start_norm", diags).clamp(0.0, 1.0);
            let end =
                sanitize_finite(w.end_norm, start, loc, "warp end_norm", diags).clamp(start, 1.0);
            Some(CompiledWarpWindow {
                target_id,
                start_norm: start,
                end_norm: end,
                warp_translation: w.warp_translation,
                warp_rotation: w.warp_rotation,
            })
        })
        .collect()
}

pub(crate) fn build_name_hash_table<T: Copy>(map: &BTreeMap<String, T>) -> Vec<(u64, T)> {
    let mut out: Vec<(u64, T)> = map
        .iter()
        .map(|(name, &id)| (stable_guid_from_bytes(name.as_bytes()), id))
        .collect();
    out.sort_by_key(|(h, _)| *h);
    out
}

pub(super) fn compile_layers(
    layers: &[LayerAsset],
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> Vec<CompiledLayer> {
    let mut out = Vec::with_capacity(layers.len());
    let mut seen_guids: BTreeMap<StableLayerId, ()> = BTreeMap::new();

    for layer in layers {
        let loc = DiagnosticLocation {
            layer_guid: Some(layer.guid),
            machine_guid: Some(layer.root_machine_guid),
            ..Default::default()
        };
        if !layer.guid.is_valid() || seen_guids.contains_key(&layer.guid) {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::DuplicateStableGuid,
                loc,
                "Layer has invalid or duplicate GUID; skipped",
            ));
            continue;
        }
        let Some(&root_machine) = tables.machines.get(&layer.root_machine_guid) else {
            diags.push(CompileDiagnostic::error(
                DiagnosticCode::MissingRootStateMachine,
                loc,
                "Layer references missing root state machine GUID; layer skipped",
            ));
            continue;
        };
        seen_guids.insert(layer.guid, ());
        let layer_id = LayerId(out.len() as u32);
        out.push(CompiledLayer {
            guid: layer.guid,
            layer_id,
            root_machine,
            default_weight: sanitize_finite(layer.default_weight, 1.0, loc, "layer weight", diags)
                .clamp(0.0, 1.0),
            blend_mode: layer.blend_mode,
            mask_id: tables.intern_mask(layer.mask_name.as_deref()),
            montage_slot: tables.intern_slot(layer.montage_slot.as_deref()),
            sync_group: tables.intern_sync_group(layer.sync_group.as_deref()),
        });
    }
    out
}

pub(super) fn resolve_float_param(
    loc: DiagnosticLocation,
    guid: Option<StableParamId>,
    tables: &SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> Option<ParamId> {
    let g = guid?;
    let Some(&(id, def)) = tables.params.get(&g) else {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::MissingParameter,
            DiagnosticLocation {
                param_guid: Some(g),
                ..loc
            },
            "Missing float parameter GUID",
        ));
        return None;
    };
    if !matches!(def, CompiledParamDefault::Float { .. }) {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::ParameterTypeMismatch,
            DiagnosticLocation {
                param_guid: Some(g),
                ..loc
            },
            "Expected float parameter type",
        ));
        return None;
    }
    Some(id)
}

pub(super) fn resolve_bool_param(
    loc: DiagnosticLocation,
    guid: Option<StableParamId>,
    tables: &SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> Option<ParamId> {
    let g = guid?;
    let Some(&(id, def)) = tables.params.get(&g) else {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::MissingParameter,
            DiagnosticLocation {
                param_guid: Some(g),
                ..loc
            },
            "Missing bool parameter GUID",
        ));
        return None;
    };
    if !matches!(def, CompiledParamDefault::Bool(_)) {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::ParameterTypeMismatch,
            DiagnosticLocation {
                param_guid: Some(g),
                ..loc
            },
            "Expected bool parameter type",
        ));
        return None;
    }
    Some(id)
}

pub(super) fn sanitize_finite(
    value: f32,
    fallback: f32,
    loc: DiagnosticLocation,
    field_name: &str,
    diags: &mut Vec<CompileDiagnostic>,
) -> f32 {
    if value.is_finite() {
        value
    } else {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::NonFiniteNumericValue,
            loc,
            format!("Non-finite numeric value in {field_name}; clamped to {fallback}"),
        ));
        fallback
    }
}
