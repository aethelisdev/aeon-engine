// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-finger `pointer_id` touch contact tracker and deterministic `Pinch`, `Swipe`,
//! `LongPress`, and `Tap` gesture recognizer.

use crate::navigation::UiNavDirection;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Lifecycle phase of a tracked multi-touch pointer contact.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiTouchPhase {
    /// Finger or stylus contact began at `pos`.
    Down,
    /// Active contact moved to `pos`.
    Move,
    /// Contact lifted normally at `pos`.
    Up,
    /// Contact aborted by OS/focus loss cleanly without triggering `Tap` or `Swipe`.
    Cancel,
}

/// Headless pointer contact sample keyed cleanly by platform `pointer_id`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiTouchPointerSample {
    /// Unique finger/pointer contact ID.
    pub pointer_id: u64,
    /// Contact phase.
    pub phase: UiTouchPhase,
    /// Screen-space logical coordinates `[x, y]`.
    pub pos: [f32; 2],
}

/// Threshold parameters governing tap slop, long-press hold, swipe velocity, and pinch sensitivity.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiGestureConfig {
    /// Maximum drift radius (px) permitted while still counting as stationary `Tap`/`LongPress`.
    pub tap_max_distance_px: f32,
    /// Minimum stationary hold duration (seconds) before emitting [`UiGestureEvent::LongPress`].
    pub long_press_sec: f32,
    /// Minimum displacement (px) required for a directional [`UiGestureEvent::Swipe`].
    pub swipe_min_distance_px: f32,
    /// Minimum average release speed (`px/s`) required for a [`UiGestureEvent::Swipe`].
    pub swipe_min_velocity_px_per_sec: f32,
    /// Minimum two-finger distance change (px) needed to initiate [`UiGestureEvent::PinchStart`].
    pub pinch_activation_delta_px: f32,
}

impl Default for UiGestureConfig {
    fn default() -> Self {
        Self {
            tap_max_distance_px: 12.0,
            long_press_sec: 0.5,
            swipe_min_distance_px: 48.0,
            swipe_min_velocity_px_per_sec: 120.0,
            pinch_activation_delta_px: 6.0,
        }
    }
}

/// High-level multi-touch gesture event emitted deterministically by [`MultiTouchGestureRecognizer`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiGestureEvent {
    /// Quick single-finger touch released within `tap_max_distance_px` without firing `LongPress`.
    Tap {
        /// Pointer contact ID.
        pointer_id: u64,
        /// Contact release coordinates `[x, y]`.
        pos: [f32; 2],
    },
    /// Stationary finger held past `long_press_sec`.
    LongPress {
        /// Pointer contact ID.
        pointer_id: u64,
        /// Contact coordinates `[x, y]`.
        pos: [f32; 2],
        /// Elapsed stationary hold time in seconds.
        duration_sec: f32,
    },
    /// Fast directional single-finger flick released past `swipe_min_distance_px`.
    Swipe {
        /// Pointer contact ID.
        pointer_id: u64,
        /// Touch start coordinates `[x, y]`.
        start_pos: [f32; 2],
        /// Touch release coordinates `[x, y]`.
        end_pos: [f32; 2],
        /// Dominant cardinal direction along the swipe vector.
        direction: UiNavDirection,
        /// Net displacement `[dx, dy]`.
        delta: [f32; 2],
        /// Average speed magnitude (`px/s`).
        velocity_px_per_sec: f32,
    },
    /// Two active fingers initiated a multi-touch pinch/zoom gesture.
    PinchStart {
        /// Ordered `[first, second]` finger `pointer_id` pair.
        pointer_ids: [u64; 2],
        /// Midpoint `[x, y]` between both fingers.
        center: [f32; 2],
        /// Baseline Euclidean separation between both fingers in pixels.
        initial_span_px: f32,
    },
    /// Continuous two-finger pinch scale, midpoint, and twist angle delta.
    PinchUpdate {
        /// Ordered `[first, second]` finger `pointer_id` pair.
        pointer_ids: [u64; 2],
        /// Updated midpoint `[x, y]` between both fingers.
        center: [f32; 2],
        /// Cumulative scale factor relative to `initial_span_px`.
        scale_factor: f32,
        /// Incremental multiplicative scale step since the previous pinch sample.
        delta_scale: f32,
        /// Incremental twist rotation delta in radians.
        rotation_delta_rad: f32,
    },
    /// Active pinch pair terminated because one or both fingers lifted/cancelled.
    PinchEnd {
        /// Ordered `[first, second]` finger `pointer_id` pair.
        pointer_ids: [u64; 2],
        /// Final midpoint `[x, y]` prior to lift.
        center: [f32; 2],
        /// Final cumulative scale factor.
        final_scale_factor: f32,
    },
}

/// Per-pointer runtime state tracked internally by [`MultiTouchGestureRecognizer`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveTouchSlot {
    /// OS pointer/finger identifier.
    pub pointer_id: u64,
    /// Touch-down position `[x, y]`.
    pub start_pos: [f32; 2],
    /// Current contact position `[x, y]`.
    pub pos: [f32; 2],
    /// Elapsed active duration since [`UiTouchPhase::Down`] in seconds.
    pub elapsed_sec: f32,
    /// Maximum Euclidean excursion from [`Self::start_pos`] observed during this contact.
    pub max_displacement_px: f32,
    /// `true` once stationary `LongPress` fired for this contact.
    pub long_press_fired: bool,
    /// `true` if this finger participated in a multi-touch pinch (suppresses accidental tap/swipe).
    pub consumed_by_pinch: bool,
}

#[derive(Debug, Clone, Copy)]
struct ActivePinchState {
    pointer_ids: [u64; 2],
    initial_span_px: f32,
    last_scale: f32,
    last_angle_rad: f32,
    last_center: [f32; 2],
    emitted_start: bool,
}

/// Deterministic multi-finger touch recognizer supporting independent per-`pointer_id` tracking
/// alongside `Pinch`, `Swipe`, `LongPress`, and `Tap` gestures.
#[derive(Debug, Clone)]
pub struct MultiTouchGestureRecognizer {
    config: UiGestureConfig,
    contacts: BTreeMap<u64, ActiveTouchSlot>,
    active_pinch: Option<ActivePinchState>,
}

impl Default for MultiTouchGestureRecognizer {
    fn default() -> Self {
        Self::new(UiGestureConfig::default())
    }
}

impl MultiTouchGestureRecognizer {
    /// Creates a new gesture recognizer configured by `config`.
    #[must_use]
    pub const fn new(config: UiGestureConfig) -> Self {
        Self {
            config,
            contacts: BTreeMap::new(),
            active_pinch: None,
        }
    }

    /// Returns currently held touch contacts sorted deterministically by `pointer_id`.
    #[must_use]
    pub fn active_contacts(&self) -> &BTreeMap<u64, ActiveTouchSlot> {
        &self.contacts
    }

    /// Returns count of currently active fingers.
    #[must_use]
    pub fn active_count(&self) -> usize {
        self.contacts.len()
    }

    /// Processes a single pointer sample and appends emitted [`UiGestureEvent`]s into `out`.
    ///
    /// Ignores samples carrying `NaN`/infinite coordinates safely without corrupting ongoing touches.
    pub fn process_pointer(&mut self, sample: UiTouchPointerSample, out: &mut Vec<UiGestureEvent>) {
        if !sample.pos[0].is_finite() || !sample.pos[1].is_finite() {
            return;
        }
        match sample.phase {
            UiTouchPhase::Down => {
                self.contacts.insert(
                    sample.pointer_id,
                    ActiveTouchSlot {
                        pointer_id: sample.pointer_id,
                        start_pos: sample.pos,
                        pos: sample.pos,
                        elapsed_sec: 0.0,
                        max_displacement_px: 0.0,
                        long_press_fired: false,
                        consumed_by_pinch: false,
                    },
                );
                self.evaluate_pinch_transition(out);
            }
            UiTouchPhase::Move => {
                if let Some(slot) = self.contacts.get_mut(&sample.pointer_id) {
                    slot.pos = sample.pos;
                    let dist = distance_px(slot.start_pos, sample.pos);
                    if dist > slot.max_displacement_px {
                        slot.max_displacement_px = dist;
                    }
                }
                self.evaluate_pinch_transition(out);
            }
            UiTouchPhase::Up => {
                self.finish_pinch_if_involved(sample.pointer_id, out);
                if let Some(slot) = self.contacts.remove(&sample.pointer_id) {
                    self.emit_release_gesture(&slot, out);
                }
            }
            UiTouchPhase::Cancel => {
                self.finish_pinch_if_involved(sample.pointer_id, out);
                self.contacts.remove(&sample.pointer_id);
            }
        }
    }

    /// Advances active contact durations by `dt_sec` and emits [`UiGestureEvent::LongPress`]
    /// for stationary contacts exceeding `long_press_sec`.
    pub fn advance_time(&mut self, dt_sec: f32, out: &mut Vec<UiGestureEvent>) {
        if !dt_sec.is_finite() || dt_sec <= 0.0 {
            return;
        }
        let tap_slop = self.config.tap_max_distance_px.max(0.0);
        let long_sec = self.config.long_press_sec.max(0.05);
        let is_pinching = self.active_pinch.as_ref().is_some_and(|p| p.emitted_start);

        for slot in self.contacts.values_mut() {
            slot.elapsed_sec += dt_sec;
            if !slot.long_press_fired
                && !slot.consumed_by_pinch
                && !is_pinching
                && slot.max_displacement_px <= tap_slop
                && slot.elapsed_sec >= long_sec
            {
                slot.long_press_fired = true;
                out.push(UiGestureEvent::LongPress {
                    pointer_id: slot.pointer_id,
                    pos: slot.pos,
                    duration_sec: slot.elapsed_sec,
                });
            }
        }
    }

    fn emit_release_gesture(&self, slot: &ActiveTouchSlot, out: &mut Vec<UiGestureEvent>) {
        if slot.consumed_by_pinch || slot.long_press_fired {
            return;
        }
        let dx = slot.pos[0] - slot.start_pos[0];
        let dy = slot.pos[1] - slot.start_pos[1];
        let end_dist = (dx * dx + dy * dy).sqrt();
        let tap_slop = self.config.tap_max_distance_px.max(0.0);

        if slot.max_displacement_px <= tap_slop && end_dist <= tap_slop {
            out.push(UiGestureEvent::Tap {
                pointer_id: slot.pointer_id,
                pos: slot.pos,
            });
            return;
        }

        let min_dist = self.config.swipe_min_distance_px.max(1.0);
        let velocity = if slot.elapsed_sec > 1e-4 {
            end_dist / slot.elapsed_sec
        } else {
            end_dist * 60.0
        };
        if end_dist >= min_dist && velocity >= self.config.swipe_min_velocity_px_per_sec {
            let direction = if dx.abs() >= dy.abs() {
                if dx >= 0.0 {
                    UiNavDirection::Right
                } else {
                    UiNavDirection::Left
                }
            } else if dy >= 0.0 {
                UiNavDirection::Down
            } else {
                UiNavDirection::Up
            };
            out.push(UiGestureEvent::Swipe {
                pointer_id: slot.pointer_id,
                start_pos: slot.start_pos,
                end_pos: slot.pos,
                direction,
                delta: [dx, dy],
                velocity_px_per_sec: velocity,
            });
        }
    }

    fn evaluate_pinch_transition(&mut self, out: &mut Vec<UiGestureEvent>) {
        if self.contacts.len() < 2 {
            return;
        }
        let mut iter = self.contacts.keys().copied();
        let (Some(id_a), Some(id_b)) = (iter.next(), iter.next()) else {
            return;
        };
        let (Some(slot_a), Some(slot_b)) = (self.contacts.get(&id_a), self.contacts.get(&id_b))
        else {
            return;
        };

        let span = distance_px(slot_a.pos, slot_b.pos).max(1.0);
        let center = [
            (slot_a.pos[0] + slot_b.pos[0]) * 0.5,
            (slot_a.pos[1] + slot_b.pos[1]) * 0.5,
        ];
        let angle = (slot_b.pos[1] - slot_a.pos[1]).atan2(slot_b.pos[0] - slot_a.pos[0]);

        match self.active_pinch.as_mut() {
            Some(pinch) if pinch.pointer_ids == [id_a, id_b] => {
                let scale_factor = (span / pinch.initial_span_px).clamp(0.05, 20.0);
                if !pinch.emitted_start
                    && (span - pinch.initial_span_px).abs()
                        >= self.config.pinch_activation_delta_px.max(0.0)
                {
                    pinch.emitted_start = true;
                    out.push(UiGestureEvent::PinchStart {
                        pointer_ids: pinch.pointer_ids,
                        center,
                        initial_span_px: pinch.initial_span_px,
                    });
                    if let Some(a) = self.contacts.get_mut(&id_a) {
                        a.consumed_by_pinch = true;
                    }
                    if let Some(b) = self.contacts.get_mut(&id_b) {
                        b.consumed_by_pinch = true;
                    }
                }
                if let Some(pinch_ref) = self.active_pinch.as_mut()
                    && pinch_ref.emitted_start
                {
                    let delta_scale = scale_factor / pinch_ref.last_scale.max(1e-4);
                    let rot_delta = wrap_angle_pi(angle - pinch_ref.last_angle_rad);
                    pinch_ref.last_scale = scale_factor;
                    pinch_ref.last_angle_rad = angle;
                    pinch_ref.last_center = center;
                    out.push(UiGestureEvent::PinchUpdate {
                        pointer_ids: pinch_ref.pointer_ids,
                        center,
                        scale_factor,
                        delta_scale,
                        rotation_delta_rad: rot_delta,
                    });
                }
            }
            _ => {
                self.active_pinch = Some(ActivePinchState {
                    pointer_ids: [id_a, id_b],
                    initial_span_px: span,
                    last_scale: 1.0,
                    last_angle_rad: angle,
                    last_center: center,
                    emitted_start: false,
                });
            }
        }
    }

    fn finish_pinch_if_involved(&mut self, pointer_id: u64, out: &mut Vec<UiGestureEvent>) {
        if let Some(pinch) = self.active_pinch
            && (pinch.pointer_ids[0] == pointer_id || pinch.pointer_ids[1] == pointer_id)
        {
            if pinch.emitted_start {
                out.push(UiGestureEvent::PinchEnd {
                    pointer_ids: pinch.pointer_ids,
                    center: pinch.last_center,
                    final_scale_factor: pinch.last_scale,
                });
            }
            self.active_pinch = None;
        }
    }
}

#[inline]
fn distance_px(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn wrap_angle_pi(mut delta: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    while delta > PI {
        delta -= TAU;
    }
    while delta < -PI {
        delta += TAU;
    }
    delta
}
