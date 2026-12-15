// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-driven deterministic script timers (`after`, `every`, `cancel`), inter-entity signals,
//! and zero-allocation `#[aeon_sequence]` coroutine state helper.
//!
//! Because timers live on the engine `HostScheduler`, scheduled timers survive hot-reloads
//! transparently whenever the script keeps handling `ae_on_timer`.

use crate::ffi;
use crate::world::{Entity, intern};

/// Schedules a one-shot timer named `name` firing `ae_on_timer` after `delay_sec` seconds.
pub fn after(name: &str, delay_sec: f32) {
    ffi::ae_schedule_timer(intern(name), delay_sec, 0);
}

/// Schedules a repeating timer named `name` firing `ae_on_timer` every `interval_sec` seconds.
pub fn every(name: &str, interval_sec: f32) {
    ffi::ae_schedule_timer(intern(name), interval_sec, 1);
}

/// Cancels any active one-shot or repeating timer named `name`.
pub fn cancel(name: &str) {
    ffi::ae_cancel_timer(intern(name));
}

/// Sends a typed float4 gameplay signal `signal_name` to `target` entity (`Entity::NULL` = broadcast).
pub fn send_signal(target: impl Into<Entity>, signal_name: &str, payload: [f32; 4]) {
    ffi::ae_send_signal(
        target.into().0,
        intern(signal_name),
        payload[0],
        payload[1],
        payload[2],
        payload[3],
    );
}

/// Subscribes this script attachment to receive broadcast signals matching `signal_name`.
pub fn subscribe_signal(signal_name: &str) {
    ffi::ae_subscribe_signal(intern(signal_name));
}

/// Unsubscribes this script attachment from `signal_name`.
pub fn unsubscribe_signal(signal_name: &str) {
    ffi::ae_unsubscribe_signal(intern(signal_name));
}

/// Compact `Copy` state tracker backing functions annotated with `#[aeon_sequence]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SequenceState {
    step: u32,
    active: bool,
}

impl SequenceState {
    /// Creates an idle sequence state at step `0`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            step: 0,
            active: false,
        }
    }

    /// Starts or resets the sequence to step `0` (`active = true`).
    pub fn begin(&mut self) {
        self.step = 0;
        self.active = true;
    }

    /// Returns the current 0-based stage index.
    #[must_use]
    pub const fn step(self) -> u32 {
        self.step
    }

    /// Returns `true` while awaiting a pending `wait(...)` timer callback.
    #[must_use]
    pub const fn is_active(self) -> bool {
        self.active
    }

    /// Advances internal stage counter prior to scheduling the next host timer.
    pub fn set_step(&mut self, next_step: u32) {
        self.step = next_step;
        self.active = true;
    }

    /// Checks whether an incoming `ae_on_timer(timer_sym)` callback matches an active sequence.
    #[must_use]
    pub fn matches_timer(&self, timer_sym: u32, timer_name: &str) -> bool {
        self.active && timer_sym == intern(timer_name)
    }

    /// Marks the sequence completed (`active = false`, `step = 0`).
    pub fn finish(&mut self) {
        self.step = 0;
        self.active = false;
    }
}
