// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Authorable `.aeanim2d` sprite clip asset schema supporting individual textures, atlas UV
//! rectangles, per-frame timings, flip flags, property curves, sync markers, and event windows.

use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimEventDef, AnimEventWindowDef, AnimationCodecId, FloatCurveAsset,
    FloatCurveKey, StableClipId,
};
use serde::{Deserialize, Serialize};

/// Canonical binary/JSON format version for `.aeanim2d` sprite clips.
pub const SPRITE_CLIP_2D_FORMAT_VERSION: u32 = ANIMATOR_FORMAT_VERSION;

/// Standard virtual asset filename extension for authored 2D sprite animation clips.
pub const SPRITE_CLIP_2D_EXTENSION: &str = "aeanim2d";

/// Single frame inside an authored [`SpriteClip2D`] supporting either an individual image asset or
/// an atlas UV sub-rectangle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteFrame2D {
    /// Optional VFS path to an individual texture image (e.g., `"Content/Sprites/run_01.png"`).
    pub texture_path: Option<String>,
    /// Optional 128-bit asset GUID referencing the texture asset in the cooked archive.
    pub texture_guid: Option<u128>,
    /// Normalized texture atlas bounding box `[u_min, v_min, u_max, v_max]`.
    pub uv_rect: [f32; 4],
    /// Optional per-frame duration override in seconds (`None` uses `1.0 / clip.default_fps`).
    pub duration_secs: Option<f32>,
    /// Horizontal flip toggle specific to this frame.
    pub flip_x: bool,
    /// Vertical flip toggle specific to this frame.
    pub flip_y: bool,
    /// Optional sprite pivot override `[x, y]` in normalized quad space.
    pub pivot: Option<[f32; 2]>,
}

impl Default for SpriteFrame2D {
    fn default() -> Self {
        Self {
            texture_path: None,
            texture_guid: None,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            duration_secs: None,
            flip_x: false,
            flip_y: false,
            pivot: None,
        }
    }
}

impl SpriteFrame2D {
    /// Creates an atlas-sliced frame with full-default timing, pivot, and flip flags.
    #[must_use]
    pub fn from_uv_rect(uv_rect: [f32; 4]) -> Self {
        Self {
            uv_rect,
            ..Default::default()
        }
    }

    /// Creates a standalone image frame referencing an individual `.png` asset.
    #[must_use]
    pub fn from_texture_path(path: impl Into<String>, texture_guid: Option<u128>) -> Self {
        Self {
            texture_path: Some(path.into()),
            texture_guid,
            ..Default::default()
        }
    }
}

/// Optional normalized-time `[0.0, 1.0]` property curves modulating a sprite's 2D transform.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Transform2DCurves {
    /// Local X translation curve keys.
    pub position_x: Option<Vec<FloatCurveKey>>,
    /// Local Y translation curve keys.
    pub position_y: Option<Vec<FloatCurveKey>>,
    /// Planar Z-axis rotation curve keys in radians.
    pub rotation_rad: Option<Vec<FloatCurveKey>>,
    /// Local horizontal scale multiplier curve keys.
    pub scale_x: Option<Vec<FloatCurveKey>>,
    /// Local vertical scale multiplier curve keys.
    pub scale_y: Option<Vec<FloatCurveKey>>,
}

/// Optional normalized-time `[0.0, 1.0]` RGBA color modulation curves targeting `SpriteRenderer::tint`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SpriteColorCurves {
    /// Red channel curve `[0.0, 1.0+]`.
    pub r: Option<Vec<FloatCurveKey>>,
    /// Green channel curve `[0.0, 1.0+]`.
    pub g: Option<Vec<FloatCurveKey>>,
    /// Blue channel curve `[0.0, 1.0+]`.
    pub b: Option<Vec<FloatCurveKey>>,
    /// Opacity / alpha channel curve `[0.0, 1.0]`.
    pub a: Option<Vec<FloatCurveKey>>,
}

/// Named phase synchronization marker positioned at normalized clip timestamp `[0.0, 1.0]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SyncMarker2D {
    /// Human-readable marker label (hashed into `u64` during compilation).
    pub name: String,
    /// Normalized timestamp `[0.0, 1.0]` inside the clip.
    pub time_norm: f32,
    /// Optional numeric phase/contact tag (`0` = left, `1` = right, etc.) avoiding string checks.
    pub marker_tag: u32,
}

/// Authorable `.aeanim2d` sprite clip asset compiled cleanly into [`super::CompiledSpriteClip2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SpriteClip2D {
    /// Schema format version protecting deserialization against unsupported future layouts.
    pub format_version: u32,
    /// Keyframe storage codec tag matching `ae_animator::AnimationCodecId`.
    pub codec_id: AnimationCodecId,
    /// Persistent GUID linking this 2D clip to controller `ClipSlotAsset::guid` entries.
    pub guid: StableClipId,
    /// Authoring name displayed in editor panels and diagnostics.
    pub name: String,
    /// Fallback frame rate (FPS) used when frames omit explicit `duration_secs`.
    pub default_fps: f32,
    /// Whether playback wraps continuously across normalized phase `1.0`.
    pub looping: bool,
    /// Ordered sequence of sprite frames (`winner-takes-all` visual evaluation).
    pub frames: Vec<SpriteFrame2D>,
    /// Optional 2D transform property tracks blended smoothly across weighted clips.
    pub transform_curves: Transform2DCurves,
    /// Optional RGBA sprite tint curves blended smoothly across weighted clips.
    pub color_curves: SpriteColorCurves,
    /// Custom named scalar curves driving gameplay shaders, VFX, or material uniforms.
    pub float_curves: Vec<FloatCurveAsset>,
    /// Ordered/unordered sync markers converted to sorted runtime timestamps on compilation.
    pub sync_markers: Vec<SyncMarker2D>,
    /// Point animation events fired along this clip's timeline.
    pub events: Vec<AnimEventDef>,
    /// Windowed animation event intervals automatically paired with `WindowStart`/`WindowEnd`.
    pub event_windows: Vec<AnimEventWindowDef>,
}

impl Default for SpriteClip2D {
    fn default() -> Self {
        Self {
            format_version: SPRITE_CLIP_2D_FORMAT_VERSION,
            codec_id: AnimationCodecId::UncompressedF32,
            guid: StableClipId(0),
            name: String::new(),
            default_fps: 12.0,
            looping: true,
            frames: Vec::new(),
            transform_curves: Transform2DCurves::default(),
            color_curves: SpriteColorCurves::default(),
            float_curves: Vec::new(),
            sync_markers: Vec::new(),
            events: Vec::new(),
            event_windows: Vec::new(),
        }
    }
}

impl SpriteClip2D {
    /// Builds a uniform grid-sliced [`SpriteClip2D`] across a sprite sheet texture.
    #[must_use]
    pub fn from_grid(
        guid: StableClipId,
        name: impl Into<String>,
        columns: usize,
        rows: usize,
        total_frames: usize,
        fps: f32,
        looping: bool,
    ) -> Self {
        let cols = columns.max(1);
        let rws = rows.max(1);
        let count = cols.saturating_mul(rws).min(total_frames.max(1));
        let tile_w = 1.0 / cols as f32;
        let tile_h = 1.0 / rws as f32;

        let mut frames = Vec::with_capacity(count);
        for idx in 0..count {
            let col = idx % cols;
            let row = idx / cols;
            let u_min = col as f32 * tile_w;
            let v_min = row as f32 * tile_h;
            frames.push(SpriteFrame2D::from_uv_rect([
                u_min,
                v_min,
                u_min + tile_w,
                v_min + tile_h,
            ]));
        }

        Self {
            guid,
            name: name.into(),
            default_fps: fps,
            looping,
            frames,
            ..Default::default()
        }
    }
}
