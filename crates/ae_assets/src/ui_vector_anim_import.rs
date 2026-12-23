// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Importers converting external vector keyframe JSON into `.aeuianim` ([`UiAnimClipAsset`])
//! and compact binary vector state-machine streams (`"AEVS"` v1) into
//! `(`[`UiStateMachine`]`, `[`UiAnimClipAsset`]`)`, plus a deterministic cross-asset usage /
//! reference dependency scanner ([`UiAssetUsageGraph`]).

use crate::ui_design_import::stable_design_id;
use ae_plugin_api::{EntityGuid, UiAssetHeader, UiAssetKind};
use ae_ui_reactive::animation::{
    UiAnimClipAsset, UiAnimPropertyTarget, UiAnimTrack, UiAnimValue, UiEasing, UiKeyframe,
    UiPlaybackWrapMode, UiStateMachine, UiStateSnapshot, UiStateTransitionSpec, UiVisualState,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const VECTOR_SM_MAGIC: &[u8; 4] = b"AEVS";
const VECTOR_SM_VERSION: u16 = 1;
const UI_ASSET_EXTENSIONS: &[&str] = &[
    ".aeuitree",
    ".aeuitemplate",
    ".aeuistyle",
    ".aeuitheme",
    ".aeuianim",
    ".aeuiflow",
    ".aeuiaction",
    ".aeuiloc",
];

/// One keyframe entry inside an external vector keyframe JSON document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorKeyframeJson {
    /// Timestamp in seconds (`>= 0.0`, finite).
    pub time_sec: f32,
    /// Keyframed scalar, vector, color, or bool value.
    pub value: UiAnimValue,
    /// Interpolation easing toward the next keyframe.
    #[serde(default)]
    pub easing: UiEasing,
}

/// One animated channel targeting a persistent logical node identifier.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorTrackJson {
    /// Logical target identifier hashed deterministically into an [`EntityGuid`].
    pub target_id: String,
    /// Animated UI property channel.
    pub property: UiAnimPropertyTarget,
    /// Ordered or unordered keyframe samples (sorted ascending on import).
    pub keyframes: Vec<VectorKeyframeJson>,
}

/// Root external vector keyframe JSON document converted into [`UiAnimClipAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VectorKeyframeDocument {
    /// Clip asset name.
    pub name: String,
    /// Nominal clip duration in seconds (`>= 0.0`).
    pub duration_sec: f32,
    /// Playback wrap mode (`Once`, `Loop`, `PingPong`).
    #[serde(default)]
    pub wrap_mode: UiPlaybackWrapMode,
    /// Animated property tracks.
    pub tracks: Vec<VectorTrackJson>,
}

/// Imports an external vector keyframe JSON document into a validated [`UiAnimClipAsset`].
pub fn import_vector_keyframes_json(json: &str) -> Result<UiAnimClipAsset, String> {
    let doc: VectorKeyframeDocument =
        serde_json::from_str(json).map_err(|err| format!("Invalid keyframe JSON: {err}"))?;
    if doc.name.trim().is_empty() {
        return Err("Keyframe clip name cannot be empty".to_string());
    }
    if !doc.duration_sec.is_finite() || doc.duration_sec < 0.0 {
        return Err("Keyframe clip duration_sec must be finite and >= 0.0".to_string());
    }

    let mut tracks = Vec::with_capacity(doc.tracks.len());
    for tr in doc.tracks {
        if tr.target_id.trim().is_empty() {
            return Err("Keyframe track target_id cannot be empty".to_string());
        }
        let mut keyframes = Vec::with_capacity(tr.keyframes.len());
        for kf in tr.keyframes {
            if !kf.time_sec.is_finite() || kf.time_sec < 0.0 {
                return Err("Keyframe time_sec must be finite and >= 0.0".to_string());
            }
            if !kf.value.is_finite_valid() {
                return Err("Keyframe value contains non-finite float".to_string());
            }
            keyframes.push(UiKeyframe {
                time_sec: kf.time_sec,
                value: kf.value,
                easing: kf.easing,
            });
        }
        keyframes.sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
        tracks.push(UiAnimTrack {
            target_guid: EntityGuid(u128::from(stable_design_id("anim_target", &tr.target_id))),
            property: tr.property,
            keyframes,
        });
    }

    let asset = UiAnimClipAsset {
        header: UiAssetHeader::new(UiAssetKind::Animation),
        name: doc.name,
        duration_sec: doc.duration_sec,
        wrap_mode: doc.wrap_mode,
        tracks,
        events: Vec::new(),
    };
    asset
        .header
        .validate(Some(UiAssetKind::Animation))
        .map_err(|err| err.to_string())?;
    Ok(asset)
}

/// Encodes a compact binary `"AEVS"` v1 vector state-machine blob for round-trip tools/tests.
#[must_use]
pub fn encode_vector_state_machine_bytes(
    states: &[(UiVisualState, UiStateSnapshot)],
    transitions: &[UiStateTransitionSpec],
    clip_duration_sec: f32,
) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(VECTOR_SM_MAGIC);
    out.extend_from_slice(&VECTOR_SM_VERSION.to_be_bytes());
    out.extend_from_slice(&(states.len() as u16).to_be_bytes());
    out.extend_from_slice(&(transitions.len() as u16).to_be_bytes());
    out.extend_from_slice(&clip_duration_sec.max(0.0).to_be_bytes());
    for (state, snap) in states {
        out.push(encode_visual_state(state));
        out.extend_from_slice(&snap.translation[0].to_be_bytes());
        out.extend_from_slice(&snap.translation[1].to_be_bytes());
        out.extend_from_slice(&snap.scale[0].to_be_bytes());
        out.extend_from_slice(&snap.scale[1].to_be_bytes());
        out.extend_from_slice(&snap.rotation_deg.to_be_bytes());
        out.extend_from_slice(&snap.alpha.to_be_bytes());
    }
    for tr in transitions {
        out.push(tr.from.as_ref().map_or(255, encode_visual_state));
        out.push(encode_visual_state(&tr.to));
        out.extend_from_slice(&tr.duration_sec.max(0.0).to_be_bytes());
        out.push(encode_easing(tr.easing));
    }
    out
}

/// Safely imports a binary `"AEVS"` v1 vector state machine into a live [`UiStateMachine`] and
/// paired `.aeuianim` [`UiAnimClipAsset`].
///
/// Rejects malformed magic headers, unsupported versions, truncated records, and non-finite floats
/// cleanly without panicking.
pub fn import_vector_state_machine_bytes(
    name: &str,
    bytes: &[u8],
) -> Result<(UiStateMachine, UiAnimClipAsset), String> {
    let mut cur = BinCursor { bytes, pos: 0 };
    let magic = cur
        .take(4)
        .ok_or_else(|| "Truncated state machine magic".to_string())?;
    if magic != VECTOR_SM_MAGIC {
        return Err("Invalid vector state machine magic (expected AEVS)".to_string());
    }
    let version = cur
        .read_u16_be()
        .ok_or_else(|| "Truncated state machine version".to_string())?;
    if version != VECTOR_SM_VERSION {
        return Err(format!(
            "Unsupported vector state machine version {version} (expected {VECTOR_SM_VERSION})"
        ));
    }
    let state_count = usize::from(
        cur.read_u16_be()
            .ok_or_else(|| "Truncated state count".to_string())?,
    );
    let transition_count = usize::from(
        cur.read_u16_be()
            .ok_or_else(|| "Truncated transition count".to_string())?,
    );
    let duration_sec = cur
        .read_f32_be()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or_else(|| "Invalid state machine clip duration".to_string())?;

    let mut machine = UiStateMachine::new(UiStateSnapshot::default());
    let mut tracks = Vec::with_capacity(state_count);
    let root_guid = EntityGuid(u128::from(stable_design_id("sm_root", name)));

    for idx in 0..state_count {
        let state = decode_visual_state(
            cur.read_u8()
                .ok_or_else(|| format!("Truncated state kind at index {idx}"))?,
        )
        .ok_or_else(|| format!("Unknown visual state id at index {idx}"))?;
        let tx = read_finite_f32(&mut cur, "state.tx")?;
        let ty = read_finite_f32(&mut cur, "state.ty")?;
        let sx = read_finite_f32(&mut cur, "state.sx")?;
        let sy = read_finite_f32(&mut cur, "state.sy")?;
        let rot = read_finite_f32(&mut cur, "state.rot")?;
        let alpha = read_finite_f32(&mut cur, "state.alpha")?.clamp(0.0, 1.0);
        let snap = UiStateSnapshot {
            translation: [tx, ty],
            scale: [sx, sy],
            rotation_deg: rot,
            alpha,
            color: [1.0, 1.0, 1.0, 1.0],
        };
        machine.define_state(state, snap);
        tracks.push(UiAnimTrack {
            target_guid: root_guid,
            property: UiAnimPropertyTarget::ElementAlpha,
            keyframes: vec![UiKeyframe {
                time_sec: 0.0,
                value: UiAnimValue::Float(alpha),
                easing: UiEasing::Linear,
            }],
        });
    }

    for idx in 0..transition_count {
        let raw_from = cur
            .read_u8()
            .ok_or_else(|| format!("Truncated transition from at index {idx}"))?;
        let from = if raw_from == 255 {
            None
        } else {
            Some(
                decode_visual_state(raw_from)
                    .ok_or_else(|| format!("Unknown transition source state at index {idx}"))?,
            )
        };
        let to = decode_visual_state(
            cur.read_u8()
                .ok_or_else(|| format!("Truncated transition to at index {idx}"))?,
        )
        .ok_or_else(|| format!("Unknown transition target state at index {idx}"))?;
        let tr_dur = read_finite_f32(&mut cur, "transition.duration")?.max(0.0);
        let easing = decode_easing(
            cur.read_u8()
                .ok_or_else(|| format!("Truncated transition easing at index {idx}"))?,
        )
        .ok_or_else(|| format!("Unknown transition easing at index {idx}"))?;
        machine.add_transition(UiStateTransitionSpec {
            from,
            to,
            duration_sec: tr_dur,
            easing,
        });
    }

    let clip = UiAnimClipAsset {
        header: UiAssetHeader::new(UiAssetKind::Animation),
        name: name.to_string(),
        duration_sec,
        wrap_mode: UiPlaybackWrapMode::Once,
        tracks,
        events: Vec::new(),
    };
    clip.header
        .validate(Some(UiAssetKind::Animation))
        .map_err(|err| err.to_string())?;
    Ok((machine, clip))
}

/// Deterministic forward & reverse dependency graph across text-based UI asset documents.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiAssetUsageGraph {
    /// Ordered outgoing references (`source_asset -> [referenced_assets...]`).
    pub references: BTreeMap<String, Vec<String>>,
    /// Ordered reverse usages (`target_asset -> [assets_using_it...]`).
    pub dependents: BTreeMap<String, Vec<String>>,
}

impl UiAssetUsageGraph {
    /// Returns assets directly referenced by `asset_name`.
    #[must_use]
    pub fn references_of(&self, asset_name: &str) -> &[String] {
        self.references.get(asset_name).map_or(&[], Vec::as_slice)
    }

    /// Returns assets that depend on / reference `asset_name`.
    #[must_use]
    pub fn usages_of(&self, asset_name: &str) -> &[String] {
        self.dependents.get(asset_name).map_or(&[], Vec::as_slice)
    }

    /// Returns assets with zero incoming references from any other document.
    #[must_use]
    pub fn unused_assets(&self) -> Vec<String> {
        self.references
            .keys()
            .filter(|name| self.dependents.get(*name).is_none_or(Vec::is_empty))
            .cloned()
            .collect()
    }
}

/// Scans `(asset_name, text_content)` pairs and builds a deterministic [`UiAssetUsageGraph`].
///
/// Detects explicit references by filename (e.g. `"Button.aeuitemplate"`) across all registered
/// UI asset extensions while ignoring self-references.
#[must_use]
pub fn scan_ui_asset_usage_graph(documents: &[(&str, &str)]) -> UiAssetUsageGraph {
    let mut all_names: BTreeSet<&str> = BTreeSet::new();
    for (name, _) in documents {
        if UI_ASSET_EXTENSIONS.iter().any(|ext| name.ends_with(ext)) {
            all_names.insert(*name);
        }
    }

    let mut references: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for &(name, _) in documents {
        references.entry(name.to_string()).or_default();
        dependents.entry(name.to_string()).or_default();
    }

    for &(src, content) in documents {
        for &candidate in &all_names {
            if candidate == src || !content.contains(candidate) {
                continue;
            }
            let out = references.entry(src.to_string()).or_default();
            if !out.iter().any(|existing| existing == candidate) {
                out.push(candidate.to_string());
            }
            let rev = dependents.entry(candidate.to_string()).or_default();
            if !rev.iter().any(|existing| existing == src) {
                rev.push(src.to_string());
            }
        }
    }
    for list in references.values_mut() {
        list.sort();
    }
    for list in dependents.values_mut() {
        list.sort();
    }
    UiAssetUsageGraph {
        references,
        dependents,
    }
}

struct BinCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> BinCursor<'a> {
    fn take(&mut self, len: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(len)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn read_u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn read_u16_be(&mut self) -> Option<u16> {
        let b = self.take(2)?;
        Some(u16::from_be_bytes([b[0], b[1]]))
    }

    fn read_f32_be(&mut self) -> Option<f32> {
        let b = self.take(4)?;
        Some(f32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
}

fn read_finite_f32(cur: &mut BinCursor<'_>, label: &str) -> Result<f32, String> {
    cur.read_f32_be()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("Invalid or truncated float for '{label}'"))
}

const fn encode_visual_state(state: &UiVisualState) -> u8 {
    match state {
        UiVisualState::Normal => 0,
        UiVisualState::Hover => 1,
        UiVisualState::Pressed => 2,
        UiVisualState::Focused => 3,
        UiVisualState::Disabled => 4,
        UiVisualState::Selected => 5,
        UiVisualState::Custom(_) => 6,
    }
}

const fn decode_visual_state(raw: u8) -> Option<UiVisualState> {
    match raw {
        0 => Some(UiVisualState::Normal),
        1 => Some(UiVisualState::Hover),
        2 => Some(UiVisualState::Pressed),
        3 => Some(UiVisualState::Focused),
        4 => Some(UiVisualState::Disabled),
        5 => Some(UiVisualState::Selected),
        _ => None,
    }
}

const fn encode_easing(easing: UiEasing) -> u8 {
    match easing {
        UiEasing::Linear => 0,
        UiEasing::Step => 1,
        UiEasing::QuadIn => 2,
        UiEasing::QuadOut => 3,
        UiEasing::QuadInOut => 4,
        UiEasing::CubicIn => 5,
        UiEasing::CubicOut => 6,
        UiEasing::CubicInOut => 7,
        UiEasing::BackOut => 8,
        UiEasing::BackInOut => 9,
        UiEasing::CubicBezier { .. } => 10,
    }
}

const fn decode_easing(raw: u8) -> Option<UiEasing> {
    match raw {
        0 => Some(UiEasing::Linear),
        1 => Some(UiEasing::Step),
        2 => Some(UiEasing::QuadIn),
        3 => Some(UiEasing::QuadOut),
        4 => Some(UiEasing::QuadInOut),
        5 => Some(UiEasing::CubicIn),
        6 => Some(UiEasing::CubicOut),
        7 => Some(UiEasing::CubicInOut),
        8 => Some(UiEasing::BackOut),
        9 => Some(UiEasing::BackInOut),
        _ => None,
    }
}
