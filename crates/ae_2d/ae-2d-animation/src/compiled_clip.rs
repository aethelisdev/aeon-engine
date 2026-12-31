// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Compiled string-free runtime representation of [`super::SpriteClip2D`] and O(1) slot lookup
//! library ([`SpriteClipLibrary`]).

use crate::clip_2d::{
    SPRITE_CLIP_2D_FORMAT_VERSION, SpriteClip2D, SpriteColorCurves, Transform2DCurves,
};
use ae_animator::{
    AnimationCodecId, ClipSlotId, CompileDiagnostic, CompiledAnimEvent, CompiledAnimEventWindow,
    CompiledAnimatorController, CompiledFloatCurve, CurveId, DiagnosticCode, DiagnosticLocation,
    EventDispatch, EventId, EventSweepSpec, FloatCurveAsset, FloatCurveKey, StableClipId,
    StableCurveId, StableEventId, stable_guid_from_bytes, sweep_events_and_windows,
};
use serde::{Deserialize, Serialize};

const MIN_FPS: f32 = 0.001;
const MAX_FPS: f32 = 10_000.0;
const FALLBACK_FPS: f32 = 12.0;
const MIN_FRAME_SECS: f32 = 1e-4;

/// Compiled string-free representation of one frame inside [`CompiledSpriteClip2D`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledSpriteFrame2D {
    /// Optional 128-bit asset GUID referencing an individual sprite frame texture.
    pub texture_guid: Option<u128>,
    /// Deterministic 64-bit hash of the standalone texture path when present.
    pub texture_path_hash: Option<u64>,
    /// Sanitized normalized UV rectangle `[u_min, v_min, u_max, v_max]`.
    pub uv_rect: [f32; 4],
    /// Normalized start timestamp `[0.0, 1.0)` inside the clip.
    pub start_norm: f32,
    /// Horizontal flip flag baked into this frame.
    pub flip_x: bool,
    /// Vertical flip flag baked into this frame.
    pub flip_y: bool,
    /// Optional pivot override `[x, y]`.
    pub pivot: Option<[f32; 2]>,
}

/// Compiled 2D transform curve bundle indexed identically to [`CompiledTransform2DChannels`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompiledTransform2DCurves {
    /// Five optional scalar curves in order: `[pos_x, pos_y, rot_rad, scale_x, scale_y]`.
    pub channels: [Option<CompiledFloatCurve>; 5],
}

/// Compiled RGBA sprite tint curve bundle (`[r, g, b, a]`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CompiledSpriteColorCurves {
    /// Four optional scalar curves in order: `[r, g, b, a]`.
    pub channels: [Option<CompiledFloatCurve>; 4],
}

/// Compiled normalized sync marker sorted ascending by `time_norm`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CompiledSyncMarker2D {
    /// Deterministic 64-bit hash of the marker name.
    pub marker_hash: u64,
    /// User-assigned numeric tag avoiding string heuristics.
    pub marker_tag: u32,
    /// Clamped normalized phase `[0.0, 1.0]`.
    pub time_norm: f32,
}

/// Compiled string-free runtime clip ready for O(log F) frame selection and weighted curve sampling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledSpriteClip2D {
    /// Persistent GUID matching the source [`SpriteClip2D`].
    pub guid: StableClipId,
    /// Codec declared on the source asset.
    pub codec_id: AnimationCodecId,
    /// Whether this clip loops cleanly across `1.0`.
    pub looping: bool,
    /// Precomputed total duration of the clip in seconds (`> 0.0`).
    pub total_duration_secs: f32,
    /// Compiled frames ordered by ascending `start_norm`.
    pub frames: Vec<CompiledSpriteFrame2D>,
    /// Side-table storing optional authoring texture paths outside the hot evaluation payload.
    pub frame_texture_paths: Vec<Option<String>>,
    /// Optional smooth 2D transform tracks.
    pub transform_curves: CompiledTransform2DCurves,
    /// Optional smooth RGBA color tracks.
    pub color_curves: CompiledSpriteColorCurves,
    /// Custom scalar curves bound to controller [`CurveId`]s when available.
    pub float_curves: Vec<CompiledFloatCurve>,
    /// Sync markers sorted ascending by `time_norm`.
    pub sync_markers: Vec<CompiledSyncMarker2D>,
    /// Clip-local point events sorted ascending by `time_norm`.
    pub events: Vec<CompiledAnimEvent>,
    /// Clip-local windowed events sorted ascending by `start_norm`.
    pub event_windows: Vec<CompiledAnimEventWindow>,
}

impl CompiledSpriteClip2D {
    /// Compiles `asset` resolving event and curve IDs against `controller` without panicking.
    #[must_use]
    pub fn compile(
        asset: &SpriteClip2D,
        controller: &CompiledAnimatorController,
    ) -> (Self, Vec<CompileDiagnostic>) {
        compile_clip_inner(asset, Some(controller))
    }

    /// Compiles `asset` standalone without an external controller, deriving deterministic local IDs.
    #[must_use]
    pub fn compile_standalone(asset: &SpriteClip2D) -> (Self, Vec<CompileDiagnostic>) {
        compile_clip_inner(asset, None)
    }

    /// Returns the authored texture path for `frame_idx`, if one was provided on disk.
    #[must_use]
    pub fn frame_texture_path(&self, frame_idx: usize) -> Option<&str> {
        self.frame_texture_paths.get(frame_idx)?.as_deref()
    }

    /// Resolves the `winner-takes-all` frame index in $O(\log F)$ for `normalized_time`.
    #[must_use]
    pub fn resolve_frame_index(&self, normalized_time: f32) -> Option<usize> {
        if self.frames.is_empty() {
            return None;
        }
        let t = if normalized_time.is_finite() {
            // Preserve exact `1.0` as the completed end-of-clip frame even when the clip
            // asset itself is marked `looping`, since non-looping states clamp to `1.0`.
            if self.looping && normalized_time != 1.0 {
                normalized_time.rem_euclid(1.0)
            } else {
                normalized_time.clamp(0.0, 0.999_999)
            }
        } else {
            0.0
        };
        let next = self.frames.partition_point(|f| f.start_norm <= t);
        Some(next.saturating_sub(1).min(self.frames.len() - 1))
    }

    /// Sweeps clip-local point events and event windows using [`ae_animator::sweep_events_and_windows`].
    pub fn sweep_events(
        &self,
        prev_norm: f32,
        delta_norm: f32,
        is_first_tick: bool,
        open_windows: &mut Vec<bool>,
        out_events: &mut Vec<EventDispatch>,
    ) {
        sweep_events_and_windows(
            &EventSweepSpec {
                events: &self.events,
                windows: &self.event_windows,
                prev_norm,
                delta_norm,
                looping: self.looping,
                is_first_tick,
            },
            open_windows,
            out_events,
        );
    }
}

/// Dense runtime slot library mapping `ClipSlotId(u32)` directly to compiled 2D clips.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SpriteClipLibrary {
    slots: Vec<Option<CompiledSpriteClip2D>>,
}

impl SpriteClipLibrary {
    /// Builds an empty library sized for `slot_count` controller clip slots.
    #[must_use]
    pub fn with_slot_count(slot_count: usize) -> Self {
        Self {
            slots: vec![None; slot_count],
        }
    }

    /// Binds and compiles all `clips` matching `controller.clip_guid_map` entries in `O(K log K)`.
    #[must_use]
    pub fn from_controller(
        controller: &CompiledAnimatorController,
        clips: &[SpriteClip2D],
    ) -> (Self, Vec<CompileDiagnostic>) {
        let mut slots = vec![None; controller.clip_guid_map.len()];
        let mut diags = Vec::new();
        for clip in clips {
            let (compiled, clip_diags) = CompiledSpriteClip2D::compile(clip, controller);
            diags.extend(clip_diags);
            if let Ok(map_idx) = controller
                .clip_guid_map
                .binary_search_by_key(&clip.guid, |(g, _)| *g)
            {
                let slot_id = controller.clip_guid_map[map_idx].1;
                if let Some(slot_idx) = slot_id.index() {
                    if slot_idx >= slots.len() {
                        slots.resize(slot_idx + 1, None);
                    }
                    slots[slot_idx] = Some(compiled);
                }
            }
        }
        (Self { slots }, diags)
    }

    /// Assigns or replaces the compiled clip bound to `slot_id`.
    pub fn insert_slot(&mut self, slot_id: ClipSlotId, clip: CompiledSpriteClip2D) {
        let Some(idx) = slot_id.index() else {
            return;
        };
        if idx >= self.slots.len() {
            self.slots.resize(idx + 1, None);
        }
        self.slots[idx] = Some(clip);
    }

    /// Returns the compiled 2D clip bound to `slot_id` in O(1) without string hashing.
    #[must_use]
    pub fn get(&self, slot_id: ClipSlotId) -> Option<&CompiledSpriteClip2D> {
        let idx = slot_id.index()?;
        self.slots.get(idx)?.as_ref()
    }

    /// Returns total slot capacity in this library.
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    /// Returns `true` when the library has zero allocated slots.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }
}

fn compile_clip_inner(
    asset: &SpriteClip2D,
    controller: Option<&CompiledAnimatorController>,
) -> (CompiledSpriteClip2D, Vec<CompileDiagnostic>) {
    let mut diags = Vec::new();
    if asset.format_version > SPRITE_CLIP_2D_FORMAT_VERSION {
        diags.push(CompileDiagnostic::error(
            DiagnosticCode::UnsupportedFormatVersion,
            DiagnosticLocation::default(),
            format!(
                "SpriteClip2D '{}' format_version {} exceeds max {}",
                asset.name, asset.format_version, SPRITE_CLIP_2D_FORMAT_VERSION
            ),
        ));
    }

    let safe_fps = if asset.default_fps.is_finite() && asset.default_fps > 0.0 {
        asset.default_fps.clamp(MIN_FPS, MAX_FPS)
    } else {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::NonFiniteNumericValue,
            DiagnosticLocation::default(),
            "SpriteClip2D default_fps invalid; clamped to fallback",
        ));
        FALLBACK_FPS
    };
    let default_frame_secs = (1.0 / safe_fps).max(MIN_FRAME_SECS);

    let (frames, frame_texture_paths, total_duration_secs) =
        compile_frames(asset, default_frame_secs, &mut diags);

    let transform_curves = compile_transform_curves(&asset.transform_curves, &mut diags);
    let color_curves = compile_color_curves(&asset.color_curves, &mut diags);
    let float_curves = compile_custom_curves(&asset.float_curves, controller, &mut diags);

    let mut sync_markers = Vec::with_capacity(asset.sync_markers.len());
    for marker in &asset.sync_markers {
        let t = if marker.time_norm.is_finite() {
            marker.time_norm.clamp(0.0, 1.0)
        } else {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::NonFiniteNumericValue,
                DiagnosticLocation::default(),
                "SyncMarker time_norm non-finite; clamped to 0.0",
            ));
            0.0
        };
        sync_markers.push(CompiledSyncMarker2D {
            marker_hash: stable_guid_from_bytes(marker.name.as_bytes()),
            marker_tag: marker.marker_tag,
            time_norm: t,
        });
    }
    sync_markers.sort_by(|a, b| a.time_norm.total_cmp(&b.time_norm));

    let (events, event_windows) = compile_clip_events(asset, controller, &mut diags);

    let compiled = CompiledSpriteClip2D {
        guid: asset.guid,
        codec_id: asset.codec_id,
        looping: asset.looping,
        total_duration_secs,
        frames,
        frame_texture_paths,
        transform_curves,
        color_curves,
        float_curves,
        sync_markers,
        events,
        event_windows,
    };
    (compiled, diags)
}

fn compile_frames(
    asset: &SpriteClip2D,
    default_frame_secs: f32,
    diags: &mut Vec<CompileDiagnostic>,
) -> (Vec<CompiledSpriteFrame2D>, Vec<Option<String>>, f32) {
    let mut durations = Vec::with_capacity(asset.frames.len());
    let mut total_secs = 0.0f32;
    for frame in &asset.frames {
        let dur = match frame.duration_secs {
            Some(d) if d.is_finite() && d > 0.0 => d.max(MIN_FRAME_SECS),
            Some(_) => {
                diags.push(CompileDiagnostic::warning(
                    DiagnosticCode::NonFiniteNumericValue,
                    DiagnosticLocation::default(),
                    "SpriteFrame2D duration_secs non-finite/non-positive; using default FPS",
                ));
                default_frame_secs
            }
            None => default_frame_secs,
        };
        durations.push(dur);
        total_secs += dur;
    }
    if total_secs <= 0.0 {
        total_secs = default_frame_secs;
    }

    let mut frames = Vec::with_capacity(asset.frames.len());
    let mut paths = Vec::with_capacity(asset.frames.len());
    let mut accum_secs = 0.0f32;
    for (frame, dur) in asset.frames.iter().zip(durations.iter().copied()) {
        let start_norm = (accum_secs / total_secs).clamp(0.0, 1.0);
        accum_secs += dur;
        let uv = sanitize_uv_rect(frame.uv_rect, diags);
        let pivot = frame.pivot.map(|[x, y]| {
            [
                if x.is_finite() { x } else { 0.5 },
                if y.is_finite() { y } else { 0.5 },
            ]
        });
        let path_hash = frame
            .texture_path
            .as_deref()
            .filter(|p| !p.is_empty())
            .map(|p| stable_guid_from_bytes(p.as_bytes()));
        frames.push(CompiledSpriteFrame2D {
            texture_guid: frame.texture_guid,
            texture_path_hash: path_hash,
            uv_rect: uv,
            start_norm,
            flip_x: frame.flip_x,
            flip_y: frame.flip_y,
            pivot,
        });
        paths.push(frame.texture_path.clone());
    }

    (frames, paths, total_secs)
}

fn sanitize_uv_rect(raw: [f32; 4], diags: &mut Vec<CompileDiagnostic>) -> [f32; 4] {
    if raw.iter().all(|v| v.is_finite()) {
        raw
    } else {
        diags.push(CompileDiagnostic::warning(
            DiagnosticCode::NonFiniteNumericValue,
            DiagnosticLocation::default(),
            "SpriteFrame2D uv_rect contained non-finite coordinate; reset to [0,0,1,1]",
        ));
        [0.0, 0.0, 1.0, 1.0]
    }
}

fn compile_optional_curve(
    keys: Option<&Vec<FloatCurveKey>>,
    curve_id: CurveId,
    diags: &mut Vec<CompileDiagnostic>,
) -> Option<CompiledFloatCurve> {
    let raw_keys = keys?;
    if raw_keys.is_empty() {
        return None;
    }
    let mut clean_keys = Vec::with_capacity(raw_keys.len());
    for k in raw_keys {
        let safe_t = if k.time_norm.is_finite() {
            k.time_norm.clamp(0.0, 1.0)
        } else {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::NonFiniteNumericValue,
                DiagnosticLocation::default(),
                "SpriteClip2D curve key time_norm non-finite; clamped",
            ));
            0.0
        };
        let safe_v = if k.value.is_finite() { k.value } else { 0.0 };
        clean_keys.push(FloatCurveKey {
            time_norm: safe_t,
            value: safe_v,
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
            tangent_mode: k.tangent_mode,
        });
    }
    clean_keys.sort_by(|a, b| a.time_norm.total_cmp(&b.time_norm));
    Some(CompiledFloatCurve {
        curve_id,
        keys: clean_keys,
    })
}

fn compile_transform_curves(
    src: &Transform2DCurves,
    diags: &mut Vec<CompileDiagnostic>,
) -> CompiledTransform2DCurves {
    let tracks = [
        src.position_x.as_ref(),
        src.position_y.as_ref(),
        src.rotation_rad.as_ref(),
        src.scale_x.as_ref(),
        src.scale_y.as_ref(),
    ];
    let mut channels: [Option<CompiledFloatCurve>; 5] = Default::default();
    for (idx, track) in tracks.into_iter().enumerate() {
        channels[idx] = compile_optional_curve(track, CurveId(idx as u32), diags);
    }
    CompiledTransform2DCurves { channels }
}

fn compile_color_curves(
    src: &SpriteColorCurves,
    diags: &mut Vec<CompileDiagnostic>,
) -> CompiledSpriteColorCurves {
    let tracks = [
        src.r.as_ref(),
        src.g.as_ref(),
        src.b.as_ref(),
        src.a.as_ref(),
    ];
    let mut channels: [Option<CompiledFloatCurve>; 4] = Default::default();
    for (idx, track) in tracks.into_iter().enumerate() {
        channels[idx] = compile_optional_curve(track, CurveId(idx as u32), diags);
    }
    CompiledSpriteColorCurves { channels }
}

fn compile_custom_curves(
    raw: &[FloatCurveAsset],
    controller: Option<&CompiledAnimatorController>,
    diags: &mut Vec<CompileDiagnostic>,
) -> Vec<CompiledFloatCurve> {
    let mut out = Vec::with_capacity(raw.len());
    for (idx, c) in raw.iter().enumerate() {
        let curve_id = controller
            .and_then(|ctrl| resolve_curve_id(ctrl, c.guid, &c.name))
            .unwrap_or(CurveId(idx as u32));
        if let Some(compiled) = compile_optional_curve(Some(&c.keys), curve_id, diags) {
            out.push(compiled);
        }
    }
    out
}

fn resolve_curve_id(
    ctrl: &CompiledAnimatorController,
    guid: StableCurveId,
    name: &str,
) -> Option<CurveId> {
    ctrl.curve_guid_map
        .binary_search_by_key(&guid, |(g, _)| *g)
        .ok()
        .map(|i| ctrl.curve_guid_map[i].1)
        .or_else(|| ctrl.find_curve_by_name(name))
}

fn resolve_event_id(
    ctrl: Option<&CompiledAnimatorController>,
    guid: StableEventId,
    name: &str,
    fallback_idx: usize,
) -> EventId {
    ctrl.and_then(|c| {
        c.event_guid_map
            .binary_search_by_key(&guid, |(g, _)| *g)
            .ok()
            .map(|i| c.event_guid_map[i].1)
            .or_else(|| c.find_event_by_name(name))
    })
    .unwrap_or(EventId(fallback_idx as u32))
}

fn compile_clip_events(
    asset: &SpriteClip2D,
    controller: Option<&CompiledAnimatorController>,
    diags: &mut Vec<CompileDiagnostic>,
) -> (Vec<CompiledAnimEvent>, Vec<CompiledAnimEventWindow>) {
    let mut events = Vec::with_capacity(asset.events.len());
    for (idx, ev) in asset.events.iter().enumerate() {
        let t = if ev.normalized_time.is_finite() {
            ev.normalized_time.clamp(0.0, 1.0)
        } else {
            diags.push(CompileDiagnostic::warning(
                DiagnosticCode::NonFiniteNumericValue,
                DiagnosticLocation::default(),
                "SpriteClip2D AnimEvent normalized_time non-finite; clamped",
            ));
            0.0
        };
        events.push(CompiledAnimEvent {
            event_id: resolve_event_id(controller, ev.guid, &ev.name, idx),
            normalized_time: t,
            float_val: if ev.float_val.is_finite() {
                ev.float_val
            } else {
                0.0
            },
            int_val: ev.int_val,
        });
    }
    events.sort_by(|a, b| a.normalized_time.total_cmp(&b.normalized_time));

    let mut windows = Vec::with_capacity(asset.event_windows.len());
    for (idx, w) in asset.event_windows.iter().enumerate() {
        let s = if w.start_norm.is_finite() {
            w.start_norm.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let e = if w.end_norm.is_finite() {
            w.end_norm.clamp(s, 1.0)
        } else {
            1.0
        };
        windows.push(CompiledAnimEventWindow {
            event_id: resolve_event_id(controller, w.guid, &w.name, asset.events.len() + idx),
            start_norm: s,
            end_norm: e,
            float_val: if w.float_val.is_finite() {
                w.float_val
            } else {
                0.0
            },
            int_val: w.int_val,
        });
    }
    windows.sort_by(|a, b| a.start_norm.total_cmp(&b.start_norm));
    (events, windows)
}
