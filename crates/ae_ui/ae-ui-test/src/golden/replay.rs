// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic input event sequence recording (`UiInputRecording`, `UiInputRecorder`) and
//! headless frame-by-frame playback (`InputReplay`) producing bit-identical `UiGoldenSnapshot`s.

use super::snapshot::{LayoutTreeSnapshot, UiGoldenSnapshot};
use crate::test_driver::UiTestDriver;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, UiButton, UiCheckbox, UiDirtyFlags, UiElement, UiLayoutDirection, UiProgressBar,
    UiSlider, UiText,
};
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::layout_solver::SafeAreaInsets;
use ae_ui_core::traits::UiTextMeasurer;
use ae_ui_reactive::draw_stream::{UiDrawStreamContext, build_resolved_draw_stream};
use ae_ui_reactive::style::UiInteractionState;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Current canonical schema version for serialized [`UiInputRecording`] streams.
pub const CURRENT_INPUT_RECORDING_VERSION: u32 = 1;

/// Validation or execution error returned by [`UiInputRecording`] and [`InputReplay`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiReplayError {
    /// JSON serialization or deserialization failed.
    Serde(String),
    /// Recording `format_version == 0` is invalid across all engine assets.
    InvalidVersionZero,
    /// Recording `format_version` exceeds [`CURRENT_INPUT_RECORDING_VERSION`].
    UnsupportedFutureVersion {
        /// Version encoded inside the recording.
        found: u32,
        /// Highest supported recording schema version.
        max_supported: u32,
    },
    /// Recording events were not strictly ordered by non-decreasing frame numbers.
    UnsortedFrameOrder {
        /// Frame index of the preceding event.
        previous_frame: u64,
        /// Out-of-order frame index encountered next.
        next_frame: u64,
    },
    /// Recording header or event payload contained `NaN`, infinite, or negative extents.
    InvalidNumericPayload(&'static str),
}

impl fmt::Display for UiReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Serde(msg) => write!(f, "UI input recording serialization error: {msg}"),
            Self::InvalidVersionZero => {
                write!(f, "UI input recording has invalid format_version 0")
            }
            Self::UnsupportedFutureVersion {
                found,
                max_supported,
            } => write!(
                f,
                "UI input recording format_version {found} exceeds max supported {max_supported}"
            ),
            Self::UnsortedFrameOrder {
                previous_frame,
                next_frame,
            } => write!(
                f,
                "UI input recording events must be frame-ordered ({previous_frame} followed by {next_frame})"
            ),
            Self::InvalidNumericPayload(detail) => {
                write!(
                    f,
                    "UI input recording contains invalid numeric field: {detail}"
                )
            }
        }
    }
}

impl std::error::Error for UiReplayError {}

/// Single deterministic headless input or UI mutation event captured inside [`UiInputRecording`].
///
/// Targets entities via persistent [`EntityGuid`] rather than volatile ECS generation bits so
/// recordings remain stable across restarts and replays.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiRecordedInputKind {
    /// Resizes the logical root viewport (`width >= 0.0`, `height >= 0.0`).
    SetViewportSize {
        /// Target logical width in UI pixels.
        width: f32,
        /// Target logical height in UI pixels.
        height: f32,
    },
    /// Updates simulated OS safe-area margins (notches, rounded corners, keyboard).
    SetSafeArea {
        /// New safe-area insets in logical UI pixels.
        safe_area: SafeAreaInsets,
    },
    /// Updates simulated display DPI scale (`pixels_per_point > 0.0`).
    SetDpiScale {
        /// Display scaling multiplier.
        dpi_scale: f32,
    },
    /// Switches root inherited writing/mirroring direction (`Ltr` or `Rtl`).
    SetDirection {
        /// Target root writing direction.
        direction: UiLayoutDirection,
    },
    /// Moves pointer coordinates and updates hovered hit-test state.
    PointerMove {
        /// Logical viewport coordinates `[x, y]`.
        pointer: [f32; 2],
    },
    /// Presses a pointer button at `[x, y]` against the current hit target.
    PointerDown {
        /// Logical viewport coordinates `[x, y]`.
        pointer: [f32; 2],
        /// Mouse/pointer button index (`0` = primary).
        button: u8,
    },
    /// Releases a pointer button at `[x, y]`, completing click/toggle interactions on match.
    PointerUp {
        /// Logical viewport coordinates `[x, y]`.
        pointer: [f32; 2],
        /// Mouse/pointer button index (`0` = primary).
        button: u8,
    },
    /// Updates visibility of an entity identified by [`EntityGuid`].
    SetElementVisible {
        /// Target entity persistent GUID.
        target: EntityGuid,
        /// Desired local visibility flag.
        visible: bool,
    },
    /// Moves an anchored element's `anchored_position` by [`EntityGuid`].
    SetElementOffset {
        /// Target entity persistent GUID.
        target: EntityGuid,
        /// New `[x, y]` offset relative to anchors.
        anchored_position: [f32; 2],
    },
    /// Sets a [`UiProgressBar::value`] on an entity identified by [`EntityGuid`].
    SetProgressValue {
        /// Target entity persistent GUID.
        target: EntityGuid,
        /// New progress scalar value.
        value: f32,
    },
    /// Sets a [`UiSlider::value`] on an entity identified by [`EntityGuid`].
    SetSliderValue {
        /// Target entity persistent GUID.
        target: EntityGuid,
        /// New slider scalar value.
        value: f32,
    },
    /// Explicitly toggles a [`UiCheckbox::is_checked`] state by [`EntityGuid`].
    SetCheckboxChecked {
        /// Target entity persistent GUID.
        target: EntityGuid,
        /// Desired checked boolean.
        checked: bool,
    },
    /// Updates [`UiButton::is_enabled`] on an entity identified by [`EntityGuid`].
    SetButtonEnabled {
        /// Target entity persistent GUID.
        target: EntityGuid,
        /// Desired enabled boolean.
        enabled: bool,
    },
    /// Replaces [`UiText::text`] on an entity identified by [`EntityGuid`].
    SetTextContent {
        /// Target entity persistent GUID.
        target: EntityGuid,
        /// Updated UTF-8 display or Rich Text string.
        text: String,
    },
}

/// Time-ordered input record stamped with frame number and monotonic per-recording sequence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiRecordedInputEvent {
    /// Zero-based simulation frame at which this event fires.
    pub frame: u64,
    /// Deterministic tie-breaker sequence within the same [`Self::frame`].
    pub sequence: u32,
    /// Event payload.
    pub kind: UiRecordedInputKind,
}

/// Canonical serializable recording of initial viewport state and time-ordered UI input events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiInputRecording {
    /// Recording schema revision (`CURRENT_INPUT_RECORDING_VERSION`).
    pub format_version: u32,
    /// Descriptive scenario identifier.
    pub name: String,
    /// Initial logical viewport extent `[width, height]`.
    pub initial_viewport: [f32; 2],
    /// Initial OS safe-area margins.
    pub initial_safe_area: SafeAreaInsets,
    /// Initial physical DPI scale factor (`> 0.0`).
    pub initial_dpi_scale: f32,
    /// Initial inherited writing direction (`Ltr` or `Rtl`).
    pub initial_direction: UiLayoutDirection,
    /// Monotonically frame-ordered list of recorded input events.
    pub events: Vec<UiRecordedInputEvent>,
}

impl UiInputRecording {
    /// Creates an empty recording initialized with the given viewport `[width, height]`.
    #[must_use]
    pub fn new(name: impl Into<String>, initial_viewport: [f32; 2]) -> Self {
        Self {
            format_version: CURRENT_INPUT_RECORDING_VERSION,
            name: name.into(),
            initial_viewport,
            initial_safe_area: SafeAreaInsets::default(),
            initial_dpi_scale: 1.0,
            initial_direction: UiLayoutDirection::Ltr,
            events: Vec::new(),
        }
    }

    /// Validates header version bounds, non-decreasing frame order, and finite numeric fields.
    ///
    /// # Errors
    /// Returns [`UiReplayError`] when any header version, ordering, or finiteness rule is violated.
    pub fn validate(&self) -> Result<(), UiReplayError> {
        if self.format_version == 0 {
            return Err(UiReplayError::InvalidVersionZero);
        }
        if self.format_version > CURRENT_INPUT_RECORDING_VERSION {
            return Err(UiReplayError::UnsupportedFutureVersion {
                found: self.format_version,
                max_supported: CURRENT_INPUT_RECORDING_VERSION,
            });
        }
        if !self.initial_viewport[0].is_finite()
            || !self.initial_viewport[1].is_finite()
            || self.initial_viewport[0] < 0.0
            || self.initial_viewport[1] < 0.0
            || !self.initial_dpi_scale.is_finite()
            || self.initial_dpi_scale <= 0.0
        {
            return Err(UiReplayError::InvalidNumericPayload(
                "initial_viewport or initial_dpi_scale",
            ));
        }

        let mut last_frame = 0_u64;
        for (idx, ev) in self.events.iter().enumerate() {
            if idx > 0 && ev.frame < last_frame {
                return Err(UiReplayError::UnsortedFrameOrder {
                    previous_frame: last_frame,
                    next_frame: ev.frame,
                });
            }
            last_frame = ev.frame;
            validate_event_kind(&ev.kind)?;
        }
        Ok(())
    }

    /// Serializes this recording to canonical indented JSON.
    ///
    /// # Errors
    /// Returns [`UiReplayError::Serde`] if serialization fails.
    pub fn to_json(&self) -> Result<String, UiReplayError> {
        serde_json::to_string_pretty(self).map_err(|e| UiReplayError::Serde(e.to_string()))
    }

    /// Deserializes a JSON [`UiInputRecording`] and validates version, ordering, and numeric safety.
    ///
    /// # Errors
    /// Returns [`UiReplayError`] when parsing fails or validation rejects malformed content.
    pub fn from_json(json: &str) -> Result<Self, UiReplayError> {
        let parsed: Self =
            serde_json::from_str(json).map_err(|e| UiReplayError::Serde(e.to_string()))?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Returns the highest frame index required to flush every event in [`Self::events`].
    #[must_use]
    pub fn last_frame(&self) -> u64 {
        self.events.last().map_or(0, |e| e.frame)
    }
}

/// Stateful helper appending time-ordered events into a [`UiInputRecording`].
#[derive(Debug, Clone)]
pub struct UiInputRecorder {
    recording: UiInputRecording,
    next_sequence: u32,
}

impl UiInputRecorder {
    /// Creates a new recorder targeting `name` and `initial_viewport`.
    #[must_use]
    pub fn new(name: impl Into<String>, initial_viewport: [f32; 2]) -> Self {
        Self {
            recording: UiInputRecording::new(name, initial_viewport),
            next_sequence: 0,
        }
    }

    /// Appends `kind` stamped at `frame` if `frame >= last_recorded_frame`.
    ///
    /// # Errors
    /// Returns [`UiReplayError::UnsortedFrameOrder`] or [`UiReplayError::InvalidNumericPayload`]
    /// if the appended event breaks monotonic frame order or carries invalid numeric values.
    pub fn record(&mut self, frame: u64, kind: UiRecordedInputKind) -> Result<(), UiReplayError> {
        if let Some(prev) = self.recording.events.last()
            && frame < prev.frame
        {
            return Err(UiReplayError::UnsortedFrameOrder {
                previous_frame: prev.frame,
                next_frame: frame,
            });
        }
        validate_event_kind(&kind)?;
        let sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.recording.events.push(UiRecordedInputEvent {
            frame,
            sequence,
            kind,
        });
        Ok(())
    }

    /// Consumes the recorder and returns the finalized [`UiInputRecording`].
    #[must_use]
    pub fn finish(self) -> UiInputRecording {
        self.recording
    }
}

/// Per-frame output emitted during [`InputReplay`] execution.
#[derive(Debug, Clone, PartialEq)]
pub struct UiReplayStepReport {
    /// Simulated frame index.
    pub frame: u64,
    /// Number of recorded events applied before solving layout on this frame.
    pub applied_events: usize,
    /// Winning hit-tested entity bits after pointer events on this frame, if any.
    pub hit_entity_bits: Option<u64>,
    /// Sealed golden snapshot captured at the end of this frame.
    pub snapshot: UiGoldenSnapshot,
}

/// Deterministic headless replay engine stepping a [`UiTestDriver`] through a [`UiInputRecording`].
///
/// Evaluates layout, pointer hit-tests, hover/press/checkbox interactions, and
/// [`ResolvedUiDrawStream`] emission across every recorded frame `0..=max_frame` with identical
/// reproducible results on repeated runs.
pub struct InputReplay;

impl InputReplay {
    /// Replays `recording` from scratch atop a freshly built scene and returns one
    /// [`UiReplayStepReport`] per frame `0..=recording.last_frame()`.
    ///
    /// # Errors
    /// Returns [`UiReplayError`] if `recording` fails validation.
    pub fn run(
        recording: &UiInputRecording,
        measurer: &dyn UiTextMeasurer,
        setup_scene: impl FnOnce(&mut UiTestDriver) -> Entity,
    ) -> Result<Vec<UiReplayStepReport>, UiReplayError> {
        recording.validate()?;
        let mut driver =
            UiTestDriver::new(recording.initial_viewport[0], recording.initial_viewport[1]);
        driver.set_safe_area(recording.initial_safe_area);
        driver.set_dpi_scale(recording.initial_dpi_scale);
        driver.set_default_direction(recording.initial_direction);
        let canvas = setup_scene(&mut driver);

        // Initial frame 0 layout baseline ensures pointer hit tests during frame 0 target real bounds.
        let _ = driver.step_layout(canvas, measurer);

        let total_frames = recording.last_frame();
        let mut reports = Vec::with_capacity(usize::try_from(total_frames + 1).unwrap_or(1));
        let mut cursor = 0_usize;
        let mut hovered: Option<Entity> = None;
        let mut pressed: Option<Entity> = None;

        for frame in 0..=total_frames {
            let mut applied_events = 0_usize;
            let mut latest_hit = hovered.map(|e| e.to_bits().get());

            while cursor < recording.events.len() && recording.events[cursor].frame == frame {
                let event = &recording.events[cursor];
                apply_recorded_event(
                    &mut driver,
                    canvas,
                    measurer,
                    &event.kind,
                    &mut hovered,
                    &mut pressed,
                    &mut latest_hit,
                );
                cursor += 1;
                applied_events += 1;
            }

            let solved = driver.step_layout(canvas, measurer).clone();
            let states = build_interaction_map(&solved, hovered, pressed);
            let draw_stream = build_resolved_draw_stream(
                driver.world(),
                &solved,
                &UiDrawStreamContext {
                    text_measurer: measurer,
                    interaction_states: Some(&states),
                    resolved_styles: None,
                    text_animators: None,
                    reduce_motion: false,
                    pseudo_localization: false,
                    image_extents: None,
                    icon_textures: None,
                    action_icon_textures: None,
                    particle_pools: None,
                    max_particles_budget: 1024,
                    ime_preedit: None,
                },
            );
            let layout_tree = LayoutTreeSnapshot::from_solved(driver.world(), &solved);
            let snapshot = UiGoldenSnapshot::seal(frame, layout_tree, draw_stream, *driver.stats());
            reports.push(UiReplayStepReport {
                frame,
                applied_events,
                hit_entity_bits: latest_hit,
                snapshot,
            });
        }

        Ok(reports)
    }

    /// Convenience helper replaying `recording` and returning solely the final frame's
    /// [`UiGoldenSnapshot`].
    ///
    /// # Errors
    /// Propagates [`UiReplayError`] from [`Self::run`].
    pub fn run_final_snapshot(
        recording: &UiInputRecording,
        measurer: &dyn UiTextMeasurer,
        setup_scene: impl FnOnce(&mut UiTestDriver) -> Entity,
    ) -> Result<UiGoldenSnapshot, UiReplayError> {
        let mut reports = Self::run(recording, measurer, setup_scene)?;
        reports
            .pop()
            .map(|r| r.snapshot)
            .ok_or(UiReplayError::InvalidNumericPayload("empty replay frames"))
    }
}

fn validate_event_kind(kind: &UiRecordedInputKind) -> Result<(), UiReplayError> {
    match kind {
        UiRecordedInputKind::SetViewportSize { width, height } => {
            if !width.is_finite() || !height.is_finite() || *width < 0.0 || *height < 0.0 {
                return Err(UiReplayError::InvalidNumericPayload("SetViewportSize"));
            }
        }
        UiRecordedInputKind::SetDpiScale { dpi_scale } => {
            if !dpi_scale.is_finite() || *dpi_scale <= 0.0 {
                return Err(UiReplayError::InvalidNumericPayload("SetDpiScale"));
            }
        }
        UiRecordedInputKind::SetSafeArea { safe_area } => {
            if !safe_area.left.is_finite()
                || !safe_area.top.is_finite()
                || !safe_area.right.is_finite()
                || !safe_area.bottom.is_finite()
            {
                return Err(UiReplayError::InvalidNumericPayload("SetSafeArea"));
            }
        }
        UiRecordedInputKind::PointerMove { pointer }
        | UiRecordedInputKind::PointerDown { pointer, .. }
        | UiRecordedInputKind::PointerUp { pointer, .. } => {
            if !pointer[0].is_finite() || !pointer[1].is_finite() {
                return Err(UiReplayError::InvalidNumericPayload("pointer"));
            }
        }
        UiRecordedInputKind::SetElementOffset {
            anchored_position, ..
        } => {
            if !anchored_position[0].is_finite() || !anchored_position[1].is_finite() {
                return Err(UiReplayError::InvalidNumericPayload("anchored_position"));
            }
        }
        UiRecordedInputKind::SetProgressValue { value, .. }
        | UiRecordedInputKind::SetSliderValue { value, .. } => {
            if !value.is_finite() {
                return Err(UiReplayError::InvalidNumericPayload("scalar value"));
            }
        }
        UiRecordedInputKind::SetDirection { .. }
        | UiRecordedInputKind::SetElementVisible { .. }
        | UiRecordedInputKind::SetCheckboxChecked { .. }
        | UiRecordedInputKind::SetButtonEnabled { .. }
        | UiRecordedInputKind::SetTextContent { .. } => {}
    }
    Ok(())
}

fn apply_recorded_event(
    driver: &mut UiTestDriver,
    canvas: Entity,
    measurer: &dyn UiTextMeasurer,
    kind: &UiRecordedInputKind,
    hovered: &mut Option<Entity>,
    pressed: &mut Option<Entity>,
    latest_hit: &mut Option<u64>,
) {
    match kind {
        UiRecordedInputKind::SetViewportSize { width, height } => {
            driver.set_viewport_size(width.max(0.0), height.max(0.0));
            let _ = driver.mark_dirty(canvas, UiDirtyFlags::all(), DirtyReason::CanvasScaleChanged);
        }
        UiRecordedInputKind::SetSafeArea { safe_area } => {
            driver.set_safe_area(*safe_area);
            let _ = driver.mark_dirty(canvas, UiDirtyFlags::all(), DirtyReason::ConstraintChanged);
        }
        UiRecordedInputKind::SetDpiScale { dpi_scale } => {
            if dpi_scale.is_finite() && *dpi_scale > 0.0 {
                driver.set_dpi_scale(*dpi_scale);
                let _ =
                    driver.mark_dirty(canvas, UiDirtyFlags::all(), DirtyReason::CanvasScaleChanged);
            }
        }
        UiRecordedInputKind::SetDirection { direction } => {
            driver.set_default_direction(*direction);
            let _ = driver.mark_dirty(canvas, UiDirtyFlags::all(), DirtyReason::TextChanged);
        }
        UiRecordedInputKind::PointerMove { pointer } => {
            let hit = driver.hit_test(*pointer);
            *hovered = hit;
            *latest_hit = hit.map(|e| e.to_bits().get());
        }
        UiRecordedInputKind::PointerDown { pointer, .. } => {
            let _ = driver.step_layout(canvas, measurer);
            let hit = driver.hit_test(*pointer);
            *hovered = hit;
            *pressed = hit;
            *latest_hit = hit.map(|e| e.to_bits().get());
        }
        UiRecordedInputKind::PointerUp { pointer, .. } => {
            let _ = driver.step_layout(canvas, measurer);
            let hit = driver.hit_test(*pointer);
            if let (Some(p), Some(h)) = (*pressed, hit)
                && p == h
                && driver
                    .world_mut()
                    .mutate::<UiCheckbox, _>(h, |cb| cb.is_checked = !cb.is_checked)
                    .is_ok()
            {
                let _ = driver.mark_dirty(
                    h,
                    UiDirtyFlags {
                        paint_dirty: true,
                        semantics_dirty: true,
                        ..UiDirtyFlags::clean()
                    },
                    DirtyReason::StyleChanged,
                );
            }
            *pressed = None;
            *hovered = hit;
            *latest_hit = hit.map(|e| e.to_bits().get());
        }
        UiRecordedInputKind::SetElementVisible { target, visible } => {
            if let Some(entity) = find_entity_by_guid(driver.world(), *target)
                && driver
                    .world_mut()
                    .mutate::<UiElement, _>(entity, |elem| elem.visible = *visible)
                    .is_ok()
            {
                let _ = driver.mark_dirty(entity, UiDirtyFlags::all(), DirtyReason::StyleChanged);
            }
        }
        UiRecordedInputKind::SetElementOffset {
            target,
            anchored_position,
        } => {
            if let Some(entity) = find_entity_by_guid(driver.world(), *target)
                && driver
                    .world_mut()
                    .mutate::<UiElement, _>(entity, |elem| {
                        elem.anchored_position = *anchored_position;
                    })
                    .is_ok()
            {
                let _ =
                    driver.mark_dirty(entity, UiDirtyFlags::all(), DirtyReason::TransformChanged);
            }
        }
        UiRecordedInputKind::SetProgressValue { target, value } => {
            if let Some(entity) = find_entity_by_guid(driver.world(), *target)
                && driver
                    .world_mut()
                    .mutate::<UiProgressBar, _>(entity, |bar| bar.value = *value)
                    .is_ok()
            {
                let _ = driver.mark_dirty(entity, UiDirtyFlags::all(), DirtyReason::StyleChanged);
            }
        }
        UiRecordedInputKind::SetSliderValue { target, value } => {
            if let Some(entity) = find_entity_by_guid(driver.world(), *target)
                && driver
                    .world_mut()
                    .mutate::<UiSlider, _>(entity, |slider| slider.value = *value)
                    .is_ok()
            {
                let _ = driver.mark_dirty(entity, UiDirtyFlags::all(), DirtyReason::StyleChanged);
            }
        }
        UiRecordedInputKind::SetCheckboxChecked { target, checked } => {
            if let Some(entity) = find_entity_by_guid(driver.world(), *target)
                && driver
                    .world_mut()
                    .mutate::<UiCheckbox, _>(entity, |cb| cb.is_checked = *checked)
                    .is_ok()
            {
                let _ = driver.mark_dirty(entity, UiDirtyFlags::all(), DirtyReason::StyleChanged);
            }
        }
        UiRecordedInputKind::SetButtonEnabled { target, enabled } => {
            if let Some(entity) = find_entity_by_guid(driver.world(), *target)
                && driver
                    .world_mut()
                    .mutate::<UiButton, _>(entity, |btn| btn.is_enabled = *enabled)
                    .is_ok()
            {
                let _ = driver.mark_dirty(entity, UiDirtyFlags::all(), DirtyReason::StyleChanged);
            }
        }
        UiRecordedInputKind::SetTextContent { target, text } => {
            if let Some(entity) = find_entity_by_guid(driver.world(), *target)
                && driver
                    .world_mut()
                    .mutate::<UiText, _>(entity, |txt| txt.text.clone_from(text))
                    .is_ok()
            {
                let _ = driver.mark_dirty(entity, UiDirtyFlags::all(), DirtyReason::TextChanged);
            }
        }
    }
}

fn find_entity_by_guid(world: &World, guid: EntityGuid) -> Option<Entity> {
    world
        .query::<(Entity, &EntityGuid)>()
        .iter()
        .find(|(_, candidate)| **candidate == guid)
        .map(|(entity, _)| entity)
}

fn build_interaction_map(
    layout: &ae_ui_core::layout_solver::SolvedCanvasLayout,
    hovered: Option<Entity>,
    pressed: Option<Entity>,
) -> BTreeMap<Entity, UiInteractionState> {
    let mut map = BTreeMap::new();
    for &entity in layout.ordered_entities() {
        let is_hovered = hovered == Some(entity);
        let is_pressed = pressed == Some(entity);
        if is_hovered || is_pressed {
            map.insert(
                entity,
                UiInteractionState {
                    hovered: is_hovered,
                    pressed: is_pressed,
                    ..Default::default()
                },
            );
        }
    }
    map
}
