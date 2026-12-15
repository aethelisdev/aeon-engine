// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Strongly typed glTF 2.0 `extras` JSON metadata parser extracting animation events, event windows,
//! float curves, warp windows, sync markers, loop overrides, root motion axes, and morph target names.

use ae_animation::SyncMarker3D;
use ae_animator::{
    AnimEventDef, AnimEventWindowDef, FloatCurveAsset, FloatCurveKey, RootMotionMode,
    StableCurveId, StableEventId, TangentMode, WarpWindowAsset, stable_guid_from_bytes,
};
use serde::Deserialize;

/// Typed authoring metadata optionally embedded inside glTF `animation.extras` JSON.
///
/// Supports either a nested `"aeon": { ... }` namespace or top-level keys matching this schema.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GltfAnimationExtras {
    /// Optional explicit loop override authored inside `extras`.
    pub looping: Option<bool>,
    /// Optional authored sample rate hint in Hz.
    pub sample_rate_hz: Option<f32>,
    /// Optional explicit root joint index override.
    pub root_joint_index: Option<usize>,
    /// Optional explicit axis-level root motion override.
    pub root_motion: Option<RootMotionMode>,
    /// Extracted point events (`normalized_time` in `[0.0, 1.0]`).
    pub events: Vec<AnimEventDef>,
    /// Extracted windowed events (`WindowStart` / `WindowTick` / `WindowEnd`).
    pub event_windows: Vec<AnimEventWindowDef>,
    /// Extracted custom float curves (`FloatCurveAsset`).
    pub float_curves: Vec<FloatCurveAsset>,
    /// Extracted motion warping intervals (`WarpWindowAsset`).
    pub warp_windows: Vec<WarpWindowAsset>,
    /// Extracted normalized locomotion sync markers (`SyncMarker3D`).
    pub sync_markers: Vec<SyncMarker3D>,
}

#[derive(Deserialize, Default)]
struct RawExtrasEnvelope {
    aeon: Option<RawAnimationExtras>,
    #[serde(flatten)]
    flat: RawAnimationExtras,
}

#[derive(Deserialize, Default)]
struct RawAnimationExtras {
    looping: Option<bool>,
    #[serde(rename = "loop")]
    is_loop: Option<bool>,
    sample_rate_hz: Option<f32>,
    root_joint: Option<usize>,
    root_motion: Option<RawRootMotion>,
    #[serde(default)]
    events: Vec<RawEvent>,
    #[serde(default)]
    event_windows: Vec<RawEventWindow>,
    #[serde(default)]
    float_curves: Vec<RawFloatCurve>,
    #[serde(default)]
    curves: Vec<RawFloatCurve>,
    #[serde(default)]
    warp_windows: Vec<RawWarpWindow>,
    #[serde(default)]
    sync_markers: Vec<RawSyncMarker>,
}

#[derive(Deserialize)]
struct RawRootMotion {
    #[serde(default = "default_true")]
    bake_rotation_y: bool,
    #[serde(default = "default_true")]
    bake_position_xz: bool,
    #[serde(default = "default_true")]
    bake_position_y: bool,
}

const fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
struct RawEvent {
    name: String,
    #[serde(default)]
    normalized_time: Option<f32>,
    #[serde(default)]
    time_secs: Option<f32>,
    #[serde(default)]
    float_val: f32,
    #[serde(default)]
    int_val: i32,
}

#[derive(Deserialize)]
struct RawEventWindow {
    name: String,
    start_norm: f32,
    end_norm: f32,
    #[serde(default)]
    float_val: f32,
    #[serde(default)]
    int_val: i32,
}

#[derive(Deserialize)]
struct RawFloatCurve {
    name: String,
    #[serde(default)]
    keys: Vec<RawCurveKey>,
}

#[derive(Deserialize)]
struct RawCurveKey {
    time_norm: f32,
    value: f32,
    #[serde(default)]
    in_tangent: f32,
    #[serde(default)]
    out_tangent: f32,
    #[serde(default)]
    tangent_mode: Option<String>,
}

#[derive(Deserialize)]
struct RawWarpWindow {
    target_name: String,
    start_norm: f32,
    end_norm: f32,
    #[serde(default = "default_true")]
    warp_translation: bool,
    #[serde(default = "default_true")]
    warp_rotation: bool,
}

#[derive(Deserialize)]
struct RawSyncMarker {
    name: String,
    time_norm: f32,
    #[serde(default)]
    marker_tag: u32,
}

#[derive(Deserialize)]
struct RawMeshExtras {
    #[serde(rename = "targetNames", default)]
    target_names: Vec<String>,
}

/// Extracts optional `targetNames` strings embedded in a glTF `mesh.extras` JSON block.
#[must_use]
pub fn parse_mesh_morph_target_names(mesh: &gltf::Mesh<'_>) -> Vec<String> {
    let Some(raw) = mesh.extras().as_ref() else {
        return Vec::new();
    };
    serde_json::from_str::<RawMeshExtras>(raw.get())
        .map(|parsed| parsed.target_names)
        .unwrap_or_default()
}

/// Parses optional glTF `animation.extras` JSON metadata safely, ignoring unrecognized fields
/// and converting `time_secs` timestamps to normalized `[0.0, 1.0]` clip coordinates when needed.
#[must_use]
pub fn parse_animation_extras(raw_json: &str, duration_secs: f32) -> GltfAnimationExtras {
    let Ok(env) = serde_json::from_str::<RawExtrasEnvelope>(raw_json) else {
        return GltfAnimationExtras::default();
    };
    let src = env.aeon.unwrap_or(env.flat);
    let safe_dur = if duration_secs.is_finite() && duration_secs > 1e-6 {
        duration_secs
    } else {
        1.0
    };

    let events = src
        .events
        .into_iter()
        .filter(|e| !e.name.trim().is_empty())
        .map(|e| {
            let norm = e
                .normalized_time
                .or_else(|| e.time_secs.map(|s| s / safe_dur))
                .unwrap_or(0.0);
            let clean_norm = if norm.is_finite() {
                norm.clamp(0.0, 1.0)
            } else {
                0.0
            };
            AnimEventDef {
                guid: StableEventId(stable_guid_from_bytes(e.name.as_bytes())),
                name: e.name,
                normalized_time: clean_norm,
                float_val: if e.float_val.is_finite() {
                    e.float_val
                } else {
                    0.0
                },
                int_val: e.int_val,
            }
        })
        .collect();

    let event_windows = src
        .event_windows
        .into_iter()
        .filter(|w| !w.name.trim().is_empty() && w.start_norm.is_finite() && w.end_norm.is_finite())
        .map(|w| {
            let s = w.start_norm.clamp(0.0, 1.0);
            let e = w.end_norm.clamp(s, 1.0);
            AnimEventWindowDef {
                guid: StableEventId(stable_guid_from_bytes(w.name.as_bytes())),
                name: w.name,
                start_norm: s,
                end_norm: e,
                float_val: if w.float_val.is_finite() {
                    w.float_val
                } else {
                    0.0
                },
                int_val: w.int_val,
            }
        })
        .collect();

    let raw_curves = src.float_curves.into_iter().chain(src.curves);
    let float_curves = raw_curves
        .filter(|c| !c.name.trim().is_empty())
        .map(|c| {
            let keys = c
                .keys
                .into_iter()
                .filter(|k| k.time_norm.is_finite() && k.value.is_finite())
                .map(|k| FloatCurveKey {
                    time_norm: k.time_norm.clamp(0.0, 1.0),
                    value: k.value,
                    in_tangent: if k.in_tangent.is_finite() {
                        k.in_tangent
                    } else {
                        0.0
                    },
                    out_tangent: if k.out_tangent.is_finite() {
                        k.out_tangent
                    } else {
                        0.0
                    },
                    tangent_mode: parse_tangent_mode(k.tangent_mode.as_deref()),
                })
                .collect();
            FloatCurveAsset {
                guid: StableCurveId(stable_guid_from_bytes(c.name.as_bytes())),
                name: c.name,
                keys,
            }
        })
        .collect();

    let warp_windows = src
        .warp_windows
        .into_iter()
        .filter(|w| {
            !w.target_name.trim().is_empty() && w.start_norm.is_finite() && w.end_norm.is_finite()
        })
        .map(|w| {
            let s = w.start_norm.clamp(0.0, 1.0);
            let e = w.end_norm.clamp(s, 1.0);
            WarpWindowAsset {
                target_name: w.target_name,
                start_norm: s,
                end_norm: e,
                warp_translation: w.warp_translation,
                warp_rotation: w.warp_rotation,
            }
        })
        .collect();

    let sync_markers = src
        .sync_markers
        .into_iter()
        .filter(|m| !m.name.trim().is_empty() && m.time_norm.is_finite())
        .map(|m| SyncMarker3D {
            name: m.name,
            time_norm: m.time_norm.clamp(0.0, 1.0),
            marker_tag: m.marker_tag,
        })
        .collect();

    let root_motion = src.root_motion.map(|rm| RootMotionMode {
        bake_rotation_y: rm.bake_rotation_y,
        bake_position_xz: rm.bake_position_xz,
        bake_position_y: rm.bake_position_y,
    });

    GltfAnimationExtras {
        looping: src.looping.or(src.is_loop),
        sample_rate_hz: src.sample_rate_hz.filter(|hz| hz.is_finite() && *hz >= 1.0),
        root_joint_index: src.root_joint,
        root_motion,
        events,
        event_windows,
        float_curves,
        warp_windows,
        sync_markers,
    }
}

fn parse_tangent_mode(mode: Option<&str>) -> TangentMode {
    match mode {
        Some(m) if m.eq_ignore_ascii_case("linear") => TangentMode::Linear,
        Some(m) if m.eq_ignore_ascii_case("constant") || m.eq_ignore_ascii_case("step") => {
            TangentMode::Constant
        }
        Some(m) if m.eq_ignore_ascii_case("free") => TangentMode::Free,
        _ => TangentMode::Auto,
    }
}
