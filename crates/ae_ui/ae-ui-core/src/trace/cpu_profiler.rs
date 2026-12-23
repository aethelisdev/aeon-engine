// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic per-widget CPU microsecond profiler for layout, style cascade, binding,
//! draw-stream emission, and event dispatch phases.
//!
//! All durations accept explicit `f64` microsecond inputs so headless tests stay 100%
//! deterministic without relying on wall-clock timers, while runtime hosts can convert
//! [`std::time::Duration`] via [`UiCpuProfiler::record_phase_duration`].

use ae_ecs::Entity;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::time::Duration;

/// Pipeline phase bucket attributed to a single UI entity inside [`UiCpuProfiler`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum UiWidgetCostPhase {
    /// Layout solving (`taffy` intrinsic measure, flex/grid, or anchored rect solve).
    Layout,
    /// Stylesheet cascade evaluation and token resolution.
    StyleCascade,
    /// MVVM binding evaluation and converter execution.
    Binding,
    /// Painter-ordered draw command stream emission.
    DrawEmit,
    /// DOM hit-test and event propagation dispatch.
    EventDispatch,
}

/// Accumulated microsecond CPU cost breakdown recorded for one UI entity during a frame.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UiWidgetCpuCost {
    /// Microseconds spent solving layout for this widget.
    pub layout_us: f64,
    /// Microseconds spent evaluating stylesheet cascade rules.
    pub style_us: f64,
    /// Microseconds spent evaluating reactive bindings.
    pub binding_us: f64,
    /// Microseconds spent emitting draw commands.
    pub draw_emit_us: f64,
    /// Microseconds spent dispatching DOM/interaction events.
    pub event_us: f64,
    /// Number of phase timing samples recorded for this widget in the current frame.
    pub sample_count: u32,
}

impl UiWidgetCpuCost {
    /// Adds a sanitized non-negative microsecond sample to `phase`.
    pub fn add_phase_us(&mut self, phase: UiWidgetCostPhase, duration_us: f64) {
        let clean = sanitize_non_negative_us(duration_us);
        match phase {
            UiWidgetCostPhase::Layout => self.layout_us += clean,
            UiWidgetCostPhase::StyleCascade => self.style_us += clean,
            UiWidgetCostPhase::Binding => self.binding_us += clean,
            UiWidgetCostPhase::DrawEmit => self.draw_emit_us += clean,
            UiWidgetCostPhase::EventDispatch => self.event_us += clean,
        }
        self.sample_count = self.sample_count.saturating_add(1);
    }

    /// Returns the summed CPU duration across all phases in microseconds.
    #[must_use]
    pub fn total_us(&self) -> f64 {
        self.layout_us + self.style_us + self.binding_us + self.draw_emit_us + self.event_us
    }
}

/// Per-frame CPU profiler aggregating deterministic microsecond costs per UI entity.
#[derive(Debug, Clone, Default)]
pub struct UiCpuProfiler {
    entries: BTreeMap<u64, UiWidgetCpuCost>,
}

impl UiCpuProfiler {
    /// Creates an empty per-widget CPU profiler.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all per-entity timings for the start of a new frame.
    pub fn reset_frame(&mut self) {
        self.entries.clear();
    }

    /// Records an explicit microsecond duration for `(entity, phase)`.
    ///
    /// Negative or non-finite (`NaN`, `inf`) durations are clamped to `0.0`.
    pub fn record_phase_us(&mut self, entity: Entity, phase: UiWidgetCostPhase, duration_us: f64) {
        self.entries
            .entry(entity.to_bits().get())
            .or_default()
            .add_phase_us(phase, duration_us);
    }

    /// Converts a measured [`Duration`] into microseconds and records it for `(entity, phase)`.
    pub fn record_phase_duration(
        &mut self,
        entity: Entity,
        phase: UiWidgetCostPhase,
        duration: Duration,
    ) {
        self.record_phase_us(entity, phase, duration.as_secs_f64() * 1_000_000.0);
    }

    /// Returns the recorded cost breakdown for `entity`, if any sample exists this frame.
    #[must_use]
    pub fn cost_for(&self, entity: Entity) -> Option<&UiWidgetCpuCost> {
        self.entries.get(&entity.to_bits().get())
    }

    /// Returns the number of distinct UI entities profiled during the current frame.
    #[must_use]
    pub fn recorded_entity_count(&self) -> usize {
        self.entries.len()
    }

    /// Returns the total summed CPU cost across all profiled entities in microseconds.
    #[must_use]
    pub fn total_frame_us(&self) -> f64 {
        self.entries.values().map(UiWidgetCpuCost::total_us).sum()
    }

    /// Returns up to `limit` costliest `(entity_bits, cost)` entries ordered descending by
    /// [`UiWidgetCpuCost::total_us`] with deterministic ascending `entity_bits` tie-breaking.
    #[must_use]
    pub fn top_costliest(&self, limit: usize) -> Vec<(u64, UiWidgetCpuCost)> {
        if limit == 0 || self.entries.is_empty() {
            return Vec::new();
        }
        let mut ranked: Vec<(u64, UiWidgetCpuCost)> =
            self.entries.iter().map(|(&id, &cost)| (id, cost)).collect();
        ranked.sort_by(|a, b| match b.1.total_us().total_cmp(&a.1.total_us()) {
            Ordering::Equal => a.0.cmp(&b.0),
            other => other,
        });
        ranked.truncate(limit);
        ranked
    }
}

#[inline]
#[must_use]
fn sanitize_non_negative_us(duration_us: f64) -> f64 {
    if duration_us.is_finite() && duration_us > 0.0 {
        duration_us
    } else {
        0.0
    }
}
