// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Symbol interning tables, parameter/clip/curve/layer compilation, and numeric sanitization.

use crate::asset::{AnimatorControllerAsset, LayerAsset, ParameterDefault};
use crate::compiled::{CompiledLayer, CompiledParamDefault, CompiledParameter};
use crate::diagnostics::{CompileDiagnostic, DiagnosticCode, DiagnosticLocation};
use crate::ids::{
    BlendProfileId, ClipSlotId, CurveId, EventId, LayerId, MaskId, ParamId, SlotId, StableClipId,
    StableCurveId, StableEventId, StableLayerId, StableMachineId, StableParamId, StateMachineId,
    SyncGroupId, WarpTargetId, stable_guid_from_bytes,
};
use std::collections::BTreeMap;

pub(super) struct SymbolTables {
    pub(super) params: BTreeMap<StableParamId, (ParamId, CompiledParamDefault)>,
    pub(super) clips: BTreeMap<StableClipId, ClipSlotId>,
    pub(super) machines: BTreeMap<StableMachineId, StateMachineId>,
    pub(super) events: BTreeMap<StableEventId, EventId>,
    pub(super) curves: BTreeMap<StableCurveId, CurveId>,
    sync_groups: BTreeMap<String, SyncGroupId>,
    masks: BTreeMap<String, MaskId>,
    slots: BTreeMap<String, SlotId>,
    profiles: BTreeMap<String, BlendProfileId>,
    warps: BTreeMap<String, WarpTargetId>,
}

impl SymbolTables {
    pub(super) fn new() -> Self {
        Self {
            params: BTreeMap::new(),
            clips: BTreeMap::new(),
            machines: BTreeMap::new(),
            events: BTreeMap::new(),
            curves: BTreeMap::new(),
            sync_groups: BTreeMap::new(),
            masks: BTreeMap::new(),
            slots: BTreeMap::new(),
            profiles: BTreeMap::new(),
            warps: BTreeMap::new(),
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

    pub(super) fn intern_warp(&mut self, name: Option<&str>) -> Option<WarpTargetId> {
        let trimmed = name.map(str::trim).filter(|s| !s.is_empty())?;
        if let Some(&id) = self.warps.get(trimmed) {
            return Some(id);
        }
        let id = WarpTargetId(self.warps.len() as u32);
        self.warps.insert(trimmed.to_string(), id);
        Some(id)
    }

    pub(super) fn intern_event(&mut self, guid: StableEventId, name: &str) -> EventId {
        let effective = if guid.is_valid() {
            guid
        } else {
            StableEventId(stable_guid_from_bytes(name.as_bytes()))
        };
        if let Some(&id) = self.events.get(&effective) {
            return id;
        }
        let id = EventId(self.events.len() as u32);
        self.events.insert(effective, id);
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

pub(super) fn compile_clip_slots(
    asset: &AnimatorControllerAsset,
    tables: &mut SymbolTables,
    diags: &mut Vec<CompileDiagnostic>,
) -> (Vec<u64>, Vec<(StableClipId, ClipSlotId)>) {
    let mut defaults = Vec::with_capacity(asset.clip_slots.len());
    for slot in &asset.clip_slots {
        if !slot.guid.is_valid() || tables.clips.contains_key(&slot.guid) {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::DuplicateStableGuid,
                DiagnosticLocation::default(),
                "Clip slot has invalid or duplicate GUID; skipped",
            ));
            continue;
        }
        let id = ClipSlotId(defaults.len() as u32);
        tables.clips.insert(slot.guid, id);
        defaults.push(slot.default_clip_asset_guid);
    }
    let mut guid_map: Vec<(StableClipId, ClipSlotId)> =
        tables.clips.iter().map(|(&g, &id)| (g, id)).collect();
    guid_map.sort_by_key(|(g, _)| *g);
    (defaults, guid_map)
}

pub(super) fn compile_curves(
    asset: &AnimatorControllerAsset,
    tables: &mut SymbolTables,
) -> Vec<(StableCurveId, CurveId)> {
    for (guid, name) in &asset.curve_names {
        let effective = if guid.is_valid() {
            *guid
        } else {
            StableCurveId(stable_guid_from_bytes(name.as_bytes()))
        };
        if !tables.curves.contains_key(&effective) {
            let id = CurveId(tables.curves.len() as u32);
            tables.curves.insert(effective, id);
        }
    }
    let mut map: Vec<(StableCurveId, CurveId)> =
        tables.curves.iter().map(|(&g, &id)| (g, id)).collect();
    map.sort_by_key(|(g, _)| *g);
    map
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