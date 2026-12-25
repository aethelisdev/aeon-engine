// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless `.aeuianim` timeline, keyframe curve, and persistent [`EntityGuid`] track editor
//! model for the 2D UI Designer.
//!
//! Reuses [`UiAnimClipAsset`], [`UiAnimTrack`], [`UiKeyframe`], [`UiEasing`], and
//! [`eval_easing`] directly from `ae_ui_reactive::animation` with zero duplicate schemas or
//! serializers.

use super::io::{read_text_file, write_text_file};
use ae_ecs::{Entity, World};
use ae_plugin_api::EntityGuid;
use ae_ui_core::reflection::UiWidgetRegistry;
use ae_ui_reactive::animation::{
    UiAnimClipAsset, UiAnimError, UiAnimPropertyTarget, UiAnimTrack, UiAnimValue, UiEasing,
    UiKeyframe, UiPlaybackWrapMode, apply_tracks_to_world, eval_easing,
};
use std::path::Path;

/// Minimum timestamp separation (seconds) below which an upsert updates the existing keyframe.
const KEY_TIME_EPSILON_SEC: f32 = 1e-4;

/// Default clip duration assigned to newly initialized timeline states.
pub const DEFAULT_ANIM_DURATION_SEC: f32 = 1.0;

/// Compact authoring presets mapped bijectively to [`UiEasing`] curves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiAnimCurvePreset {
    /// Constant rate interpolation (`y = t`).
    Linear,
    /// Discrete hold until the following keyframe (`Step`).
    Step,
    /// Quadratic ease-out.
    QuadOut,
    /// Cubic ease-out.
    #[default]
    CubicOut,
    /// Symmetric cubic ease-in-out.
    CubicInOut,
    /// Overshooting ease-out curve.
    BackOut,
    /// Standard CSS-style cubic bezier `(0.42, 0.0, 0.58, 1.0)`.
    CubicBezier,
}

impl UiAnimCurvePreset {
    /// Ordered preset sequence used for toolbar cycling and dropdown selectors.
    pub const ALL: [Self; 7] = [
        Self::Linear,
        Self::Step,
        Self::QuadOut,
        Self::CubicOut,
        Self::CubicInOut,
        Self::BackOut,
        Self::CubicBezier,
    ];

    /// Display caption for editor buttons and curve headers.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Step => "Step",
            Self::QuadOut => "QuadOut",
            Self::CubicOut => "CubicOut",
            Self::CubicInOut => "CubicInOut",
            Self::BackOut => "BackOut",
            Self::CubicBezier => "Bezier",
        }
    }

    /// Converts this preset into its runtime [`UiEasing`] curve.
    #[must_use]
    pub const fn to_easing(self) -> UiEasing {
        match self {
            Self::Linear => UiEasing::Linear,
            Self::Step => UiEasing::Step,
            Self::QuadOut => UiEasing::QuadOut,
            Self::CubicOut => UiEasing::CubicOut,
            Self::CubicInOut => UiEasing::CubicInOut,
            Self::BackOut => UiEasing::BackOut,
            Self::CubicBezier => UiEasing::CubicBezier {
                x1: 0.42,
                y1: 0.0,
                x2: 0.58,
                y2: 1.0,
            },
        }
    }

    /// Maps an arbitrary [`UiEasing`] to the closest authoring preset label.
    #[must_use]
    pub const fn from_easing(easing: UiEasing) -> Self {
        match easing {
            UiEasing::Linear => Self::Linear,
            UiEasing::Step => Self::Step,
            UiEasing::QuadOut | UiEasing::QuadIn | UiEasing::QuadInOut => Self::QuadOut,
            UiEasing::CubicOut | UiEasing::CubicIn => Self::CubicOut,
            UiEasing::CubicInOut => Self::CubicInOut,
            UiEasing::BackOut | UiEasing::BackInOut => Self::BackOut,
            UiEasing::CubicBezier { .. } => Self::CubicBezier,
        }
    }

    /// Returns the next curve preset in [`Self::ALL`] wrapping cleanly at the end.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Linear => Self::Step,
            Self::Step => Self::QuadOut,
            Self::QuadOut => Self::CubicOut,
            Self::CubicOut => Self::CubicInOut,
            Self::CubicInOut => Self::BackOut,
            Self::BackOut => Self::CubicBezier,
            Self::CubicBezier => Self::Linear,
        }
    }
}

/// Authoring target property presets bound to a track's persistent [`EntityGuid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiAnimTargetPreset {
    /// Element opacity (`UiElement::alpha`).
    #[default]
    ElementAlpha,
    /// Post-layout render translation (`UiRenderTransform::translation`).
    RenderTranslation,
    /// Post-layout render scale (`UiRenderTransform::scale`).
    RenderScale,
    /// Post-layout render rotation (`UiRenderTransform::rotation_deg`).
    RenderRotationDeg,
    /// Anchored offset (`UiElement::anchored_position`).
    ElementAnchoredPosition,
    /// Size delta (`UiElement::size_delta`).
    ElementSizeDelta,
    /// Arbitrary reflected widget property (`UiAnimPropertyTarget::WidgetProperty`).
    WidgetProperty,
}

impl UiAnimTargetPreset {
    /// Canonical list of built-in target channel presets.
    pub const ALL: [Self; 7] = [
        Self::ElementAlpha,
        Self::RenderTranslation,
        Self::RenderScale,
        Self::RenderRotationDeg,
        Self::ElementAnchoredPosition,
        Self::ElementSizeDelta,
        Self::WidgetProperty,
    ];

    /// Short display label used inside track rows.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ElementAlpha => "Alpha",
            Self::RenderTranslation => "Render Pos",
            Self::RenderScale => "Render Scale",
            Self::RenderRotationDeg => "Render Rot",
            Self::ElementAnchoredPosition => "Anchor Pos",
            Self::ElementSizeDelta => "Size Delta",
            Self::WidgetProperty => "Widget Prop",
        }
    }

    /// Default initial keyframe value matching this target channel's type.
    #[must_use]
    pub const fn default_value(self) -> UiAnimValue {
        match self {
            Self::ElementAlpha | Self::WidgetProperty => UiAnimValue::Float(1.0),
            Self::RenderTranslation | Self::ElementAnchoredPosition => {
                UiAnimValue::Vec2([0.0, 0.0])
            }
            Self::RenderScale => UiAnimValue::Vec2([1.0, 1.0]),
            Self::RenderRotationDeg => UiAnimValue::Float(0.0),
            Self::ElementSizeDelta => UiAnimValue::Vec2([160.0, 48.0]),
        }
    }

    /// Converts this preset into its runtime [`UiAnimPropertyTarget`].
    #[must_use]
    pub fn to_target(self) -> UiAnimPropertyTarget {
        match self {
            Self::ElementAlpha => UiAnimPropertyTarget::ElementAlpha,
            Self::RenderTranslation => UiAnimPropertyTarget::RenderTranslation,
            Self::RenderScale => UiAnimPropertyTarget::RenderScale,
            Self::RenderRotationDeg => UiAnimPropertyTarget::RenderRotationDeg,
            Self::ElementAnchoredPosition => UiAnimPropertyTarget::ElementAnchoredPosition,
            Self::ElementSizeDelta => UiAnimPropertyTarget::ElementSizeDelta,
            Self::WidgetProperty => UiAnimPropertyTarget::WidgetProperty {
                widget_type: String::new(),
                property_name: String::new(),
            },
        }
    }

    /// Converts this preset into a runtime [`UiAnimPropertyTarget`] using explicit widget metadata
    /// when `self` is [`Self::WidgetProperty`].
    #[must_use]
    pub fn to_target_with(self, widget_type: &str, property_name: &str) -> UiAnimPropertyTarget {
        if matches!(self, Self::WidgetProperty) {
            UiAnimPropertyTarget::WidgetProperty {
                widget_type: widget_type.trim().to_string(),
                property_name: property_name.trim().to_string(),
            }
        } else {
            self.to_target()
        }
    }

    /// Returns the next target channel preset in [`Self::ALL`], wrapping at the end.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::ElementAlpha => Self::RenderTranslation,
            Self::RenderTranslation => Self::RenderScale,
            Self::RenderScale => Self::RenderRotationDeg,
            Self::RenderRotationDeg => Self::ElementAnchoredPosition,
            Self::ElementAnchoredPosition => Self::ElementSizeDelta,
            Self::ElementSizeDelta => Self::WidgetProperty,
            Self::WidgetProperty => Self::ElementAlpha,
        }
    }
}

/// Formats a concise display label for any [`UiAnimPropertyTarget`].
#[must_use]
pub fn format_target_label(target: &UiAnimPropertyTarget) -> &'static str {
    match target {
        UiAnimPropertyTarget::ElementAlpha => "Alpha",
        UiAnimPropertyTarget::RenderTranslation => "Render Pos",
        UiAnimPropertyTarget::RenderScale => "Render Scale",
        UiAnimPropertyTarget::RenderRotationDeg => "Render Rot",
        UiAnimPropertyTarget::ElementAnchoredPosition => "Anchor Pos",
        UiAnimPropertyTarget::ElementSizeDelta => "Size Delta",
        UiAnimPropertyTarget::WidgetProperty { .. } => "Widget Prop",
    }
}

/// Reads the persistent [`EntityGuid`] component assigned to `entity`, if present.
#[must_use]
pub fn resolve_entity_guid(world: &World, entity: Entity) -> Option<EntityGuid> {
    world.get_copied::<EntityGuid>(entity).ok()
}

/// Returns the next [`UiPlaybackWrapMode`] (`Once -> Loop -> PingPong -> Once`).
#[must_use]
pub const fn next_wrap_mode(mode: UiPlaybackWrapMode) -> UiPlaybackWrapMode {
    match mode {
        UiPlaybackWrapMode::Once => UiPlaybackWrapMode::Loop,
        UiPlaybackWrapMode::Loop => UiPlaybackWrapMode::PingPong,
        UiPlaybackWrapMode::PingPong => UiPlaybackWrapMode::Once,
    }
}

/// Returns the `[x1, y1, x2, y2]` control handles when `easing` is [`UiEasing::CubicBezier`].
#[must_use]
pub const fn bezier_handles(easing: UiEasing) -> Option<[f32; 4]> {
    match easing {
        UiEasing::CubicBezier { x1, y1, x2, y2 } => Some([x1, y1, x2, y2]),
        UiEasing::Linear
        | UiEasing::Step
        | UiEasing::QuadIn
        | UiEasing::QuadOut
        | UiEasing::QuadInOut
        | UiEasing::CubicIn
        | UiEasing::CubicOut
        | UiEasing::CubicInOut
        | UiEasing::BackOut
        | UiEasing::BackInOut => None,
    }
}

/// Short display label for [`UiPlaybackWrapMode`].
#[must_use]
pub const fn wrap_mode_label(mode: UiPlaybackWrapMode) -> &'static str {
    match mode {
        UiPlaybackWrapMode::Once => "Once",
        UiPlaybackWrapMode::Loop => "Loop",
        UiPlaybackWrapMode::PingPong => "PingPong",
    }
}

/// Persistent editor session state backing the `.aeuianim` Timeline & Curve Editor.
#[derive(Debug, Clone)]
pub struct UiAnimEditorState {
    /// Active `.aeuianim` clip asset edited directly by Designer controls.
    pub clip: UiAnimClipAsset,
    /// Current scrub cursor position in seconds (`[0.0, clip.duration_sec]`).
    pub scrub_time_sec: f32,
    /// Whether preview playback advances `scrub_time_sec` on ticks.
    pub playing: bool,
    /// Ping-pong direction flag (`true` = stepping backward).
    ping_pong_reverse: bool,
    /// Currently selected track index inside [`Self::clip`].
    pub selected_track_idx: Option<usize>,
    /// Currently selected keyframe index inside the selected track.
    pub selected_key_idx: Option<usize>,
    /// Currently selected [`UiAnimEventMarker`](ae_ui_reactive::animation::UiAnimEventMarker) index.
    pub selected_event_idx: Option<usize>,
    /// Active target channel preset used when spawning a new track.
    pub next_target_preset: UiAnimTargetPreset,
    /// Zoom scale for the normalized easing curve viewport.
    pub curve_zoom: f32,
    /// Pan offset for the normalized easing curve viewport.
    pub curve_pan: [f32; 2],
    /// Whether the bottom `.aeuianim` timeline pane is visible in the UI Designer.
    pub show_panel: bool,
    /// Snapshot Undo/Redo stack over [`Self::clip`].
    pub history: super::SnapshotHistory<UiAnimClipAsset>,
}

impl Default for UiAnimEditorState {
    fn default() -> Self {
        Self {
            clip: UiAnimClipAsset::new("NewUiAnim", DEFAULT_ANIM_DURATION_SEC),
            scrub_time_sec: 0.0,
            playing: false,
            ping_pong_reverse: false,
            selected_track_idx: None,
            selected_key_idx: None,
            selected_event_idx: None,
            next_target_preset: UiAnimTargetPreset::ElementAlpha,
            curve_zoom: 1.0,
            curve_pan: [0.0, 0.0],
            show_panel: false,
            history: super::SnapshotHistory::default(),
        }
    }
}

impl UiAnimEditorState {
    /// Captures the current [`Self::clip`] onto the Undo stack.
    pub fn record_undo(&mut self) {
        self.history.record(self.clip.clone());
    }

    /// Reverts the most recent clip edit.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.history.undo(self.clip.clone()) else {
            return false;
        };
        self.clip = prev;
        self.scrub_time_sec = self
            .scrub_time_sec
            .clamp(0.0, self.clip.duration_sec.max(0.0));
        true
    }

    /// Reapplies the most recently undone clip edit.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.history.redo(self.clip.clone()) else {
            return false;
        };
        self.clip = next;
        self.scrub_time_sec = self
            .scrub_time_sec
            .clamp(0.0, self.clip.duration_sec.max(0.0));
        true
    }

    /// Updates clip duration, sanitizing non-finite or negative values to `0.0` and clamping
    /// [`Self::scrub_time_sec`].
    pub fn set_duration(&mut self, duration_sec: f32) {
        self.record_undo();
        self.clip.duration_sec = if duration_sec.is_finite() {
            duration_sec.max(0.0)
        } else {
            0.0
        };
        self.scrub_time_sec = self.scrub_time_sec.clamp(0.0, self.clip.duration_sec);
    }

    /// Moves [`Self::scrub_time_sec`] safely into `[0.0, clip.duration_sec]` and returns the clamped time.
    pub fn set_scrub_time(&mut self, time_sec: f32) -> f32 {
        let dur = self.clip.duration_sec.max(0.0);
        let safe = if time_sec.is_finite() { time_sec } else { 0.0 };
        self.scrub_time_sec = safe.clamp(0.0, dur);
        self.scrub_time_sec
    }

    /// Moves the scrub cursor using normalized progress `norm` in `[0.0, 1.0]`.
    pub fn scrub_normalized(&mut self, norm: f32) -> f32 {
        let u = if norm.is_finite() {
            norm.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.set_scrub_time(u * self.clip.duration_sec.max(0.0))
    }

    /// Toggles preview playback. Restarts from `0.0` when `Once` playback is already at the end.
    pub fn toggle_play(&mut self) {
        if !self.playing
            && self.clip.wrap_mode == UiPlaybackWrapMode::Once
            && self.scrub_time_sec >= self.clip.duration_sec.max(0.0)
            && self.clip.duration_sec > 1e-6
        {
            self.scrub_time_sec = 0.0;
        }
        self.playing = !self.playing;
    }

    /// Stops playback and rewinds the cursor to `0.0`.
    pub fn stop_and_rewind(&mut self) {
        self.playing = false;
        self.ping_pong_reverse = false;
        self.scrub_time_sec = 0.0;
    }

    /// Advances [`Self::scrub_time_sec`] by `dt_sec` while `playing == true` honoring wrap mode.
    pub fn step_preview(&mut self, dt_sec: f32) {
        if !self.playing || !dt_sec.is_finite() || dt_sec <= 0.0 {
            return;
        }
        let dur = self.clip.duration_sec.max(0.0);
        if dur <= 1e-6 {
            self.scrub_time_sec = 0.0;
            if self.clip.wrap_mode == UiPlaybackWrapMode::Once {
                self.playing = false;
            }
            return;
        }
        match self.clip.wrap_mode {
            UiPlaybackWrapMode::Once => {
                let next = (self.scrub_time_sec + dt_sec).min(dur);
                self.scrub_time_sec = next;
                if next >= dur {
                    self.playing = false;
                }
            }
            UiPlaybackWrapMode::Loop => {
                self.scrub_time_sec = (self.scrub_time_sec + dt_sec).rem_euclid(dur);
            }
            UiPlaybackWrapMode::PingPong => {
                let signed = if self.ping_pong_reverse {
                    -dt_sec
                } else {
                    dt_sec
                };
                let raw = self.scrub_time_sec + signed;
                if raw >= dur {
                    self.scrub_time_sec = (2.0 * dur - raw).clamp(0.0, dur);
                    self.ping_pong_reverse = true;
                } else if raw <= 0.0 {
                    self.scrub_time_sec = (-raw).clamp(0.0, dur);
                    self.ping_pong_reverse = false;
                } else {
                    self.scrub_time_sec = raw;
                }
            }
        }
    }

    /// Appends a new [`UiAnimTrack`] bound to persistent `target_guid` with an initial keyframe
    /// at `0.0s`, selects it, and returns its track index.
    pub fn add_track_for_entity(
        &mut self,
        target_guid: EntityGuid,
        preset: UiAnimTargetPreset,
    ) -> usize {
        let track = UiAnimTrack {
            target_guid,
            property: preset.to_target(),
            keyframes: vec![UiKeyframe {
                time_sec: 0.0,
                value: preset.default_value(),
                easing: UiEasing::CubicOut,
            }],
        };
        self.clip.tracks.push(track);
        let idx = self.clip.tracks.len() - 1;
        self.selected_track_idx = Some(idx);
        self.selected_key_idx = Some(0);
        idx
    }

    /// Rebinds an existing track to a new persistent [`EntityGuid`] without altering keyframes.
    pub fn bind_track_guid(&mut self, track_idx: usize, target_guid: EntityGuid) -> bool {
        let Some(track) = self.clip.tracks.get_mut(track_idx) else {
            return false;
        };
        track.target_guid = target_guid;
        true
    }

    /// Removes a track by index and adjusts selection cleanly.
    pub fn remove_track(&mut self, track_idx: usize) -> bool {
        self.record_undo();
        if track_idx >= self.clip.tracks.len() {
            return false;
        }
        self.clip.tracks.remove(track_idx);
        if self.clip.tracks.is_empty() {
            self.selected_track_idx = None;
            self.selected_key_idx = None;
        } else {
            let next = track_idx.min(self.clip.tracks.len() - 1);
            self.selected_track_idx = Some(next);
            self.selected_key_idx = (!self.clip.tracks[next].keyframes.is_empty()).then_some(0);
        }
        true
    }

    /// Inserts or updates a keyframe on `track_idx`, preserving ascending timestamp order.
    ///
    /// Rejects non-finite/negative timestamps or non-finite values by returning `None`.
    pub fn upsert_keyframe(
        &mut self,
        track_idx: usize,
        time_sec: f32,
        value: UiAnimValue,
        easing: UiEasing,
    ) -> Option<usize> {
        if !time_sec.is_finite() || time_sec < 0.0 || !value.is_finite_valid() {
            return None;
        }
        let clamped_time = time_sec.min(self.clip.duration_sec.max(time_sec));
        if track_idx >= self.clip.tracks.len() {
            return None;
        }
        self.record_undo();
        let track = self.clip.tracks.get_mut(track_idx)?;
        if let Some(existing_idx) = track
            .keyframes
            .iter()
            .position(|kf| (kf.time_sec - clamped_time).abs() <= KEY_TIME_EPSILON_SEC)
        {
            track.keyframes[existing_idx].value = value;
            track.keyframes[existing_idx].easing = easing;
            self.selected_track_idx = Some(track_idx);
            self.selected_key_idx = Some(existing_idx);
            return Some(existing_idx);
        }
        track.keyframes.push(UiKeyframe {
            time_sec: clamped_time,
            value,
            easing,
        });
        track
            .keyframes
            .sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
        let inserted_idx = track
            .keyframes
            .iter()
            .position(|kf| (kf.time_sec - clamped_time).abs() <= KEY_TIME_EPSILON_SEC)?;
        self.selected_track_idx = Some(track_idx);
        self.selected_key_idx = Some(inserted_idx);
        Some(inserted_idx)
    }

    /// Removes the currently selected keyframe, returning `true` when one was deleted.
    pub fn remove_selected_key(&mut self) -> bool {
        self.record_undo();
        let (Some(ti), Some(ki)) = (self.selected_track_idx, self.selected_key_idx) else {
            return false;
        };
        let Some(track) = self.clip.tracks.get_mut(ti) else {
            return false;
        };
        if ki >= track.keyframes.len() {
            return false;
        }
        track.keyframes.remove(ki);
        self.selected_key_idx =
            (!track.keyframes.is_empty()).then(|| ki.min(track.keyframes.len() - 1));
        true
    }

    /// Returns the currently selected keyframe, if both track and key indices are valid.
    #[must_use]
    pub fn selected_keyframe(&self) -> Option<&UiKeyframe> {
        self.clip
            .tracks
            .get(self.selected_track_idx?)?
            .keyframes
            .get(self.selected_key_idx?)
    }

    /// Updates the easing curve of the currently selected keyframe.
    pub fn set_selected_key_easing(&mut self, easing: UiEasing) -> bool {
        let (Some(ti), Some(ki)) = (self.selected_track_idx, self.selected_key_idx) else {
            return false;
        };
        let Some(kf) = self
            .clip
            .tracks
            .get_mut(ti)
            .and_then(|t| t.keyframes.get_mut(ki))
        else {
            return false;
        };
        kf.easing = easing;
        true
    }

    /// Moves the selected keyframe to `time_sec` (clamped to `[0.0, duration_sec]`), re-sorts
    /// keyframes in ascending order, and returns the updated keyframe index.
    pub fn set_selected_key_time(&mut self, time_sec: f32) -> Option<usize> {
        if !time_sec.is_finite() {
            return None;
        }
        let (ti, ki) = (self.selected_track_idx?, self.selected_key_idx?);
        let dur = self.clip.duration_sec.max(0.0);
        let clamped = time_sec.clamp(0.0, dur);
        let track = self.clip.tracks.get_mut(ti)?;
        if ki >= track.keyframes.len() {
            return None;
        }
        let mut kf = track.keyframes.remove(ki);
        kf.time_sec = clamped;
        let insert_at = track.keyframes.partition_point(|k| k.time_sec <= clamped);
        track.keyframes.insert(insert_at, kf);
        self.selected_key_idx = Some(insert_at);
        self.scrub_time_sec = clamped;
        Some(insert_at)
    }

    /// Updates the selected keyframe value after checking finiteness.
    pub fn set_selected_key_value(&mut self, value: UiAnimValue) -> bool {
        if !value.is_finite_valid() {
            return false;
        }
        let (Some(ti), Some(ki)) = (self.selected_track_idx, self.selected_key_idx) else {
            return false;
        };
        let Some(kf) = self
            .clip
            .tracks
            .get_mut(ti)
            .and_then(|t| t.keyframes.get_mut(ki))
        else {
            return false;
        };
        kf.value = value;
        true
    }

    /// Advances [`Self::next_target_preset`] to the next preset channel.
    pub fn cycle_next_target_preset(&mut self) -> UiAnimTargetPreset {
        self.next_target_preset = self.next_target_preset.next();
        self.next_target_preset
    }

    /// Updates the selected keyframe easing to a sanitized parametric [`UiEasing::CubicBezier`].
    ///
    /// Returns `false` if no keyframe is selected or any handle coordinate is non-finite.
    pub fn set_selected_key_bezier(&mut self, x1: f32, y1: f32, x2: f32, y2: f32) -> bool {
        if !x1.is_finite() || !y1.is_finite() || !x2.is_finite() || !y2.is_finite() {
            return false;
        }
        self.set_selected_key_easing(UiEasing::CubicBezier {
            x1: x1.clamp(0.0, 1.0),
            y1,
            x2: x2.clamp(0.0, 1.0),
            y2,
        })
    }

    /// Cycles the selected keyframe's easing through [`UiAnimCurvePreset::ALL`].
    pub fn cycle_selected_key_easing(&mut self) -> Option<UiEasing> {
        let current = self.selected_keyframe()?.easing;
        let next = UiAnimCurvePreset::from_easing(current).next().to_easing();
        self.set_selected_key_easing(next).then_some(next)
    }

    /// Samples the active track value at [`Self::scrub_time_sec`].
    #[must_use]
    pub fn sample_selected_track(&self) -> Option<UiAnimValue> {
        self.clip
            .tracks
            .get(self.selected_track_idx?)?
            .sample(self.scrub_time_sec)
    }

    /// Evaluates normalized `[u, eased(u)]` curve samples for the active keyframe easing.
    #[must_use]
    pub fn sample_curve_points(&self, segments: usize) -> Vec<[f32; 2]> {
        let easing = self
            .selected_keyframe()
            .map_or(UiEasing::CubicOut, |kf| kf.easing);
        let n = segments.max(2);
        (0..=n)
            .map(|i| {
                let u = i as f32 / n as f32;
                [u, eval_easing(easing, u)]
            })
            .collect()
    }

    /// Borrows the curve viewport camera disjointly alongside the active keyframe's easing and
    /// sampled curve polyline for declarative UI rendering.
    pub fn with_curve_preview<R>(
        &mut self,
        segments: usize,
        f: impl FnOnce(&mut f32, &mut [f32; 2], UiEasing, &[[f32; 2]]) -> R,
    ) -> R {
        let easing = self
            .selected_keyframe()
            .map_or(UiEasing::CubicOut, |kf| kf.easing);
        let pts = self.sample_curve_points(segments);
        f(&mut self.curve_zoom, &mut self.curve_pan, easing, &pts)
    }

    /// Evaluates active `.aeuianim` tracks at [`Self::scrub_time_sec`] using `registry` and
    /// applies sampled values onto matching persistent [`EntityGuid`] targets inside `world`.
    pub fn apply_preview_to_world_with_registry(
        &self,
        world: &mut World,
        registry: &UiWidgetRegistry,
    ) -> usize {
        apply_tracks_to_world(
            &self.clip.tracks,
            self.scrub_time_sec,
            world,
            registry,
            None,
        )
    }

    /// Evaluates active `.aeuianim` tracks at [`Self::scrub_time_sec`] and applies sampled values
    /// onto matching persistent [`EntityGuid`] targets inside `world`.
    pub fn apply_preview_to_world(&self, world: &mut World) -> usize {
        let registry = UiWidgetRegistry::new();
        self.apply_preview_to_world_with_registry(world, &registry)
    }

    /// Serializes the active clip into canonical `.aeuianim` pretty JSON.
    pub fn to_aeuianim_json(&mut self) -> Result<String, UiAnimError> {
        self.clip.to_pretty_json()
    }

    /// Parses and loads a `.aeuianim` JSON document, clamping cursor and selection safely.
    pub fn load_aeuianim_json(&mut self, json: &str) -> Result<(), UiAnimError> {
        let upgraded = ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
            json,
            Some(ae_plugin_api::UiAssetKind::Animation),
        )
        .map_err(|e| UiAnimError::SerializationError {
            detail: e.to_string(),
        })?;
        let clip = UiAnimClipAsset::from_json_str(&upgraded)?;
        self.scrub_time_sec = self.scrub_time_sec.clamp(0.0, clip.duration_sec.max(0.0));
        self.playing = false;
        self.ping_pong_reverse = false;
        self.selected_track_idx = (!clip.tracks.is_empty()).then_some(0);
        self.selected_key_idx = clip
            .tracks
            .first()
            .and_then(|t| (!t.keyframes.is_empty()).then_some(0));
        self.clip = clip;
        Ok(())
    }

    /// Serializes and writes the active `.aeuianim` clip to `path`.
    pub fn save_to_path(&mut self, path: &Path) -> Result<(), String> {
        let json = self.to_aeuianim_json().map_err(|e| e.to_string())?;
        write_text_file(path, &json)
    }

    /// Reads, validates, and loads a `.aeuianim` clip from `path` without clobbering state on error.
    pub fn load_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = read_text_file(path)?;
        self.load_aeuianim_json(&raw).map_err(|e| e.to_string())
    }
}
