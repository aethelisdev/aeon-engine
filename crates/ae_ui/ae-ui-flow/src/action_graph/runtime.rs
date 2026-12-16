// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless no-code `.aeuiaction` executor bridging UI triggers to screen flow, animation
//! requests, focus, feedback queues, visibility mutations, and cycle-guarded ViewModel writes.

use super::asset::{
    UiActionGraphAsset, UiActionGraphError, UiActionRule, UiActionTrigger, UiActionValueSource,
    UiNoCodeAction, UiVisibilityActionMode,
};
use crate::layers::{LocalPlayerId, UiFocusManager, UiLayerStack};
use crate::screen_flow::{UiFlowTransitionSpec, UiScreenFlowController};
use ae_ecs::{Entity, World};
use ae_plugin_api::{AssetGuid, EntityGuid, UiDirtyFlags, UiElement};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use ae_ui_core::reflection::{UiPropertyValue, UiWidgetRegistry};
use ae_ui_core::traits::{UiFeedbackEvent, UiFeedbackQueue};
use ae_ui_reactive::binding::{
    BindingDiagnostic, BindingDiagnosticKind, BindingDiagnosticSeverity, MAX_PROPAGATION_PASSES,
    UiBindingEngine, UiViewModelWriteOutcome,
};
use std::collections::{BTreeMap, BTreeSet};

/// Dispatched interaction event evaluated against registered `.aeuiaction` rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiActionEvent {
    /// Persistent entity GUID that originated the event (`None` for global/screen events).
    pub source_guid: Option<EntityGuid>,
    /// Trigger kind to match against [`UiActionRule::trigger`].
    pub trigger: UiActionTrigger,
    /// Initiating local player slot index.
    pub player_index: u8,
}

impl UiActionEvent {
    /// Constructs a targeted or global action trigger event for local player `0`.
    #[must_use]
    pub const fn new(source_guid: Option<EntityGuid>, trigger: UiActionTrigger) -> Self {
        Self {
            source_guid,
            trigger,
            player_index: 0,
        }
    }
}

/// Emitted `.aeuianim` playback request queued when [`UiNoCodeAction::PlayUiAnim`] executes.
#[derive(Debug, Clone, PartialEq)]
pub struct UiAnimPlayCommand {
    /// Human-readable clip identifier.
    pub clip_name: String,
    /// Optional `.aeuianim` asset GUID.
    pub clip_guid: Option<AssetGuid>,
    /// Playback speed multiplier.
    pub speed: f32,
    /// Restart clip cursor at `0.0s` if already active.
    pub restart_if_playing: bool,
}

/// Per-dispatch diagnostic summary produced by [`UiActionGraphExecutor::dispatch_events`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UiActionExecutionReport {
    /// Total trigger-rule matches fired across propagation passes.
    pub rules_matched: usize,
    /// Total atomic actions executed across matched rules.
    pub actions_executed: usize,
    /// Number of propagation passes evaluated before settling or cutting (`1..=4`).
    pub propagation_passes: u32,
    /// `true` when feedback propagation hit [`MAX_PROPAGATION_PASSES`] and was forcibly cut.
    pub halted_by_cycle_breaker: bool,
    /// Rule identifiers involved in the unresolved cycle when cut by the breaker.
    pub halted_rules: Vec<String>,
    /// Queued animation playback commands produced by [`UiNoCodeAction::PlayUiAnim`].
    pub anim_requests: Vec<UiAnimPlayCommand>,
}

/// Mutable execution context passed to [`UiActionGraphExecutor::dispatch_events`].
///
/// Groups subsystem references into a single descriptor to avoid oversized argument lists.
pub struct UiActionExecutionContext<'a> {
    /// UI entity world holding `EntityGuid`, `UiElement`, and reflected widget components.
    pub world: &'a mut World,
    /// Latest solved canvas layout rectangles used for focus validity checks.
    pub layout: &'a SolvedCanvasLayout,
    /// Active UI layer stack holding modal focus trap boundaries.
    pub layers: &'a UiLayerStack,
    /// Multi-player focus manager updated by [`UiNoCodeAction::SetFocus`].
    pub focus: &'a mut UiFocusManager,
    /// Optional ScreenFlow navigation controller driven by `PushScreen` and `PopScreen`.
    pub screen_flow: Option<&'a mut UiScreenFlowController>,
    /// MVVM binding engine evaluated alongside rules with shared cycle breaking.
    pub bindings: &'a mut UiBindingEngine,
    /// Reflected widget registry used to read widget properties for `ValueChanged` rules.
    pub widget_registry: &'a UiWidgetRegistry,
    /// Audio/haptic feedback queue receiving [`UiNoCodeAction::PlayAudio`] cues.
    pub feedback_queue: &'a mut UiFeedbackQueue,
    /// Optional dirty tracker notified when visibility or bindings mutate entities.
    pub dirty_tracker: Option<&'a mut UiDirtyTracker>,
}

/// Declarative `.aeuiaction` graph runtime evaluating interaction triggers with deterministic
/// equality guarding and shared [`MAX_PROPAGATION_PASSES`] feedback cycle protection.
#[derive(Debug, Clone, Default)]
pub struct UiActionGraphExecutor {
    graphs: Vec<UiActionGraphAsset>,
    watched_snapshots: BTreeMap<(EntityGuid, String, String), UiPropertyValue>,
}

impl UiActionGraphExecutor {
    /// Creates an empty action graph executor with no loaded `.aeuiaction` rules.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates and installs a `.aeuiaction` asset into the active rule list.
    pub fn add_graph(&mut self, graph: UiActionGraphAsset) -> Result<(), UiActionGraphError> {
        graph.validate()?;
        self.graphs.push(graph);
        Ok(())
    }

    /// Unloads all action graphs and clears watched widget property baselines.
    pub fn clear(&mut self) {
        self.graphs.clear();
        self.watched_snapshots.clear();
    }

    /// Returns currently loaded `.aeuiaction` assets.
    #[must_use]
    pub fn graphs(&self) -> &[UiActionGraphAsset] {
        &self.graphs
    }

    /// Captures initial reflected property snapshots for all `ValueChanged` rules so subsequent
    /// changes fire deterministically without spurious frame-0 triggers.
    pub fn seed_watched_properties(&mut self, world: &World, registry: &UiWidgetRegistry) {
        self.watched_snapshots.clear();
        let guid_map = build_guid_map(world);
        for key in self.collect_watched_keys() {
            if let Some(&entity) = guid_map.get(&key.0)
                && let Ok(val) = registry.get_prop(world, entity, &key.1, &key.2)
            {
                self.watched_snapshots.insert(key, val);
            }
        }
    }

    /// Evaluates `external_events`, runs ViewModel bindings, detects watched `ValueChanged` delta
    /// ripples, and cuts cyclical `ValueChanged <-> SetViewModelProp` loops at
    /// [`MAX_PROPAGATION_PASSES`].
    pub fn dispatch_events(
        &mut self,
        external_events: &[UiActionEvent],
        ctx: &mut UiActionExecutionContext<'_>,
    ) -> UiActionExecutionReport {
        let mut report = UiActionExecutionReport::default();
        let guid_map = build_guid_map(ctx.world);
        let watched_keys = self.collect_watched_keys();
        let mut pending_events = external_events.to_vec();

        for pass in 1..=MAX_PROPAGATION_PASSES {
            report.propagation_passes = pass;

            let matched_rules = self.run_rule_pass(&pending_events, &guid_map, ctx, &mut report);
            let _ = matched_rules;
            pending_events.clear();

            let binding_step = ctx.bindings.evaluate(
                ctx.world,
                ctx.widget_registry,
                ctx.dirty_tracker.as_deref_mut(),
            );
            if binding_step.halted_by_cycle_breaker {
                report.halted_by_cycle_breaker = true;
                return report;
            }

            self.poll_watched_changes(
                ctx.world,
                ctx.widget_registry,
                &watched_keys,
                &guid_map,
                &mut pending_events,
            );
            if pending_events.is_empty() {
                return report;
            }

            if pass == MAX_PROPAGATION_PASSES {
                self.trip_cycle_breaker(&pending_events, ctx.bindings, &mut report);
                return report;
            }
        }

        report
    }

    fn collect_watched_keys(&self) -> Vec<(EntityGuid, String, String)> {
        let mut unique = BTreeSet::new();
        for graph in &self.graphs {
            for rule in &graph.rules {
                if !rule.enabled {
                    continue;
                }
                if let (
                    Some(guid),
                    UiActionTrigger::ValueChanged {
                        widget_type,
                        property,
                    },
                ) = (rule.source_guid, &rule.trigger)
                {
                    unique.insert((guid, widget_type.clone(), property.clone()));
                }
            }
        }
        unique.into_iter().collect()
    }

    fn run_rule_pass(
        &self,
        events: &[UiActionEvent],
        guid_map: &BTreeMap<EntityGuid, Entity>,
        ctx: &mut UiActionExecutionContext<'_>,
        report: &mut UiActionExecutionReport,
    ) -> usize {
        let mut matched_count = 0usize;
        for event in events {
            for graph in &self.graphs {
                for rule in &graph.rules {
                    if !rule_matches_event(rule, event) {
                        continue;
                    }
                    matched_count += 1;
                    report.rules_matched += 1;
                    for action in &rule.actions {
                        execute_action(action, rule, event, guid_map, ctx, report);
                        report.actions_executed += 1;
                    }
                }
            }
        }
        matched_count
    }

    fn poll_watched_changes(
        &mut self,
        world: &World,
        registry: &UiWidgetRegistry,
        watched_keys: &[(EntityGuid, String, String)],
        guid_map: &BTreeMap<EntityGuid, Entity>,
        out_events: &mut Vec<UiActionEvent>,
    ) {
        for key in watched_keys {
            let Some(&entity) = guid_map.get(&key.0) else {
                continue;
            };
            let Ok(live) = registry.get_prop(world, entity, &key.1, &key.2) else {
                continue;
            };
            let changed = self
                .watched_snapshots
                .get(key)
                .is_none_or(|prev| !prev.approx_eq(&live));
            if changed {
                self.watched_snapshots.insert(key.clone(), live);
                out_events.push(UiActionEvent::new(
                    Some(key.0),
                    UiActionTrigger::ValueChanged {
                        widget_type: key.1.clone(),
                        property: key.2.clone(),
                    },
                ));
            }
        }
    }

    fn trip_cycle_breaker(
        &self,
        remaining_events: &[UiActionEvent],
        bindings: &mut UiBindingEngine,
        report: &mut UiActionExecutionReport,
    ) {
        report.halted_by_cycle_breaker = true;
        let mut guilty = BTreeSet::new();
        for event in remaining_events {
            for graph in &self.graphs {
                for rule in &graph.rules {
                    if rule_matches_event(rule, event) {
                        guilty.insert(rule.id.clone());
                    }
                }
            }
        }
        report.halted_rules = guilty.into_iter().collect();
        bindings.push_diagnostic(BindingDiagnostic {
            binding_id: 0,
            severity: BindingDiagnosticSeverity::Warning,
            kind: BindingDiagnosticKind::MaxPropagationPassesExceeded {
                passes: MAX_PROPAGATION_PASSES,
            },
            message: format!(
                "UiActionGraph feedback cycle exceeded MAX_PROPAGATION_PASSES ({MAX_PROPAGATION_PASSES}) and was cut (rules: {})",
                report.halted_rules.join(", ")
            ),
        });
    }
}

fn build_guid_map(world: &World) -> BTreeMap<EntityGuid, Entity> {
    let mut map = BTreeMap::new();
    for (ent, guid) in world.query::<(Entity, &EntityGuid)>().iter() {
        map.insert(*guid, ent);
    }
    map
}

fn rule_matches_event(rule: &UiActionRule, event: &UiActionEvent) -> bool {
    if !rule.enabled || rule.trigger != event.trigger {
        return false;
    }
    match rule.source_guid {
        Some(expected_guid) => event.source_guid == Some(expected_guid),
        None => true,
    }
}

fn execute_action(
    action: &UiNoCodeAction,
    rule: &UiActionRule,
    event: &UiActionEvent,
    guid_map: &BTreeMap<EntityGuid, Entity>,
    ctx: &mut UiActionExecutionContext<'_>,
    report: &mut UiActionExecutionReport,
) {
    match action {
        UiNoCodeAction::PushScreen {
            screen_id,
            transition,
        } => {
            if let Some(flow) = ctx.screen_flow.as_deref_mut() {
                exec_push_screen(flow, screen_id, *transition);
            }
        }
        UiNoCodeAction::PopScreen { transition } => {
            if let Some(flow) = ctx.screen_flow.as_deref_mut() {
                let _ = flow.pop(*transition);
            }
        }
        UiNoCodeAction::PlayUiAnim {
            clip_name,
            clip_guid,
            speed,
            restart_if_playing,
        } => {
            report.anim_requests.push(UiAnimPlayCommand {
                clip_name: clip_name.clone(),
                clip_guid: *clip_guid,
                speed: *speed,
                restart_if_playing: *restart_if_playing,
            });
        }
        UiNoCodeAction::SetViewModelProp {
            view_model,
            property_path,
            value,
        } => {
            exec_set_viewmodel_prop(
                view_model,
                property_path,
                value,
                event.source_guid,
                guid_map,
                ctx,
            );
        }
        UiNoCodeAction::SetFocus {
            target_guid,
            player_index,
        } => {
            let target_entity = target_guid
                .or(event.source_guid)
                .and_then(|guid| guid_map.get(&guid).copied());
            let _ = ctx.focus.set_focus(
                LocalPlayerId(*player_index),
                target_entity,
                ctx.world,
                ctx.layout,
                ctx.layers,
            );
        }
        UiNoCodeAction::PlayAudio {
            asset_guid,
            cue,
            volume,
        } => {
            let safe_volume = if volume.is_finite() {
                volume.clamp(0.0, 1.0)
            } else {
                0.0
            };
            ctx.feedback_queue.push(UiFeedbackEvent::PlaySound {
                asset_guid: *asset_guid,
                cue: cue.clone(),
                volume: safe_volume,
            });
        }
        UiNoCodeAction::ToggleVisible { target_guid, mode } => {
            let resolved_guid = target_guid.or(rule.source_guid).or(event.source_guid);
            if let Some(guid) = resolved_guid
                && let Some(&entity) = guid_map.get(&guid)
            {
                toggle_entity_visibility(entity, *mode, ctx);
            }
        }
    }
}

fn exec_push_screen(
    screen_flow: &mut UiScreenFlowController,
    screen_id: &str,
    transition: Option<UiFlowTransitionSpec>,
) {
    let _ = screen_flow.push(screen_id, transition);
}

fn exec_set_viewmodel_prop(
    view_model: &str,
    property_path: &ae_ui_reactive::binding::UiPropertyPath,
    source: &UiActionValueSource,
    source_guid: Option<EntityGuid>,
    guid_map: &BTreeMap<EntityGuid, Entity>,
    ctx: &mut UiActionExecutionContext<'_>,
) {
    let resolved_value = match source {
        UiActionValueSource::Literal(v) => v.clone(),
        UiActionValueSource::FromWidgetProperty {
            widget_type,
            property,
        } => {
            let Some(entity) = source_guid.and_then(|g| guid_map.get(&g).copied()) else {
                return;
            };
            match ctx
                .widget_registry
                .get_prop(ctx.world, entity, widget_type, property)
            {
                Ok(val) => val,
                Err(err) => {
                    ctx.bindings.push_diagnostic(BindingDiagnostic {
                        binding_id: 0,
                        severity: BindingDiagnosticSeverity::Error,
                        kind: BindingDiagnosticKind::TargetReadFailed {
                            entity,
                            widget_type: widget_type.clone(),
                            property: property.clone(),
                            detail: err.to_string(),
                        },
                        message: err.to_string(),
                    });
                    return;
                }
            }
        }
    };

    let Some(vm) = ctx.bindings.view_model_mut(view_model) else {
        ctx.bindings.push_diagnostic(BindingDiagnostic {
            binding_id: 0,
            severity: BindingDiagnosticSeverity::Error,
            kind: BindingDiagnosticKind::MissingViewModel {
                view_model: view_model.to_string(),
            },
            message: format!("SetViewModelProp failed: missing ViewModel '{view_model}'"),
        });
        return;
    };

    match vm.set_nested(property_path, resolved_value) {
        Ok(UiViewModelWriteOutcome::Changed | UiViewModelWriteOutcome::Unchanged) => {}
        Err(err) => {
            ctx.bindings.push_diagnostic(BindingDiagnostic {
                binding_id: 0,
                severity: BindingDiagnosticSeverity::Error,
                kind: BindingDiagnosticKind::MissingPath {
                    view_model: view_model.to_string(),
                    path: property_path.as_str().to_string(),
                },
                message: err.to_string(),
            });
        }
    }
}

fn toggle_entity_visibility(
    entity: Entity,
    mode: UiVisibilityActionMode,
    ctx: &mut UiActionExecutionContext<'_>,
) {
    let changed = if let Ok(elem) = ctx.world.get_mut::<UiElement>(entity) {
        let next_visible = match mode {
            UiVisibilityActionMode::Set(v) => v,
            UiVisibilityActionMode::Toggle => !elem.visible,
        };
        if elem.visible == next_visible {
            false
        } else {
            elem.visible = next_visible;
            true
        }
    } else {
        false
    };
    if changed && let Some(tracker) = ctx.dirty_tracker.as_deref_mut() {
        tracker.mark_dirty(
            ctx.world,
            entity,
            UiDirtyFlags {
                layout_dirty: true,
                paint_dirty: true,
                ..UiDirtyFlags::clean()
            },
            DirtyReason::HierarchyChanged,
        );
    }
}
