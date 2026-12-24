// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified live UI debugger state aggregating dirty-flag provenance, stylesheet cascade
//! traces, binding diagnostics, DOM event propagation history, hit-test/touch-slop probes,
//! and per-widget CPU microsecond timings across `ae-ui-core`, `ae-ui-reactive`, and `ae-ui-flow`.

use ae_ecs::{Entity, World};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use ae_ui_core::trace::{
    UiCpuProfiler, UiHitTestProbe, UiHitTestRejectReason, UiInspectorTrace, UiWidgetCostPhase,
    UiWidgetCpuCost,
};
use ae_ui_flow::events::{UiEventKind, UiEventPhase, UiEventTrace};
use ae_ui_reactive::binding::BindingDiagnostic;
use ae_ui_reactive::style::{StyleRuleOrigin, StyleSourceTrace, UiStyleEngine};
use std::collections::{BTreeMap, VecDeque};

/// Default maximum DOM event propagation traces retained in [`UiDebuggerState::recent_events`].
pub const MAX_EVENT_TRACE_HISTORY: usize = 32;

/// Concise event step summary linked to an inspected UI entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiEventStepSummary {
    /// Original target entity of the event dispatch.
    pub target: Entity,
    /// Dispatched event kind.
    pub kind: UiEventKind,
    /// Propagation phase visited on the inspected node.
    pub phase: UiEventPhase,
    /// Whether this node halted further propagation.
    pub stopped_propagation: bool,
}

/// Consolidated diagnostic snapshot returned by [`UiDebuggerState::inspect_node`].
#[derive(Debug, Clone, PartialEq)]
pub struct UiNodeDebugReport {
    /// Inspected UI entity handle.
    pub entity: Entity,
    /// Causal invalidation reasons captured for this entity.
    pub dirty_reasons: Vec<DirtyReason>,
    /// Stylesheet cascade provenance trace, when styled via [`UiStyleEngine`].
    pub style_trace: Option<StyleSourceTrace>,
    /// Accumulated per-phase microsecond CPU cost for this entity.
    pub cpu_cost: UiWidgetCpuCost,
    /// Latest hit-test probe touching this entity (visual `rect` + padded `hit_test_rect`).
    pub hit_probe: Option<UiHitTestProbe>,
    /// Global reactive binding diagnostics captured for the active frame.
    pub global_binding_diagnostics: Vec<BindingDiagnostic>,
    /// Recent DOM event steps that visited this entity (`Capture -> Target -> Bubble`).
    pub event_steps: Vec<UiEventStepSummary>,
}

/// Unified runtime UI debugger and profiler snapshot host.
///
/// Reuses authoritative trace structures from `ae-ui-core`, `ae-ui-reactive`, and `ae-ui-flow`
/// without duplicating dirty, style, binding, or event schemas.
#[derive(Debug, Clone)]
pub struct UiDebuggerState {
    /// Master toggle enabling diagnostic overlays and picking in editor tools.
    pub enabled: bool,
    /// Currently inspected runtime UI entity (`None` when unselected).
    pub selected_entity: Option<Entity>,
    /// Whether visual `rect` vs touch-slop `hit_test_rect` overlays are drawn.
    pub show_hit_test_overlay: bool,
    /// Authoritative dirty-reason and front-to-back hit-test path trace.
    pub inspector_trace: UiInspectorTrace,
    /// Per-widget microsecond CPU phase profiler.
    pub cpu_profiler: UiCpuProfiler,
    /// Latest stylesheet cascade traces keyed by `entity.to_bits().get()`.
    pub style_traces: BTreeMap<u64, StyleSourceTrace>,
    /// Frame-scoped reactive binding diagnostics.
    pub binding_diagnostics: Vec<BindingDiagnostic>,
    /// Bounded ring buffer of recent DOM event propagation traces.
    pub recent_events: VecDeque<UiEventTrace>,
    /// Per-frame layout/primitive telemetry copied from `UnifiedRuntimeUiPass`.
    pub frame_stats: ae_ui_core::UiFrameStats,
    /// Latest GPU/VRAM/draw-call/atlas-eviction budget warning messages.
    pub budget_warnings: Vec<String>,
}

impl Default for UiDebuggerState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiDebuggerState {
    /// Creates a new debugger state with overlays disabled until toggled by the user.
    #[must_use]
    pub fn new() -> Self {
        Self {
            enabled: false,
            selected_entity: None,
            show_hit_test_overlay: true,
            inspector_trace: UiInspectorTrace::new(),
            cpu_profiler: UiCpuProfiler::new(),
            style_traces: BTreeMap::new(),
            binding_diagnostics: Vec::new(),
            recent_events: VecDeque::with_capacity(MAX_EVENT_TRACE_HISTORY),
            frame_stats: ae_ui_core::UiFrameStats::default(),
            budget_warnings: Vec::new(),
        }
    }

    /// Clears all per-frame trace samples while preserving user toggle flags and selection.
    pub fn clear_frame_samples(&mut self) {
        self.inspector_trace.clear();
        self.cpu_profiler.reset_frame();
        self.style_traces.clear();
        self.binding_diagnostics.clear();
        self.recent_events.clear();
        self.frame_stats.reset_frame();
        self.budget_warnings.clear();
    }

    /// Picks the top-most visible raycast-enabled node at `pointer` and records the full
    /// front-to-back probe path in [`Self::inspector_trace`].
    ///
    /// Updates [`Self::selected_entity`] to the winning entity (or `None` on miss/non-finite input).
    pub fn pick_at(
        &mut self,
        world: &World,
        layout: &SolvedCanvasLayout,
        pointer: [f32; 2],
    ) -> Option<Entity> {
        let picked = self.inspector_trace.record_hit_test(world, layout, pointer);
        self.selected_entity = picked;
        picked
    }

    /// Captures causal [`DirtyReason`] lists from `tracker` for `entities`.
    pub fn record_dirty_snapshot(&mut self, tracker: &UiDirtyTracker, entities: &[Entity]) {
        self.inspector_trace
            .record_dirty_snapshot(tracker, entities);
    }

    /// Copies latest [`StyleSourceTrace`] records from `style_engine` for `entities`.
    pub fn record_style_traces(&mut self, style_engine: &UiStyleEngine, entities: &[Entity]) {
        self.style_traces.clear();
        for &entity in entities {
            if let Some(trace) = style_engine.trace_for(entity) {
                self.style_traces
                    .insert(entity.to_bits().get(), trace.clone());
            }
        }
    }

    /// Records a microsecond CPU sample for `(entity, phase)`.
    pub fn record_cpu_us(&mut self, entity: Entity, phase: UiWidgetCostPhase, duration_us: f64) {
        self.cpu_profiler
            .record_phase_us(entity, phase, duration_us);
    }

    /// Replaces the frame's reactive binding diagnostics list.
    pub fn set_binding_diagnostics(&mut self, diagnostics: Vec<BindingDiagnostic>) {
        self.binding_diagnostics = diagnostics;
    }

    /// Copies `diagnostics` in place into [`Self::binding_diagnostics`], preserving existing
    /// capacity to avoid per-frame vector allocations when diagnostics repeat.
    pub fn copy_binding_diagnostics_from(&mut self, diagnostics: &[BindingDiagnostic]) {
        self.binding_diagnostics.clear();
        self.binding_diagnostics.extend_from_slice(diagnostics);
    }

    /// Appends one DOM [`UiEventTrace`] into [`Self::recent_events`], evicting oldest entries
    /// once [`MAX_EVENT_TRACE_HISTORY`] is exceeded.
    pub fn push_event_trace(&mut self, trace: UiEventTrace) {
        while self.recent_events.len() >= MAX_EVENT_TRACE_HISTORY {
            self.recent_events.pop_front();
        }
        self.recent_events.push_back(trace);
    }

    /// Returns the latest [`StyleSourceTrace`] recorded for `entity`, if present.
    #[must_use]
    pub fn style_trace_for(&self, entity: Entity) -> Option<&StyleSourceTrace> {
        self.style_traces.get(&entity.to_bits().get())
    }

    /// Assembles a unified [`UiNodeDebugReport`] combining dirty causes, style provenance,
    /// CPU microsecond cost, latest hit-test probe, binding diagnostics, and event steps.
    #[must_use]
    pub fn inspect_node(&self, entity: Entity) -> UiNodeDebugReport {
        let hit_probe = self
            .inspector_trace
            .last_hit_test_path
            .iter()
            .rev()
            .find(|probe| probe.entity == entity)
            .copied();

        let mut event_steps = Vec::new();
        for ev in &self.recent_events {
            for entry in &ev.entries {
                if entry.entity == entity {
                    event_steps.push(UiEventStepSummary {
                        target: ev.target,
                        kind: ev.kind,
                        phase: entry.phase,
                        stopped_propagation: entry.stopped_propagation,
                    });
                }
            }
        }

        UiNodeDebugReport {
            entity,
            dirty_reasons: self.inspector_trace.dirty_reasons_for(entity).to_vec(),
            style_trace: self.style_trace_for(entity).cloned(),
            cpu_cost: self
                .cpu_profiler
                .cost_for(entity)
                .copied()
                .unwrap_or_default(),
            hit_probe,
            global_binding_diagnostics: self.binding_diagnostics.clone(),
            event_steps,
        }
    }
}

/// Returns a concise static display label for a [`DirtyReason`].
#[must_use]
pub const fn format_dirty_reason(reason: DirtyReason) -> &'static str {
    match reason {
        DirtyReason::InitialSpawn => "InitialSpawn",
        DirtyReason::TransformChanged => "TransformChanged",
        DirtyReason::ConstraintChanged => "ConstraintChanged",
        DirtyReason::TextChanged => "TextChanged",
        DirtyReason::HierarchyChanged => "HierarchyChanged",
        DirtyReason::StyleChanged => "StyleChanged",
        DirtyReason::CanvasScaleChanged => "CanvasScaleChanged",
        DirtyReason::RenderTransformChanged => "RenderTransformChanged",
        DirtyReason::SemanticsChanged => "SemanticsChanged",
    }
}

/// Returns a concise static display label for a [`UiHitTestRejectReason`].
#[must_use]
pub const fn format_reject_reason(reason: UiHitTestRejectReason) -> &'static str {
    match reason {
        UiHitTestRejectReason::NonFiniteOrCollapsedBounds => "Collapsed/NaN Bounds",
        UiHitTestRejectReason::Invisible => "Invisible",
        UiHitTestRejectReason::RaycastDisabled => "Raycast Disabled",
        UiHitTestRejectReason::OutsideBounds => "Outside Bounds",
    }
}

/// Returns a concise static display label for a [`UiEventPhase`].
#[must_use]
pub const fn format_event_phase(phase: UiEventPhase) -> &'static str {
    match phase {
        UiEventPhase::Capture => "Capture",
        UiEventPhase::Target => "Target",
        UiEventPhase::Bubble => "Bubble",
    }
}

/// Formats a [`StyleRuleOrigin`] provenance record into a human-readable summary line.
///
/// Shared across editor inspector views and integration tests so provenance formatting lives in
/// one authoritative place.
#[must_use]
pub fn format_style_origin_summary(origin: &StyleRuleOrigin) -> String {
    match origin {
        StyleRuleOrigin::LocalStyleRefOverride => "LocalStyleRefOverride".to_string(),
        StyleRuleOrigin::StylesheetRule {
            stylesheet,
            rule_index,
            selector,
            resolved_token,
            ..
        } => match resolved_token {
            Some(token) => format!("{stylesheet}[{rule_index}] {selector} ({token})"),
            None => format!("{stylesheet}[{rule_index}] {selector}"),
        },
    }
}
