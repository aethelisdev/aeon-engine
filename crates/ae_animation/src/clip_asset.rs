// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeanim` 3D skeletal animation clip asset model, validation diagnostics,
//! and CRC32-checked binary / JSON codecs.
//!
//! Includes `format_version` and [`AnimationCodecId`] from day one so future quantized codecs
//! can be added without breaking existing authored or imported assets.

use crate::clip::{
    AnimationClip, Channel, Interpolation, Keyframe, RotationTrack, TargetProperty, VectorTrack,
};
use crate::skeleton::Skeleton;
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimEventDef, AnimEventWindowDef, AnimationCodecId, FloatCurveAsset,
    RootMotionMode, StableClipId, WarpWindowAsset,
};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Standard virtual asset extension for compiled/authored 3D animation clips.
pub const CLIP_ASSET_EXTENSION: &str = "aeanim";

/// Active binary and JSON schema version supported by [`AnimationClipAsset`].
pub const CLIP_ASSET_FORMAT_VERSION: u32 = ANIMATOR_FORMAT_VERSION;

/// 8-byte binary magic prefix identifying checksummed `.aeanim` files.
pub const CLIP_ASSET_MAGIC: [u8; 8] = *b"AEANIM01";

const BINARY_HEADER_BYTES: usize = 16;

/// Reference pose basis used when storing an additive delta animation clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum AdditiveReference {
    /// Standard full-pose override clip (not additive).
    #[default]
    None,
    /// Delta encoded relative to the target [`Skeleton`] rest/bind pose.
    BindPose,
    /// Delta encoded relative to frame `0` of this same clip.
    FirstFrame,
    /// Delta encoded relative to a sampled frame from an external base clip (e.g. idle frame 0).
    ClipFrame {
        /// External base clip GUID.
        reference_clip_guid: StableClipId,
        /// Timestamp in seconds sampled on `reference_clip_guid`.
        time_secs: f32,
    },
}

/// Root-motion extraction axes and explicit root joint index stored inside an [`AnimationClipAsset`].
///
/// Axes marked `bake_* = true` stay baked inside the joint keyframes; axes marked `false` are
/// extracted into [`RootMotionTrack`] and pinned on the visual skeleton joint to prevent double movement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct RootMotionClipConfig {
    /// Per-axis bake vs. extract flags matching [`ae_animator::RootMotionMode`].
    pub mode: RootMotionMode,
    /// Topologically sorted index of the root joint (`0` by default; no string heuristics).
    pub root_joint_index: usize,
}

/// Extracted continuous root translation and rotation deltas sampled alongside playback when axes
/// are configured as un-baked (`bake_* = false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct RootMotionTrack {
    /// Cumulative root translation delta relative to clip time `0.0` (only extracted axes non-zero).
    pub translation: VectorTrack,
    /// Cumulative root orientation delta relative to clip time `0.0` (only extracted Y-yaw when enabled).
    pub rotation: RotationTrack,
}

/// Named phase synchronization marker positioned at normalized clip timestamp `[0.0, 1.0]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncMarker3D {
    /// Human-readable marker label.
    pub name: String,
    /// Normalized timestamp in `[0.0, 1.0]`.
    pub time_norm: f32,
    /// Numeric foot/phase contact tag (`0 = left`, `1 = right`, etc.).
    pub marker_tag: u32,
}

/// Scalar blend-shape / morph-target animation curve inside an [`AnimationClipAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct MorphWeightTrack {
    /// Target morph index matching mesh blend shapes.
    pub target_index: usize,
    /// Authoring name of the morph target channel.
    pub name: String,
    /// Ordered weight keyframes (typically `[0.0, 1.0]`).
    pub keyframes: Vec<Keyframe<f32>>,
    /// Segment interpolation rule leaving each keyframe.
    pub interpolation: Interpolation,
}

impl MorphWeightTrack {
    /// Evaluates morph weight deterministically at `time` in seconds without allocating.
    ///
    /// Returns `0.0` when empty and guards against non-finite inputs or near-zero key intervals.
    #[must_use]
    pub fn sample(&self, time: f32) -> f32 {
        let mut scratch_cursor = 0u32;
        self.sample_with_cursor(time, &mut scratch_cursor)
    }

    /// Evaluates morph weight at `time` in seconds using an $O(1)$ `cursor` hint cache.
    ///
    /// Produces bit-identical results to [`Self::sample`] regardless of incoming `cursor`.
    #[must_use]
    pub fn sample_with_cursor(&self, time: f32, cursor: &mut u32) -> f32 {
        if self.keyframes.is_empty() || !time.is_finite() {
            return 0.0;
        }
        if self.keyframes.len() == 1 || time <= self.keyframes[0].time {
            *cursor = 0;
            return sanitize_scalar(self.keyframes[0].value);
        }
        let last = self.keyframes.len() - 1;
        if time >= self.keyframes[last].time {
            *cursor = last.saturating_sub(1) as u32;
            return sanitize_scalar(self.keyframes[last].value);
        }
        let idx = crate::clip::find_keyframe_interval_with_cursor(&self.keyframes, cursor, time);
        let k0 = &self.keyframes[idx];
        let k1 = &self.keyframes[idx + 1];
        let v0 = sanitize_scalar(k0.value);
        let v1 = sanitize_scalar(k1.value);
        let dt = k1.time - k0.time;
        if dt <= 1e-6 {
            return v0;
        }
        let u = ((time - k0.time) / dt).clamp(0.0, 1.0);
        match self.interpolation {
            Interpolation::Step => v0,
            Interpolation::Linear | Interpolation::CubicSpline => v0 + (v1 - v0) * u,
        }
    }
}

/// Consolidated TRS keyframe tracks bound to a single skeleton joint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JointTransformTracks {
    /// Target joint index within the owning [`Skeleton::joints`] array.
    pub joint_index: usize,
    /// Authored joint name retained for retargeting diagnostics and binding verification.
    pub joint_name: String,
    /// Optional local translation track.
    pub translation: Option<VectorTrack>,
    /// Optional local quaternion rotation track.
    pub rotation: Option<RotationTrack>,
    /// Optional local non-uniform scale track.
    pub scale: Option<VectorTrack>,
}

impl JointTransformTracks {
    /// Creates an empty track bundle for `joint_index`.
    #[must_use]
    pub fn new(joint_index: usize, joint_name: impl Into<String>) -> Self {
        Self {
            joint_index,
            joint_name: joint_name.into(),
            translation: None,
            rotation: None,
            scale: None,
        }
    }
}

/// Complete versioned `.aeanim` 3D skeletal, morph-target, event, curve, and root-motion clip asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimationClipAsset {
    /// Binary/JSON schema format version (`CLIP_ASSET_FORMAT_VERSION`).
    pub format_version: u32,
    /// Track compression codec identifier (`UncompressedF32`, `ConstantStripped`, reserved `Quantized48Bit`).
    pub codec_id: AnimationCodecId,
    /// Persistent clip GUID matched against animator clip slots and overrides.
    pub guid: StableClipId,
    /// Display and asset clip name.
    pub name: String,
    /// Clip length in seconds (`>= 0.0`).
    pub duration_secs: f32,
    /// Source sample rate hint in Hz (`30.0` default when unauthored).
    pub sample_rate_hz: f32,
    /// True when  playback wraps across `duration_secs`.
    pub looping: bool,
    /// Axis-level root motion baking configuration and explicit root joint index.
    pub root_motion: RootMotionClipConfig,
    /// Optional extracted continuous root-motion deltas matching un-baked axes in [`Self::root_motion`].
    pub root_motion_track: Option<RootMotionTrack>,
    /// Reference basis used when encoding additive clips (`None`, `BindPose`, `FirstFrame`, `ClipFrame`).
    pub additive_reference: AdditiveReference,
    /// Joint TRS keyframe tracks ordered deterministically by `joint_index`.
    pub joint_tracks: Vec<JointTransformTracks>,
    /// Blend-shape weight tracks ordered by `target_index`.
    pub morph_tracks: Vec<MorphWeightTrack>,
    /// Custom normalized scalar curves (`FloatCurveAsset`).
    pub float_curves: Vec<FloatCurveAsset>,
    /// Point animation events fired along clip playback.
    pub events: Vec<AnimEventDef>,
    /// Windowed animation events (`WindowStart` / `WindowTick` / guaranteed `WindowEnd`).
    pub event_windows: Vec<AnimEventWindowDef>,
    /// Motion warping time intervals attached to this clip.
    pub warp_windows: Vec<WarpWindowAsset>,
    /// Normalized locomotion phase sync markers.
    pub sync_markers: Vec<SyncMarker3D>,
}

impl Default for AnimationClipAsset {
    fn default() -> Self {
        Self {
            format_version: CLIP_ASSET_FORMAT_VERSION,
            codec_id: AnimationCodecId::UncompressedF32,
            guid: StableClipId::INVALID,
            name: String::new(),
            duration_secs: 0.0,
            sample_rate_hz: 30.0,
            looping: false,
            root_motion: RootMotionClipConfig::default(),
            root_motion_track: None,
            additive_reference: AdditiveReference::None,
            joint_tracks: Vec::new(),
            morph_tracks: Vec::new(),
            float_curves: Vec::new(),
            events: Vec::new(),
            event_windows: Vec::new(),
            warp_windows: Vec::new(),
            sync_markers: Vec::new(),
        }
    }
}

impl AnimationClipAsset {
    /// Constructs a blank [`AnimationClipAsset`] with sanitized non-negative duration.
    #[must_use]
    pub fn new(guid: StableClipId, name: impl Into<String>, duration_secs: f32) -> Self {
        let clean_dur = if duration_secs.is_finite() {
            duration_secs.max(0.0)
        } else {
            0.0
        };
        Self {
            guid,
            name: name.into(),
            duration_secs: clean_dur,
            ..Default::default()
        }
    }

    /// Converts an [`AnimationClip`] into an uncompressed [`AnimationClipAsset`], optionally
    /// enriching joint names from `skeleton`.
    #[must_use]
    pub fn from_legacy_clip(
        clip: &AnimationClip,
        skeleton: Option<&Skeleton>,
        guid: StableClipId,
    ) -> Self {
        let mut by_joint: BTreeMap<usize, JointTransformTracks> = BTreeMap::new();
        for ch in &clip.channels {
            let entry = by_joint.entry(ch.joint_index).or_insert_with(|| {
                let joint_name = skeleton
                    .and_then(|s| s.joints.get(ch.joint_index))
                    .map_or_else(|| format!("Joint_{}", ch.joint_index), |j| j.name.clone());
                JointTransformTracks::new(ch.joint_index, joint_name)
            });
            match ch.target_property {
                TargetProperty::Translation => {
                    if let Some(ref vt) = ch.vector_track {
                        entry.translation = Some(vt.clone());
                    }
                }
                TargetProperty::Rotation => {
                    if let Some(ref rt) = ch.rotation_track {
                        entry.rotation = Some(rt.clone());
                    }
                }
                TargetProperty::Scale => {
                    if let Some(ref vt) = ch.vector_track {
                        entry.scale = Some(vt.clone());
                    }
                }
            }
        }
        let mut asset = Self::new(guid, clip.name.clone(), clip.duration);
        asset.joint_tracks = by_joint.into_values().collect();
        asset
    }

    /// Projects joint TRS channels onto legacy [`AnimationClip`] for `AnimationPlayer` playback.
    #[must_use]
    pub fn to_legacy_clip(&self) -> AnimationClip {
        let mut channels = Vec::with_capacity(self.joint_tracks.len().saturating_mul(3));
        for jt in &self.joint_tracks {
            if let Some(ref tr) = jt.translation {
                channels.push(Channel {
                    joint_index: jt.joint_index,
                    target_property: TargetProperty::Translation,
                    vector_track: Some(tr.clone()),
                    rotation_track: None,
                });
            }
            if let Some(ref rot) = jt.rotation {
                channels.push(Channel {
                    joint_index: jt.joint_index,
                    target_property: TargetProperty::Rotation,
                    vector_track: None,
                    rotation_track: Some(rot.clone()),
                });
            }
            if let Some(ref sc) = jt.scale {
                channels.push(Channel {
                    joint_index: jt.joint_index,
                    target_property: TargetProperty::Scale,
                    vector_track: Some(sc.clone()),
                    rotation_track: None,
                });
            }
        }
        AnimationClip {
            name: self.name.clone(),
            duration: self.duration_secs,
            channels,
        }
    }
}

/// Non-panicking validation diagnostic emitted by [`validate_clip_asset`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipDiagnostic {
    /// Machine-readable diagnostic code.
    pub code: ClipDiagnosticCode,
    /// Human-readable technical explanation.
    pub message: String,
}

/// Enumerated validation error categories checked by [`validate_clip_asset`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipDiagnosticCode {
    /// Serialized `format_version` exceeds [`CLIP_ASSET_FORMAT_VERSION`].
    UnsupportedFormatVersion,
    /// Clip duration or sample rate is non-finite or invalid.
    InvalidTiming,
    /// Keyframes contain non-finite coordinates or unsorted timestamps.
    MalformedTrack,
    /// An `AnimEventWindowDef` or `WarpWindowAsset` has `start_norm > end_norm` or out-of-range bounds.
    InvalidWindowBounds,
    /// Codec discriminant is reserved and has no runtime decoder in this version.
    UnsupportedCodec,
}

/// Validates structural invariants of `clip` without panicking.
///
/// Returns an empty vector when all channels, timings, and windows satisfy invariants.
#[must_use]
pub fn validate_clip_asset(clip: &AnimationClipAsset) -> Vec<ClipDiagnostic> {
    let mut diags = Vec::new();
    if clip.format_version == 0 || clip.format_version > CLIP_ASSET_FORMAT_VERSION {
        diags.push(ClipDiagnostic {
            code: ClipDiagnosticCode::UnsupportedFormatVersion,
            message: format!(
                "Unsupported clip format_version {} (supported 1..={})",
                clip.format_version, CLIP_ASSET_FORMAT_VERSION
            ),
        });
    }
    if clip.codec_id == AnimationCodecId::Quantized48Bit {
        diags.push(ClipDiagnostic {
            code: ClipDiagnosticCode::UnsupportedCodec,
            message: "Quantized48Bit codec hook is reserved and not decoded yet".to_owned(),
        });
    }
    if !clip.duration_secs.is_finite()
        || clip.duration_secs < 0.0
        || !clip.sample_rate_hz.is_finite()
    {
        diags.push(ClipDiagnostic {
            code: ClipDiagnosticCode::InvalidTiming,
            message: "Clip duration_secs and sample_rate_hz must be finite and non-negative"
                .to_owned(),
        });
    }
    validate_joint_tracks(&clip.joint_tracks, &mut diags);
    validate_windows(clip, &mut diags);
    diags
}

fn validate_joint_tracks(tracks: &[JointTransformTracks], diags: &mut Vec<ClipDiagnostic>) {
    for jt in tracks {
        if let Some(ref vt) = jt.translation {
            validate_vec3_keyframes(&vt.keyframes, &jt.joint_name, "translation", diags);
        }
        if let Some(ref rt) = jt.rotation {
            validate_quat_keyframes(&rt.keyframes, &jt.joint_name, diags);
        }
        if let Some(ref sc) = jt.scale {
            validate_vec3_keyframes(&sc.keyframes, &jt.joint_name, "scale", diags);
        }
    }
}

fn validate_vec3_keyframes(
    keys: &[Keyframe<Vec3>],
    joint_name: &str,
    channel: &str,
    diags: &mut Vec<ClipDiagnostic>,
) {
    let mut prev_t = f32::NEG_INFINITY;
    for kf in keys {
        if !kf.time.is_finite() || !kf.value.is_finite() || kf.time < prev_t {
            diags.push(ClipDiagnostic {
                code: ClipDiagnosticCode::MalformedTrack,
                message: format!(
                    "Malformed or unsorted {channel} keyframe on joint '{joint_name}'"
                ),
            });
            return;
        }
        prev_t = kf.time;
    }
}

fn validate_quat_keyframes(
    keys: &[Keyframe<Quat>],
    joint_name: &str,
    diags: &mut Vec<ClipDiagnostic>,
) {
    let mut prev_t = f32::NEG_INFINITY;
    for kf in keys {
        if !kf.time.is_finite()
            || !kf.value.is_finite()
            || kf.value.length_squared() <= 1e-12
            || kf.time < prev_t
        {
            diags.push(ClipDiagnostic {
                code: ClipDiagnosticCode::MalformedTrack,
                message: format!(
                    "Malformed, zero-length, or unsorted rotation keyframe on joint '{joint_name}'"
                ),
            });
            return;
        }
        prev_t = kf.time;
    }
}

fn validate_windows(clip: &AnimationClipAsset, diags: &mut Vec<ClipDiagnostic>) {
    for w in &clip.event_windows {
        if !w.start_norm.is_finite()
            || !w.end_norm.is_finite()
            || w.start_norm < 0.0
            || w.end_norm > 1.0
            || w.start_norm > w.end_norm
        {
            diags.push(ClipDiagnostic {
                code: ClipDiagnosticCode::InvalidWindowBounds,
                message: format!("Invalid event window bounds on '{}'", w.name),
            });
        }
    }
    for w in &clip.warp_windows {
        if !w.start_norm.is_finite()
            || !w.end_norm.is_finite()
            || w.start_norm < 0.0
            || w.end_norm > 1.0
            || w.start_norm > w.end_norm
        {
            diags.push(ClipDiagnostic {
                code: ClipDiagnosticCode::InvalidWindowBounds,
                message: format!("Invalid warp window bounds on '{}'", w.target_name),
            });
        }
    }
}

/// Serializes `clip` into a checksummed binary `.aeanim` buffer (`AEANIM01` + version + CRC32 + `postcard`).
///
/// # Errors
/// Returns an error if validation fails with an unsupported future version/codec or `postcard` fails.
pub fn encode_clip_asset_binary(clip: &AnimationClipAsset) -> Result<Vec<u8>, String> {
    if clip.format_version == 0 || clip.format_version > CLIP_ASSET_FORMAT_VERSION {
        return Err(format!(
            "Refusing to encode unsupported clip format_version {}",
            clip.format_version
        ));
    }
    if clip.codec_id == AnimationCodecId::Quantized48Bit {
        return Err("Quantized48Bit codec is reserved and not implemented yet".to_owned());
    }
    let payload = postcard::to_stdvec(clip).map_err(|e| format!("aeanim encode failed: {e}"))?;
    let crc = crc32fast::hash(&payload);
    let mut out = Vec::with_capacity(BINARY_HEADER_BYTES + payload.len());
    out.extend_from_slice(&CLIP_ASSET_MAGIC);
    out.extend_from_slice(&clip.format_version.to_le_bytes());
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

/// Decodes a binary `.aeanim` buffer, verifying magic, `format_version`, CRC32, and codec support.
///
/// # Errors
/// Returns an error string on truncated headers, magic mismatch, CRC32 corruption, unsupported
/// future `format_version`, reserved `Quantized48Bit` codec, or malformed `postcard` payloads.
pub fn decode_clip_asset_binary(bytes: &[u8]) -> Result<AnimationClipAsset, String> {
    if bytes.len() < BINARY_HEADER_BYTES {
        return Err(format!(
            "aeanim binary buffer too short ({} bytes < {BINARY_HEADER_BYTES})",
            bytes.len()
        ));
    }
    if bytes[..8] != CLIP_ASSET_MAGIC {
        return Err("Invalid aeanim magic header".to_owned());
    }
    let version = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if version == 0 || version > CLIP_ASSET_FORMAT_VERSION {
        return Err(format!(
            "Unsupported aeanim format_version {version} (supported 1..={CLIP_ASSET_FORMAT_VERSION})"
        ));
    }
    let expected_crc = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
    let payload = &bytes[BINARY_HEADER_BYTES..];
    let actual_crc = crc32fast::hash(payload);
    if actual_crc != expected_crc {
        return Err(format!(
            "aeanim CRC32 checksum mismatch (expected {expected_crc:#010x}, got {actual_crc:#010x})"
        ));
    }
    let clip: AnimationClipAsset =
        postcard::from_bytes(payload).map_err(|e| format!("aeanim postcard decode failed: {e}"))?;
    ensure_decoded_clip_supported(&clip)?;
    Ok(clip)
}

/// Serializes `clip` as formatted UTF-8 JSON for VCS-friendly inspection and authoring tools.
///
/// # Errors
/// Returns an error if JSON serialization fails.
pub fn encode_clip_asset_json(clip: &AnimationClipAsset) -> Result<String, String> {
    serde_json::to_string_pretty(clip).map_err(|e| format!("aeanim JSON encode failed: {e}"))
}

/// Auto-detects binary `AEANIM01` envelope vs. UTF-8 JSON and decodes cleanly with zero panics.
///
/// # Errors
/// Returns an error on malformed inputs, unsupported versions, reserved codecs, or CRC mismatches.
pub fn decode_clip_asset_auto(bytes: &[u8]) -> Result<AnimationClipAsset, String> {
    if bytes.starts_with(&CLIP_ASSET_MAGIC) {
        return decode_clip_asset_binary(bytes);
    }
    let clip: AnimationClipAsset =
        serde_json::from_slice(bytes).map_err(|e| format!("aeanim JSON decode failed: {e}"))?;
    ensure_decoded_clip_supported(&clip)?;
    Ok(clip)
}

fn ensure_decoded_clip_supported(clip: &AnimationClipAsset) -> Result<(), String> {
    if clip.format_version == 0 || clip.format_version > CLIP_ASSET_FORMAT_VERSION {
        return Err(format!(
            "Unsupported aeanim format_version {}",
            clip.format_version
        ));
    }
    if clip.codec_id == AnimationCodecId::Quantized48Bit {
        return Err("Quantized48Bit codec hook is reserved and cannot be decoded yet".to_owned());
    }
    Ok(())
}

#[inline]
fn sanitize_scalar(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}
