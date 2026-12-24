// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuianim` animation timelines ([`UiAnimClipAsset`]), persistent
//! [`EntityGuid`]-targeted tracks ([`UiAnimTrack`]), animation event markers, and
//! `ReduceMotion`-compliant runtime playback ([`UiAnimPlayer`]).

use super::advanced::{
    ScrollDrivenAnimTrack, UiMotionPathPose, UiMotionPathSampler, compose_additive_scalar,
    compose_additive_vec4,
};
use super::easing::{UiEasing, eval_easing};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, UiAssetHeader, UiAssetHeaderError, UiAssetKind, UiDirtyFlags, UiElement,
    UiRenderTransform,
};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{UiPropWriteOutcome, UiPropertyValue, UiWidgetRegistry};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Typed keyframe payload interpolated by `.aeuianim` tracks.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiAnimValue {
    /// Single finite float scalar.
    Float(f32),
    /// Linear RGBA color `[r, g, b, a]`.
    Color([f32; 4]),
    /// 2D coordinate vector `[x, y]`.
    Vec2([f32; 2]),
    /// Discrete boolean toggle (interpolated with threshold `t >= 1.0` unless Step).
    Bool(bool),
}

impl UiAnimValue {
    /// Returns `true` when all scalar lanes are strictly finite (`!NaN`, `!inf`).
    #[must_use]
    pub fn is_finite_valid(&self) -> bool {
        match self {
            Self::Float(v) => v.is_finite(),
            Self::Color(c) => c.iter().all(|v| v.is_finite()),
            Self::Vec2(v) => v.iter().all(|c| c.is_finite()),
            Self::Bool(_) => true,
        }
    }

    /// Interpolates smoothly from `self` toward `other` by `eased_t` when kinds match.
    #[must_use]
    pub fn interpolate(self, other: Self, eased_t: f32) -> Self {
        let t = if eased_t.is_finite() { eased_t } else { 0.0 };
        match (self, other) {
            (Self::Float(a), Self::Float(b)) => Self::Float(a + (b - a) * t),
            (Self::Color(a), Self::Color(b)) => Self::Color([
                a[0] + (b[0] - a[0]) * t,
                a[1] + (b[1] - a[1]) * t,
                a[2] + (b[2] - a[2]) * t,
                a[3] + (b[3] - a[3]) * t,
            ]),
            (Self::Vec2(a), Self::Vec2(b)) => {
                Self::Vec2([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t])
            }
            (Self::Bool(a), Self::Bool(b)) => Self::Bool(if t >= 1.0 { b } else { a }),
            (lhs, _) => lhs,
        }
    }

    /// Converts into [`UiPropertyValue`] for reflected [`UiWidgetRegistry`] targets.
    #[must_use]
    pub const fn to_property_value(self) -> UiPropertyValue {
        match self {
            Self::Float(v) => UiPropertyValue::Float(v),
            Self::Color(c) => UiPropertyValue::Color(c),
            Self::Vec2(v) => UiPropertyValue::Vec2(v),
            Self::Bool(b) => UiPropertyValue::Bool(b),
        }
    }
}

/// Property channel bound to a track's persistent [`EntityGuid`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiAnimPropertyTarget {
    /// Post-layout `UiRenderTransform::translation` `[x, y]`.
    RenderTranslation,
    /// Post-layout `UiRenderTransform::scale` `[x, y]`.
    RenderScale,
    /// Post-layout `UiRenderTransform::rotation_deg`.
    RenderRotationDeg,
    /// `UiElement::alpha` scalar opacity `[0..1]`.
    ElementAlpha,
    /// `UiElement::anchored_position` `[x, y]`.
    ElementAnchoredPosition,
    /// `UiElement::size_delta` `[width, height]`.
    ElementSizeDelta,
    /// Arbitrary reflected [`UiWidget`](ae_ui_widgets::UiWidget) field updated through `UiWidgetRegistry`.
    WidgetProperty {
        /// Registered widget type name (`"UiButton"`, `"UiSlider"`, etc.).
        widget_type: String,
        /// Target reflected field name (`"background_color"`, `"value"`, etc.).
        property_name: String,
    },
}

/// Single keyframe sample inside a [`UiAnimTrack`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiKeyframe {
    /// Timestamp in seconds relative to clip start (`>= 0.0`).
    pub time_sec: f32,
    /// Keyframed value at `time_sec`.
    pub value: UiAnimValue,
    /// Easing curve governing interpolation from this keyframe toward the next keyframe.
    #[serde(default)]
    pub easing: UiEasing,
}

/// EntityGuid-targeted keyframe channel inside a `.aeuianim` clip.
///
/// Immune to UI hierarchy reparenting because target resolution matches persistent `EntityGuid`
/// components across `World` rather than fragile node-name or parent-index paths.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiAnimTrack {
    /// Persistent GUID identifying the target UI entity regardless of hierarchy reparenting.
    pub target_guid: EntityGuid,
    /// Target transform, element, or reflected widget property channel.
    pub property: UiAnimPropertyTarget,
    /// Ordered keyframes sampled along timeline playback.
    pub keyframes: Vec<UiKeyframe>,
}

impl UiAnimTrack {
    /// Evaluates this track deterministically at `time_sec`, returning `None` when empty.
    #[must_use]
    pub fn sample(&self, time_sec: f32) -> Option<UiAnimValue> {
        let first = self.keyframes.first()?;
        let t = if time_sec.is_finite() { time_sec } else { 0.0 };
        if t <= first.time_sec || self.keyframes.len() == 1 {
            return Some(first.value);
        }
        let last = self.keyframes.last()?;
        if t >= last.time_sec {
            return Some(last.value);
        }

        for pair in self.keyframes.windows(2) {
            let a = &pair[0];
            let b = &pair[1];
            if t >= a.time_sec && t <= b.time_sec {
                let span = (b.time_sec - a.time_sec).max(1e-6);
                let u = ((t - a.time_sec) / span).clamp(0.0, 1.0);
                let eased = eval_easing(a.easing, u);
                return Some(a.value.interpolate(b.value, eased));
            }
        }
        Some(last.value)
    }
}

/// Named timeline event triggered when [`UiAnimPlayer`] playback crosses `time_sec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiAnimEventMarker {
    /// Trigger timestamp in seconds (`>= 0.0`).
    pub time_sec: f32,
    /// Event identifier dispatched to listeners/rules (e.g. `"play_whoosh"`, `"reveal_done"`).
    pub event_name: String,
    /// Optional structured parameter string.
    #[serde(default)]
    pub payload: String,
}

/// Emitted animation event instance fired during a single [`UiAnimPlayer::step`] advance.
#[derive(Debug, Clone, PartialEq)]
pub struct UiAnimFiredEvent {
    /// Trigger timestamp from [`UiAnimEventMarker::time_sec`].
    pub time_sec: f32,
    /// Event identifier string.
    pub event_name: String,
    /// Event payload string.
    pub payload: String,
}

/// Looping behavior at the end of a [`UiAnimClipAsset`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiPlaybackWrapMode {
    /// Stops cleanly at `duration_sec`.
    #[default]
    Once,
    /// Wraps modulo `duration_sec`.
    Loop,
    /// Reverses direction cleanly at clip boundaries (`0.0 <-> duration_sec`).
    PingPong,
}

/// Errors emitted while validating or decoding `.aeuianim` clip assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiAnimError {
    /// Header format version or kind check failed.
    InvalidHeader(UiAssetHeaderError),
    /// Clip `duration_sec` was non-finite or negative.
    InvalidDuration,
    /// Keyframe or event contained non-finite timestamp or `NaN` value.
    NonFiniteKeyframe {
        /// Track or event context label.
        context: String,
    },
    /// JSON encoding/decoding failed.
    SerializationError {
        /// Underlying error string.
        detail: String,
    },
}

impl From<UiAssetHeaderError> for UiAnimError {
    fn from(err: UiAssetHeaderError) -> Self {
        Self::InvalidHeader(err)
    }
}

impl fmt::Display for UiAnimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader(err) => write!(f, "invalid animation header: {err}"),
            Self::InvalidDuration => write!(f, "animation clip duration_sec must be finite >= 0"),
            Self::NonFiniteKeyframe { context } => {
                write!(f, "non-finite keyframe or event timestamp in {context}")
            }
            Self::SerializationError { detail } => write!(f, "animation JSON error: {detail}"),
        }
    }
}

/// Canonical versioned `.aeuianim` asset holding keyframe tracks and event markers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiAnimClipAsset {
    /// Versioned asset envelope (`UiAssetKind::Animation`).
    pub header: UiAssetHeader,
    /// Clip identifier name.
    pub name: String,
    /// Nominal clip duration in seconds (`>= 0.0`).
    pub duration_sec: f32,
    /// Playback wrap behavior.
    #[serde(default)]
    pub wrap_mode: UiPlaybackWrapMode,
    /// `EntityGuid`-targeted keyframe tracks.
    #[serde(default)]
    pub tracks: Vec<UiAnimTrack>,
    /// Chronological event markers.
    #[serde(default)]
    pub events: Vec<UiAnimEventMarker>,
}

impl UiAnimClipAsset {
    /// Creates an empty `.aeuianim` asset stamped with [`UiAssetHeader::new(UiAssetKind::Animation)`].
    #[must_use]
    pub fn new(name: impl Into<String>, duration_sec: f32) -> Self {
        Self {
            header: UiAssetHeader::new(UiAssetKind::Animation),
            name: name.into(),
            duration_sec: if duration_sec.is_finite() {
                duration_sec.max(0.0)
            } else {
                0.0
            },
            wrap_mode: UiPlaybackWrapMode::Once,
            tracks: Vec::new(),
            events: Vec::new(),
        }
    }

    /// Validates header, clip duration, keyframe finiteness, and sorts tracks/events chronologically.
    pub fn validate_and_sort(&mut self) -> Result<(), UiAnimError> {
        self.header.validate(Some(UiAssetKind::Animation))?;
        if !self.duration_sec.is_finite() || self.duration_sec < 0.0 {
            return Err(UiAnimError::InvalidDuration);
        }
        for (idx, track) in self.tracks.iter_mut().enumerate() {
            for kf in &track.keyframes {
                if !kf.time_sec.is_finite() || kf.time_sec < 0.0 || !kf.value.is_finite_valid() {
                    return Err(UiAnimError::NonFiniteKeyframe {
                        context: format!("track #{idx}"),
                    });
                }
            }
            track
                .keyframes
                .sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
        }
        for ev in &self.events {
            if !ev.time_sec.is_finite() || ev.time_sec < 0.0 {
                return Err(UiAnimError::NonFiniteKeyframe {
                    context: format!("event '{}'", ev.event_name),
                });
            }
        }
        self.events
            .sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
        Ok(())
    }

    /// Serializes validated `.aeuianim` document into canonical git-diff-friendly JSON.
    pub fn to_pretty_json(&mut self) -> Result<String, UiAnimError> {
        self.validate_and_sort()?;
        serde_json::to_string_pretty(self).map_err(|err| UiAnimError::SerializationError {
            detail: err.to_string(),
        })
    }

    /// Parses and validates a `.aeuianim` JSON text document.
    pub fn from_json_str(json: &str) -> Result<Self, UiAnimError> {
        let mut clip: Self =
            serde_json::from_str(json).map_err(|err| UiAnimError::SerializationError {
                detail: err.to_string(),
            })?;
        clip.validate_and_sort()?;
        Ok(clip)
    }
}

/// Step report returned by [`UiAnimPlayer::step`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UiAnimStepReport {
    /// Current playback cursor time in `[0.0, duration_sec]`.
    pub current_time_sec: f32,
    /// `true` once playback finished (for `Once` clips or `reduce_motion = true` snap).
    pub finished: bool,
    /// Events crossed during this playback advance.
    pub fired_events: Vec<UiAnimFiredEvent>,
    /// Number of target entity property mutations written into `World`.
    pub tracks_applied: usize,
}

/// Deterministic `.aeuianim` timeline evaluator resolving target entities cleanly by persistent
/// [`EntityGuid`] across hierarchy changes and reparenting.
#[derive(Debug, Clone)]
pub struct UiAnimPlayer {
    clip: UiAnimClipAsset,
    current_time_sec: f32,
    speed: f32,
    playing: bool,
    ping_pong_reverse: bool,
    finished: bool,
    guid_scratch: BTreeMap<EntityGuid, Entity>,
}

impl UiAnimPlayer {
    /// Creates a playing timeline cursor starting at `0.0` seconds.
    #[must_use]
    pub fn new(clip: UiAnimClipAsset) -> Self {
        Self {
            clip,
            current_time_sec: 0.0,
            speed: 1.0,
            playing: true,
            ping_pong_reverse: false,
            finished: false,
            guid_scratch: BTreeMap::new(),
        }
    }

    /// Returns current timeline cursor position in seconds.
    #[must_use]
    pub const fn current_time_sec(&self) -> f32 {
        self.current_time_sec
    }

    /// Returns `true` when clip playback has completed.
    #[must_use]
    pub const fn is_finished(&self) -> bool {
        self.finished
    }

    /// Adjusts playback speed multiplier (must be finite `>= 0.0`).
    pub fn set_speed(&mut self, speed: f32) {
        if speed.is_finite() && speed >= 0.0 {
            self.speed = speed;
        }
    }

    /// Evaluates a [`ScrollDrivenAnimTrack`] and applies its `x` channel onto `UiElement::alpha`.
    pub fn apply_scroll_driven_alpha(
        world: &mut World,
        entity: Entity,
        track: &ScrollDrivenAnimTrack,
        scroll_offset: f32,
        reduce_motion: bool,
    ) -> bool {
        let alpha = track.sample_vec4(scroll_offset, reduce_motion)[0].clamp(0.0, 1.0);
        world
            .mutate::<UiElement, _>(entity, |el| {
                let changed = (el.alpha - alpha).abs() > 1e-4;
                el.alpha = alpha;
                changed
            })
            .unwrap_or(false)
    }

    /// Samples a [`UiMotionPathSampler`] and applies translation/rotation onto `UiRenderTransform`.
    pub fn apply_motion_path_transform(
        world: &mut World,
        entity: Entity,
        sampler: &UiMotionPathSampler,
        progress: f32,
        reduce_motion: bool,
    ) -> Option<UiMotionPathPose> {
        let pose = sampler.sample(progress, reduce_motion)?;
        let _ = world.mutate::<UiRenderTransform, _>(entity, |rt| {
            rt.translation = pose.position;
            rt.rotation_deg = pose.rotation_rad.to_degrees();
        });
        Some(pose)
    }

    /// Composes an additive opacity offset onto `UiElement::alpha` honoring `reduce_motion`.
    pub fn apply_additive_alpha(
        world: &mut World,
        entity: Entity,
        delta_alpha: f32,
        weight: f32,
        reduce_motion: bool,
    ) -> bool {
        world
            .mutate::<UiElement, _>(entity, |el| {
                let next = compose_additive_scalar(el.alpha, delta_alpha, weight, reduce_motion)
                    .clamp(0.0, 1.0);
                let changed = (el.alpha - next).abs() > 1e-4;
                el.alpha = next;
                changed
            })
            .unwrap_or(false)
    }

    /// Composes an additive RGBA tint offset onto `UiRenderTransform` / color slice.
    #[must_use]
    pub fn eval_additive_color(
        base: [f32; 4],
        delta: [f32; 4],
        weight: f32,
        reduce_motion: bool,
    ) -> [f32; 4] {
        let out = compose_additive_vec4(base, delta, weight, reduce_motion);
        [
            out[0].clamp(0.0, 1.0),
            out[1].clamp(0.0, 1.0),
            out[2].clamp(0.0, 1.0),
            out[3].clamp(0.0, 1.0),
        ]
    }

    /// Advances playback by `dt_sec`, collects crossed events, resolves `EntityGuid -> Entity`
    /// dynamically, and applies sampled values onto `world`.
    ///
    /// When `reduce_motion` is `true`, jumps immediately to `clip.duration_sec` and settles cleanly.
    pub fn step(
        &mut self,
        dt_sec: f32,
        reduce_motion: bool,
        world: &mut World,
        registry: &UiWidgetRegistry,
        dirty_tracker: Option<&mut UiDirtyTracker>,
    ) -> UiAnimStepReport {
        let mut report = UiAnimStepReport::default();
        if !self.playing && !reduce_motion {
            report.current_time_sec = self.current_time_sec;
            report.finished = self.finished;
            return report;
        }

        let prev_time = self.current_time_sec;
        let dur = self.clip.duration_sec.max(0.0);

        if reduce_motion {
            self.current_time_sec = dur;
            self.finished = true;
            self.playing = false;
            collect_events_forward(
                &self.clip.events,
                prev_time,
                dur,
                true,
                &mut report.fired_events,
            );
        } else {
            let safe_dt = if dt_sec.is_finite() && dt_sec > 0.0 {
                dt_sec * self.speed
            } else {
                0.0
            };
            self.advance_cursor(safe_dt, dur, &mut report.fired_events);
        }

        report.current_time_sec = self.current_time_sec;
        report.finished = self.finished;
        report.tracks_applied = apply_tracks_to_world_with_scratch(
            &self.clip.tracks,
            self.current_time_sec,
            world,
            registry,
            dirty_tracker,
            &mut self.guid_scratch,
        );
        report
    }

    fn advance_cursor(&mut self, delta: f32, dur: f32, fired_events: &mut Vec<UiAnimFiredEvent>) {
        if dur <= 1e-6 {
            collect_events_forward(&self.clip.events, 0.0, 0.0, true, fired_events);
            self.current_time_sec = 0.0;
            if self.clip.wrap_mode == UiPlaybackWrapMode::Once {
                self.finished = true;
                self.playing = false;
            }
            return;
        }

        let prev = self.current_time_sec;
        match self.clip.wrap_mode {
            UiPlaybackWrapMode::Once => {
                let next = (prev + delta).min(dur);
                let hit_end = next >= dur;
                collect_events_forward(&self.clip.events, prev, next, hit_end, fired_events);
                self.current_time_sec = next;
                if hit_end {
                    self.finished = true;
                    self.playing = false;
                }
            }
            UiPlaybackWrapMode::Loop => {
                let raw = prev + delta;
                if raw >= dur {
                    collect_events_forward(&self.clip.events, prev, dur, true, fired_events);
                    let wrapped = raw % dur;
                    collect_events_forward(&self.clip.events, 0.0, wrapped, false, fired_events);
                    self.current_time_sec = wrapped;
                } else {
                    collect_events_forward(&self.clip.events, prev, raw, false, fired_events);
                    self.current_time_sec = raw;
                }
            }
            UiPlaybackWrapMode::PingPong => {
                let signed_delta = if self.ping_pong_reverse {
                    -delta
                } else {
                    delta
                };
                let raw = prev + signed_delta;
                if raw >= dur {
                    collect_events_forward(&self.clip.events, prev, dur, true, fired_events);
                    self.current_time_sec = (2.0 * dur - raw).clamp(0.0, dur);
                    self.ping_pong_reverse = true;
                } else if raw <= 0.0 {
                    self.current_time_sec = (-raw).clamp(0.0, dur);
                    self.ping_pong_reverse = false;
                } else {
                    if !self.ping_pong_reverse {
                        collect_events_forward(&self.clip.events, prev, raw, false, fired_events);
                    }
                    self.current_time_sec = raw;
                }
            }
        }
    }
}

fn collect_events_forward(
    events: &[UiAnimEventMarker],
    start: f32,
    end: f32,
    inclusive_end: bool,
    out: &mut Vec<UiAnimFiredEvent>,
) {
    for ev in events {
        let after_start = ev.time_sec >= start && (start == 0.0 || ev.time_sec > start);
        let before_end = if inclusive_end {
            ev.time_sec <= end
        } else {
            ev.time_sec < end
        };
        if after_start && before_end {
            out.push(UiAnimFiredEvent {
                time_sec: ev.time_sec,
                event_name: ev.event_name.clone(),
                payload: ev.payload.clone(),
            });
        }
    }
}

/// Resolves persistent [`EntityGuid`] targets inside `world` using a caller-owned `guid_map`
/// scratch buffer and applies sampled values from `tracks` at `time_sec`.
pub fn apply_tracks_to_world_with_scratch(
    tracks: &[UiAnimTrack],
    time_sec: f32,
    world: &mut World,
    registry: &UiWidgetRegistry,
    mut dirty_tracker: Option<&mut UiDirtyTracker>,
    guid_map: &mut BTreeMap<EntityGuid, Entity>,
) -> usize {
    guid_map.clear();
    for (ent, guid) in world.query::<(Entity, &EntityGuid)>().iter() {
        guid_map.insert(*guid, ent);
    }

    let mut applied = 0usize;
    for track in tracks {
        let Some(&entity) = guid_map.get(&track.target_guid) else {
            continue;
        };
        let Some(sample) = track.sample(time_sec) else {
            continue;
        };
        if apply_single_sample(
            entity,
            &track.property,
            sample,
            world,
            registry,
            dirty_tracker.as_deref_mut(),
        ) {
            applied += 1;
        }
    }
    applied
}

/// Resolves persistent [`EntityGuid`] targets inside `world` and applies sampled values from
/// `tracks` at `time_sec`, returning the number of mutated target tracks.
pub fn apply_tracks_to_world(
    tracks: &[UiAnimTrack],
    time_sec: f32,
    world: &mut World,
    registry: &UiWidgetRegistry,
    dirty_tracker: Option<&mut UiDirtyTracker>,
) -> usize {
    let mut guid_map: BTreeMap<EntityGuid, Entity> = BTreeMap::new();
    apply_tracks_to_world_with_scratch(
        tracks,
        time_sec,
        world,
        registry,
        dirty_tracker,
        &mut guid_map,
    )
}

fn apply_single_sample(
    entity: Entity,
    prop: &UiAnimPropertyTarget,
    val: UiAnimValue,
    world: &mut World,
    registry: &UiWidgetRegistry,
    dirty_tracker: Option<&mut UiDirtyTracker>,
) -> bool {
    match prop {
        UiAnimPropertyTarget::RenderTranslation
        | UiAnimPropertyTarget::RenderScale
        | UiAnimPropertyTarget::RenderRotationDeg => {
            let changed = world
                .mutate::<UiRenderTransform, _>(entity, |rt| match (prop, val) {
                    (UiAnimPropertyTarget::RenderTranslation, UiAnimValue::Vec2(v)) => {
                        rt.translation = v;
                        true
                    }
                    (UiAnimPropertyTarget::RenderScale, UiAnimValue::Vec2(v)) => {
                        rt.scale = v;
                        true
                    }
                    (UiAnimPropertyTarget::RenderRotationDeg, UiAnimValue::Float(r)) => {
                        rt.rotation_deg = r;
                        true
                    }
                    _ => false,
                })
                .unwrap_or(false);
            if changed && let Some(tracker) = dirty_tracker {
                let _ = tracker.mark_dirty(
                    world,
                    entity,
                    UiDirtyFlags {
                        render_transform_dirty: true,
                        ..UiDirtyFlags::clean()
                    },
                    DirtyReason::RenderTransformChanged,
                );
            }
            changed
        }
        UiAnimPropertyTarget::ElementAlpha
        | UiAnimPropertyTarget::ElementAnchoredPosition
        | UiAnimPropertyTarget::ElementSizeDelta => {
            let changed = world
                .mutate::<UiElement, _>(entity, |elem| match (prop, val) {
                    (UiAnimPropertyTarget::ElementAlpha, UiAnimValue::Float(a)) => {
                        elem.alpha = a.clamp(0.0, 1.0);
                        true
                    }
                    (UiAnimPropertyTarget::ElementAnchoredPosition, UiAnimValue::Vec2(v)) => {
                        elem.anchored_position = v;
                        true
                    }
                    (UiAnimPropertyTarget::ElementSizeDelta, UiAnimValue::Vec2(v)) => {
                        elem.size_delta = [v[0].max(0.0), v[1].max(0.0)];
                        true
                    }
                    _ => false,
                })
                .unwrap_or(false);
            if changed && let Some(tracker) = dirty_tracker {
                let layout_dirty = !matches!(prop, UiAnimPropertyTarget::ElementAlpha);
                let reason = if layout_dirty {
                    DirtyReason::TransformChanged
                } else {
                    DirtyReason::StyleChanged
                };
                let _ = tracker.mark_dirty(
                    world,
                    entity,
                    UiDirtyFlags {
                        layout_dirty,
                        paint_dirty: true,
                        ..UiDirtyFlags::clean()
                    },
                    reason,
                );
            }
            changed
        }
        UiAnimPropertyTarget::WidgetProperty {
            widget_type,
            property_name,
        } => {
            if let Ok(UiPropWriteOutcome::Changed {
                dirty_flags,
                dirty_reason,
            }) = registry.set_prop(
                world,
                entity,
                widget_type,
                property_name,
                val.to_property_value(),
            ) {
                if let Some(tracker) = dirty_tracker {
                    let _ = tracker.mark_dirty(world, entity, dirty_flags, dirty_reason);
                }
                return true;
            }
            false
        }
    }
}
