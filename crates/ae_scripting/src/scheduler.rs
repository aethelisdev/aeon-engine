// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic script scheduling order, host-owned countdown timers preserving continuity
//! across hot-reloads, and cross-language signal queuing.

use crate::symbols::SymbolId;
use std::collections::{HashMap, HashSet};

/// Composite sort key guaranteeing deterministic cross-entity and intra-stack script order.
///
/// Ordered lexicographically by `(execution_order, entity_bits, stack_index)` so lower
/// `execution_order` scripts run first across the world, ties break by stable entity handle bits,
/// and attachments on the same entity respect stack index order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ScriptScheduleKey {
    /// Global priority tier (`i32::MIN..=i32::MAX`, default `0`).
    pub execution_order: i32,
    /// Packed `Entity::to_bits().get()` identifier breaking cross-entity ties deterministically.
    pub entity_bits: u64,
    /// Zero-based index inside the entity's [`ae_plugin_api::ScriptStack`].
    pub stack_index: usize,
}

/// Host-owned timer entry persisting across script hot-reloads without losing countdown progress.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostTimer {
    /// Owning entity bits.
    pub entity_bits: u64,
    /// Owning script attachment identifier.
    pub attachment_id: u64,
    /// Symbol identifying the timer callback token.
    pub timer_sym: SymbolId,
    /// Remaining countdown duration in seconds.
    pub remaining_sec: f32,
    /// Configured reset interval for repeating timers in seconds.
    pub interval_sec: f32,
    /// Whether this timer automatically reschedules upon firing.
    pub repeat: bool,
}

/// Fired timer ready for callback dispatch during the current frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DueTimerEvent {
    /// Target entity bits.
    pub entity_bits: u64,
    /// Target attachment identifier.
    pub attachment_id: u64,
    /// Fired timer symbol.
    pub timer_sym: SymbolId,
}

/// Cross-language gameplay signal envelope routed either to a specific entity or all subscribers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HostSignal {
    /// Entity emitting the signal (`0` for system/host origin).
    pub sender_bits: u64,
    /// Optional target entity bits (`None` broadcasts to all subscribed attachments).
    pub target_bits: Option<u64>,
    /// Signal identifier symbol.
    pub signal_sym: SymbolId,
    /// Fixed 4-float scalar/vector payload crossing WASM and Rhai boundaries with zero heap allocs.
    pub payload: [f32; 4],
}

/// Coordinates deterministic host-owned [`HostTimer`]s and [`HostSignal`] subscriptions so
/// code hot-reloads never drop active countdowns or event listeners.
#[derive(Debug, Default)]
pub struct HostScheduler {
    timers: Vec<HostTimer>,
    pending_signals: Vec<HostSignal>,
    subscriptions: HashMap<(u64, u64), HashSet<SymbolId>>,
}

impl HostScheduler {
    /// Creates an empty [`HostScheduler`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers or replaces a timer for `(entity_bits, attachment_id, timer_sym)`.
    ///
    /// Rejects non-finite, negative, or invalid-symbol timers safely. Repeating timers with
    /// non-positive intervals are clamped to non-repeating single shots.
    pub fn schedule_timer(
        &mut self,
        entity_bits: u64,
        attachment_id: u64,
        timer_sym: SymbolId,
        delay_sec: f32,
        repeat: bool,
    ) {
        if entity_bits == 0 || timer_sym.is_invalid() || !delay_sec.is_finite() || delay_sec < 0.0 {
            return;
        }
        let clean_interval = if delay_sec > 0.0 { delay_sec } else { 0.0 };
        let clean_repeat = repeat && clean_interval > 0.0;
        if let Some(existing) = self.timers.iter_mut().find(|t| {
            t.entity_bits == entity_bits
                && t.attachment_id == attachment_id
                && t.timer_sym == timer_sym
        }) {
            existing.remaining_sec = clean_interval;
            existing.interval_sec = clean_interval;
            existing.repeat = clean_repeat;
            return;
        }
        self.timers.push(HostTimer {
            entity_bits,
            attachment_id,
            timer_sym,
            remaining_sec: clean_interval,
            interval_sec: clean_interval,
            repeat: clean_repeat,
        });
    }

    /// Cancels an active timer matching `(entity_bits, attachment_id, timer_sym)`.
    pub fn cancel_timer(&mut self, entity_bits: u64, attachment_id: u64, timer_sym: SymbolId) {
        self.timers.retain(|t| {
            !(t.entity_bits == entity_bits
                && t.attachment_id == attachment_id
                && t.timer_sym == timer_sym)
        });
    }

    /// Subscribes `(entity_bits, attachment_id)` to broadcast signals matching `signal_sym`.
    ///
    /// Keyed per `(entity_bits, attachment_id)` so prefab clones sharing an `attachment_id`
    /// never clobber or purge each other's subscriptions when one entity despawns.
    pub fn subscribe_signal(&mut self, entity_bits: u64, attachment_id: u64, signal_sym: SymbolId) {
        if entity_bits == 0 || signal_sym.is_invalid() {
            return;
        }
        self.subscriptions
            .entry((entity_bits, attachment_id))
            .or_default()
            .insert(signal_sym);
    }

    /// Unsubscribes `(entity_bits, attachment_id)` from `signal_sym`.
    pub fn unsubscribe_signal(
        &mut self,
        entity_bits: u64,
        attachment_id: u64,
        signal_sym: SymbolId,
    ) {
        if let Some(set) = self.subscriptions.get_mut(&(entity_bits, attachment_id)) {
            set.remove(&signal_sym);
            if set.is_empty() {
                self.subscriptions.remove(&(entity_bits, attachment_id));
            }
        }
    }

    /// Returns `true` when `(entity_bits, attachment_id)` is subscribed to broadcast signals of
    /// type `signal_sym`.
    #[must_use]
    pub fn is_subscribed(
        &self,
        entity_bits: u64,
        attachment_id: u64,
        signal_sym: SymbolId,
    ) -> bool {
        self.subscriptions
            .get(&(entity_bits, attachment_id))
            .is_some_and(|set| set.contains(&signal_sym))
    }

    /// Enqueues a targeted or broadcast signal onto the host queue.
    pub fn push_signal(&mut self, signal: HostSignal) {
        if signal.signal_sym.is_invalid() {
            return;
        }
        self.pending_signals.push(signal);
    }

    /// Advances all active host timers by `dt` seconds and returns timers due this frame.
    ///
    /// Removes expired one-shot timers and wraps repeating timers deterministically. Ignores
    /// non-finite or non-positive `dt`.
    pub fn advance_timers(&mut self, dt: f32) -> Vec<DueTimerEvent> {
        if !dt.is_finite() || dt < 0.0 || self.timers.is_empty() {
            return Vec::new();
        }
        let mut due = Vec::new();
        let mut idx = 0;
        while idx < self.timers.len() {
            let timer = &mut self.timers[idx];
            timer.remaining_sec -= dt;
            if timer.remaining_sec <= 0.0 {
                due.push(DueTimerEvent {
                    entity_bits: timer.entity_bits,
                    attachment_id: timer.attachment_id,
                    timer_sym: timer.timer_sym,
                });
                if timer.repeat && timer.interval_sec > 0.0 {
                    timer.remaining_sec += timer.interval_sec;
                    if timer.remaining_sec <= 0.0 {
                        timer.remaining_sec = timer.interval_sec;
                    }
                    idx += 1;
                } else {
                    self.timers.swap_remove(idx);
                }
            } else {
                idx += 1;
            }
        }
        due.sort_by_key(|d| (d.entity_bits, d.attachment_id, d.timer_sym.0));
        due
    }

    /// Drains all currently queued signals in FIFO order.
    pub fn drain_signals(&mut self) -> Vec<HostSignal> {
        std::mem::take(&mut self.pending_signals)
    }

    /// Removes timers and signal subscriptions belonging to a despawned entity or removed attachment.
    pub fn remove_attachment(&mut self, entity_bits: u64, attachment_id: u64) {
        self.timers
            .retain(|t| !(t.entity_bits == entity_bits && t.attachment_id == attachment_id));
        self.subscriptions.remove(&(entity_bits, attachment_id));
    }

    /// Prunes timers, signal subscriptions, and targeted pending signals belonging to any entity
    /// for which `is_alive` returns `false`, returning the total number of removed entries.
    ///
    /// Preserves broadcast signals (`target_bits == None`) and all state owned by surviving
    /// (e.g. persistent) entities.
    pub fn prune_dead_entities(&mut self, mut is_alive: impl FnMut(u64) -> bool) -> usize {
        let before_timers = self.timers.len();
        self.timers.retain(|t| is_alive(t.entity_bits));
        let removed_timers = before_timers - self.timers.len();

        let before_subs = self.subscriptions.len();
        self.subscriptions.retain(|&(bits, _), _| is_alive(bits));
        let removed_subs = before_subs - self.subscriptions.len();

        let before_signals = self.pending_signals.len();
        self.pending_signals
            .retain(|s| s.target_bits.is_none_or(&mut is_alive));
        let removed_signals = before_signals - self.pending_signals.len();

        removed_timers + removed_subs + removed_signals
    }

    /// Returns a read-only view of all active host timers (useful for diagnostics and tests).
    #[must_use]
    pub fn active_timers(&self) -> &[HostTimer] {
        &self.timers
    }

    /// Clears all timers, pending signals, and subscriptions on `Play -> Edit` transitions.
    pub fn clear(&mut self) {
        self.timers.clear();
        self.pending_signals.clear();
        self.subscriptions.clear();
    }
}
