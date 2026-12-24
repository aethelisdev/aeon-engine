// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Screen stack navigation state machine (`UiScreenFlowController`), `Activatable` lifecycle
//! phases, `TransitionInputPolicy` gating/reversal/queuing, and asset `Preload`/`Unload` events.

use super::asset::{
    TransitionInputPolicy, UiFlowAsset, UiFlowError, UiFlowNavMode, UiFlowTransitionSpec,
    UiScreenDescriptor,
};
use crate::layers::UiLayerKind;
use ae_plugin_api::AssetGuid;
use ae_ui_reactive::animation::eval_easing;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Maximum buffered navigation commands under [`TransitionInputPolicy::QueueNext`].
pub const MAX_QUEUED_FLOW_TRANSITIONS: usize = 4;

/// `Activatable` lifecycle phase of an entry inside [`UiScreenFlowController`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum UiActivatablePhase {
    /// Stacked underneath a modal/fullscreen screen or awaiting activation.
    Inactive,
    /// Assets listed in `preload_assets` were requested prior to entering.
    Preloading,
    /// Transitioning onto screen (`progress` in `[0.0..1.0]`).
    Entering {
        /// Eased normalized entrance progress `[0.0..1.0]`.
        progress: f32,
    },
    /// Topmost active screen receiving input and focus.
    Active,
    /// Transitioning off screen prior to stack removal (`progress` in `[0.0..1.0]`).
    Exiting {
        /// Eased normalized exit progress `[0.0..1.0]`.
        progress: f32,
    },
}

/// Active screen instance sitting on [`UiScreenFlowController`]'s navigation stack.
#[derive(Debug, Clone, PartialEq)]
pub struct UiScreenStackEntry {
    /// Logical screen identifier from [`UiFlowAsset`].
    pub screen_id: String,
    /// Current `Activatable` lifecycle phase.
    pub phase: UiActivatablePhase,
    /// Presentation tier for layer integration.
    pub layer: UiLayerKind,
    /// Whether this screen traps focus while active atop the stack.
    pub traps_focus: bool,
    /// Whether outside clicks dismiss this screen automatically.
    pub dismiss_on_outside_click: bool,
    /// Whether hardware/UI `Back` requests may pop this entry.
    pub allow_back: bool,
}

/// Explicit asset and `Activatable` lifecycle notification emitted by [`UiScreenFlowController`]
/// for consumption by `ae_assets`, `ae_scene`, and `ae_scripting`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiScreenLifecycleEvent {
    /// Host should preload `assets` asynchronously or synchronously before entrance completes.
    PreloadRequested {
        /// Entering screen ID.
        screen_id: String,
        /// Declared asset GUIDs to preload.
        assets: Vec<AssetGuid>,
    },
    /// Screen entered active foreground visibility (`on_activated`).
    Activated {
        /// Newly active screen ID.
        screen_id: String,
    },
    /// Screen exited active foreground (`on_deactivated`).
    Deactivated {
        /// Deactivated or popped screen ID.
        screen_id: String,
    },
    /// Host may release preloaded screen textures/resources after exit completed.
    UnloadRequested {
        /// Exited screen ID.
        screen_id: String,
        /// Asset GUIDs eligible for unload.
        assets: Vec<AssetGuid>,
    },
}

/// Synchronous result of attempting a navigation operation on [`UiScreenFlowController`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiFlowOpOutcome {
    /// Operation began transitioning immediately (or executed instantaneously on zero duration).
    Executed,
    /// Active transition reversed direction cleanly mid-flight under `AllowCancelAndReverse`.
    ReversedMidTransition,
    /// Operation was enqueued cleanly behind the active transition under `QueueNext`.
    Queued,
    /// Rejected because an active transition carries [`TransitionInputPolicy::BlockDuringTransition`].
    RejectedBlockedByTransition,
    /// Rejected because the [`TransitionInputPolicy::QueueNext`] buffer reached [`MAX_QUEUED_FLOW_TRANSITIONS`].
    RejectedQueueFull,
    /// Rejected because `screen_id` or route trigger was not found in the `.aeuiflow` graph.
    RejectedUnknownScreen,
    /// Rejected because popping the sole root screen of the navigation stack is disallowed.
    RejectedRootPop,
    /// Rejected because the current top screen disables `Back` (`allow_back = false`).
    RejectedBackDisallowed,
}

#[derive(Debug, Clone)]
enum FlowTransitionKind {
    Push {
        entering: String,
        exiting_below: Option<String>,
    },
    Pop {
        exiting: String,
        revealing_below: Option<String>,
    },
    Replace {
        exiting: Option<String>,
        entering: String,
    },
}

#[derive(Debug, Clone)]
struct ActiveFlowTransition {
    kind: FlowTransitionKind,
    spec: UiFlowTransitionSpec,
    elapsed_sec: f32,
    reversing: bool,
}

#[derive(Debug, Clone)]
enum QueuedFlowCommand {
    Push(String, Option<UiFlowTransitionSpec>),
    Pop(Option<UiFlowTransitionSpec>),
    Replace(String, Option<UiFlowTransitionSpec>),
}

/// Deterministic stack-based Screen Flow state machine evaluated headlessly in `ae_ui_core`.
///
/// Implements `push`, `pop`, `replace`, `back`, trigger routes, anti-spam
/// [`TransitionInputPolicy`] enforcement, `ReduceMotion` instant snaps, and asset `Preload`/`Unload`
/// lifecycle hooks.
#[derive(Debug, Clone)]
pub struct UiScreenFlowController {
    asset: UiFlowAsset,
    stack: Vec<UiScreenStackEntry>,
    active_transition: Option<ActiveFlowTransition>,
    pending_queue: VecDeque<QueuedFlowCommand>,
    pending_events: Vec<UiScreenLifecycleEvent>,
}

impl UiScreenFlowController {
    /// Instantiates a validated flow controller seeded with `asset.initial_screen` active.
    ///
    /// # Errors
    /// Returns [`UiFlowError`] if `asset.validate()` fails.
    pub fn from_asset(asset: UiFlowAsset) -> Result<Self, UiFlowError> {
        asset.validate()?;
        let initial_desc = asset
            .screen(&asset.initial_screen)
            .ok_or_else(|| UiFlowError::MissingInitialScreen(asset.initial_screen.clone()))?
            .clone();

        let mut events = Vec::new();
        if !initial_desc.preload_assets.is_empty() {
            events.push(UiScreenLifecycleEvent::PreloadRequested {
                screen_id: initial_desc.screen_id.clone(),
                assets: initial_desc.preload_assets.clone(),
            });
        }
        events.push(UiScreenLifecycleEvent::Activated {
            screen_id: initial_desc.screen_id.clone(),
        });

        let root_entry = make_entry(&initial_desc, UiActivatablePhase::Active);
        Ok(Self {
            asset,
            stack: vec![root_entry],
            active_transition: None,
            pending_queue: VecDeque::new(),
            pending_events: events,
        })
    }

    /// Returns active stack entries ordered from bottommost root to topmost screen.
    #[must_use]
    pub fn stack(&self) -> &[UiScreenStackEntry] {
        &self.stack
    }

    /// Returns the validated `.aeuiflow` graph definition driving this controller.
    #[must_use]
    pub const fn asset(&self) -> &UiFlowAsset {
        &self.asset
    }

    /// Returns the topmost screen ID, if any.
    #[must_use]
    pub fn current_screen(&self) -> Option<&str> {
        self.stack.last().map(|e| e.screen_id.as_str())
    }

    /// Returns `true` while a push, pop, or replace transition animation is in flight.
    #[must_use]
    pub const fn is_transitioning(&self) -> bool {
        self.active_transition.is_some()
    }

    /// Returns `true` when an in-flight transition blocks new stack commands under
    /// [`TransitionInputPolicy::BlockDuringTransition`].
    #[must_use]
    pub fn is_input_blocked(&self) -> bool {
        self.active_transition
            .as_ref()
            .is_some_and(|tr| tr.spec.input_policy == TransitionInputPolicy::BlockDuringTransition)
    }

    /// Returns number of buffered commands waiting in the `QueueNext` queue.
    #[must_use]
    pub fn queued_count(&self) -> usize {
        self.pending_queue.len()
    }

    /// Returns normalized raw progress `[0.0..1.0]` of the current transition (`1.0` when idle).
    #[must_use]
    pub fn transition_progress(&self) -> f32 {
        let Some(tr) = &self.active_transition else {
            return 1.0;
        };
        if tr.spec.duration_sec <= 1e-6 {
            1.0
        } else {
            (tr.elapsed_sec / tr.spec.duration_sec).clamp(0.0, 1.0)
        }
    }

    /// Drains any accumulated lifecycle events emitted by construction or recent commands.
    pub fn drain_events(&mut self) -> Vec<UiScreenLifecycleEvent> {
        std::mem::take(&mut self.pending_events)
    }

    /// Pushes `screen_id` atop the stack, applying `transition_override` or default spec.
    pub fn push(
        &mut self,
        screen_id: &str,
        transition_override: Option<UiFlowTransitionSpec>,
    ) -> UiFlowOpOutcome {
        let Some(desc) = self.asset.screen(screen_id).cloned() else {
            return UiFlowOpOutcome::RejectedUnknownScreen;
        };

        if let Some(outcome) = self.handle_mid_transition_request(&QueuedFlowCommand::Push(
            desc.screen_id.clone(),
            transition_override,
        )) {
            return outcome;
        }

        let spec = transition_override.unwrap_or(self.asset.default_transition);
        self.begin_push(&desc, spec);
        UiFlowOpOutcome::Executed
    }

    /// Pops the topmost screen (provided `stack.len() > 1`), returning back to the underlying screen.
    pub fn pop(&mut self, transition_override: Option<UiFlowTransitionSpec>) -> UiFlowOpOutcome {
        if self.stack.len() <= 1 && self.active_transition.is_none() {
            return UiFlowOpOutcome::RejectedRootPop;
        }

        if let Some(outcome) =
            self.handle_mid_transition_request(&QueuedFlowCommand::Pop(transition_override))
        {
            return outcome;
        }

        if self.stack.len() <= 1 {
            return UiFlowOpOutcome::RejectedRootPop;
        }
        let spec = transition_override.unwrap_or(self.asset.default_transition);
        self.begin_pop(spec);
        UiFlowOpOutcome::Executed
    }

    /// Replaces the topmost screen in place with `screen_id`.
    pub fn replace(
        &mut self,
        screen_id: &str,
        transition_override: Option<UiFlowTransitionSpec>,
    ) -> UiFlowOpOutcome {
        let Some(desc) = self.asset.screen(screen_id).cloned() else {
            return UiFlowOpOutcome::RejectedUnknownScreen;
        };

        if let Some(outcome) = self.handle_mid_transition_request(&QueuedFlowCommand::Replace(
            desc.screen_id.clone(),
            transition_override,
        )) {
            return outcome;
        }

        let spec = transition_override.unwrap_or(self.asset.default_transition);
        self.begin_replace(&desc, spec);
        UiFlowOpOutcome::Executed
    }

    /// Handles hardware/UI `Back` input cleanly: checks `allow_back` on top screen and pops when allowed.
    pub fn back(&mut self, transition_override: Option<UiFlowTransitionSpec>) -> UiFlowOpOutcome {
        let allow_back = self.stack.last().is_some_and(|top| top.allow_back);
        if !allow_back && self.active_transition.is_none() {
            return UiFlowOpOutcome::RejectedBackDisallowed;
        }
        if self.active_transition.is_none() && self.stack.len() <= 1 {
            return UiFlowOpOutcome::RejectedRootPop;
        }
        self.pop(transition_override)
    }

    /// Resolves and executes a named route starting from the current topmost screen.
    pub fn trigger_route(&mut self, trigger: &str) -> UiFlowOpOutcome {
        let Some(current) = self.current_screen().map(str::to_string) else {
            return UiFlowOpOutcome::RejectedUnknownScreen;
        };
        let Some(route) = self
            .asset
            .routes
            .iter()
            .find(|r| r.from_screen == current && r.trigger == trigger)
            .cloned()
        else {
            return UiFlowOpOutcome::RejectedUnknownScreen;
        };

        match route.mode {
            UiFlowNavMode::Push => self.push(&route.to_screen, route.transition),
            UiFlowNavMode::Replace => self.replace(&route.to_screen, route.transition),
            UiFlowNavMode::Pop => self.pop(route.transition),
        }
    }

    /// Advances active transitions by `dt_sec` (snapping instantaneously when `reduce_motion` is
    /// `true`) and returns all emitted [`UiScreenLifecycleEvent`] items in execution order.
    pub fn step(&mut self, dt_sec: f32, reduce_motion: bool) -> Vec<UiScreenLifecycleEvent> {
        let dt = if reduce_motion {
            f32::MAX
        } else if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            return self.drain_events();
        };

        let mut remaining_dt = dt;
        while let Some(mut tr) = self.active_transition.take() {
            if reduce_motion || tr.spec.duration_sec <= 1e-6 {
                self.complete_transition(tr);
                if self.start_next_queued() {
                    continue;
                }
                break;
            }

            let step_needed = if tr.reversing {
                tr.elapsed_sec
            } else {
                (tr.spec.duration_sec - tr.elapsed_sec).max(0.0)
            };

            if remaining_dt >= step_needed {
                remaining_dt -= step_needed;
                if tr.reversing {
                    self.complete_reversed_transition(tr);
                } else {
                    self.complete_transition(tr);
                }
                if self.start_next_queued() {
                    continue;
                }
                break;
            }

            if tr.reversing {
                tr.elapsed_sec = (tr.elapsed_sec - remaining_dt).max(0.0);
            } else {
                tr.elapsed_sec = (tr.elapsed_sec + remaining_dt).min(tr.spec.duration_sec);
            }
            self.update_entry_phases(&tr);
            self.active_transition = Some(tr);
            break;
        }

        self.drain_events()
    }

    fn handle_mid_transition_request(
        &mut self,
        cmd: &QueuedFlowCommand,
    ) -> Option<UiFlowOpOutcome> {
        let tr = self.active_transition.as_mut()?;
        match tr.spec.input_policy {
            TransitionInputPolicy::BlockDuringTransition => {
                Some(UiFlowOpOutcome::RejectedBlockedByTransition)
            }
            TransitionInputPolicy::AllowCancelAndReverse => match (&tr.kind, cmd) {
                (FlowTransitionKind::Push { .. }, QueuedFlowCommand::Pop(_))
                | (FlowTransitionKind::Pop { .. }, QueuedFlowCommand::Push(_, _)) => {
                    tr.reversing = !tr.reversing;
                    Some(UiFlowOpOutcome::ReversedMidTransition)
                }
                _ => None,
            },
            TransitionInputPolicy::QueueNext => {
                if self.pending_queue.len() >= MAX_QUEUED_FLOW_TRANSITIONS {
                    Some(UiFlowOpOutcome::RejectedQueueFull)
                } else {
                    self.pending_queue.push_back(cmd.clone());
                    Some(UiFlowOpOutcome::Queued)
                }
            }
        }
    }

    fn begin_push(&mut self, desc: &UiScreenDescriptor, spec: UiFlowTransitionSpec) {
        if !desc.preload_assets.is_empty() {
            self.pending_events
                .push(UiScreenLifecycleEvent::PreloadRequested {
                    screen_id: desc.screen_id.clone(),
                    assets: desc.preload_assets.clone(),
                });
        }
        let exiting_below = self.stack.last_mut().map(|top| {
            top.phase = UiActivatablePhase::Exiting { progress: 0.0 };
            top.screen_id.clone()
        });
        let new_entry = make_entry(desc, UiActivatablePhase::Entering { progress: 0.0 });
        self.stack.push(new_entry);

        let tr = ActiveFlowTransition {
            kind: FlowTransitionKind::Push {
                entering: desc.screen_id.clone(),
                exiting_below,
            },
            spec,
            elapsed_sec: 0.0,
            reversing: false,
        };
        if spec.duration_sec <= 1e-6 {
            self.complete_transition(tr);
        } else {
            self.active_transition = Some(tr);
        }
    }

    fn begin_pop(&mut self, spec: UiFlowTransitionSpec) {
        let Some(top_idx) = self.stack.len().checked_sub(1) else {
            return;
        };
        self.stack[top_idx].phase = UiActivatablePhase::Exiting { progress: 0.0 };
        let exiting = self.stack[top_idx].screen_id.clone();

        let revealing_below = if top_idx >= 1 {
            let below = &mut self.stack[top_idx - 1];
            below.phase = UiActivatablePhase::Entering { progress: 0.0 };
            Some(below.screen_id.clone())
        } else {
            None
        };

        let tr = ActiveFlowTransition {
            kind: FlowTransitionKind::Pop {
                exiting,
                revealing_below,
            },
            spec,
            elapsed_sec: 0.0,
            reversing: false,
        };
        if spec.duration_sec <= 1e-6 {
            self.complete_transition(tr);
        } else {
            self.active_transition = Some(tr);
        }
    }

    fn begin_replace(&mut self, desc: &UiScreenDescriptor, spec: UiFlowTransitionSpec) {
        if !desc.preload_assets.is_empty() {
            self.pending_events
                .push(UiScreenLifecycleEvent::PreloadRequested {
                    screen_id: desc.screen_id.clone(),
                    assets: desc.preload_assets.clone(),
                });
        }
        let exiting = self.stack.last_mut().map(|top| {
            top.phase = UiActivatablePhase::Exiting { progress: 0.0 };
            top.screen_id.clone()
        });
        self.stack.push(make_entry(
            desc,
            UiActivatablePhase::Entering { progress: 0.0 },
        ));
        let tr = ActiveFlowTransition {
            kind: FlowTransitionKind::Replace {
                exiting,
                entering: desc.screen_id.clone(),
            },
            spec,
            elapsed_sec: 0.0,
            reversing: false,
        };
        if spec.duration_sec <= 1e-6 {
            self.complete_transition(tr);
        } else {
            self.active_transition = Some(tr);
        }
    }

    fn update_entry_phases(&mut self, tr: &ActiveFlowTransition) {
        let raw_t = if tr.spec.duration_sec <= 1e-6 {
            1.0
        } else {
            (tr.elapsed_sec / tr.spec.duration_sec).clamp(0.0, 1.0)
        };
        let eased = eval_easing(tr.spec.easing, raw_t).clamp(0.0, 1.0);
        match &tr.kind {
            FlowTransitionKind::Push {
                entering,
                exiting_below,
            } => {
                set_entry_phase(
                    &mut self.stack,
                    entering,
                    UiActivatablePhase::Entering { progress: eased },
                );
                if let Some(below) = exiting_below {
                    set_entry_phase(
                        &mut self.stack,
                        below,
                        UiActivatablePhase::Exiting { progress: eased },
                    );
                }
            }
            FlowTransitionKind::Pop {
                exiting,
                revealing_below,
            } => {
                set_entry_phase(
                    &mut self.stack,
                    exiting,
                    UiActivatablePhase::Exiting { progress: eased },
                );
                if let Some(below) = revealing_below {
                    set_entry_phase(
                        &mut self.stack,
                        below,
                        UiActivatablePhase::Entering { progress: eased },
                    );
                }
            }
            FlowTransitionKind::Replace { exiting, entering } => {
                set_entry_phase(
                    &mut self.stack,
                    entering,
                    UiActivatablePhase::Entering { progress: eased },
                );
                if let Some(old) = exiting {
                    set_entry_phase(
                        &mut self.stack,
                        old,
                        UiActivatablePhase::Exiting { progress: eased },
                    );
                }
            }
        }
    }

    fn complete_transition(&mut self, tr: ActiveFlowTransition) {
        match tr.kind {
            FlowTransitionKind::Push {
                entering,
                exiting_below,
            } => {
                if let Some(below) = exiting_below {
                    set_entry_phase(&mut self.stack, &below, UiActivatablePhase::Inactive);
                    self.pending_events
                        .push(UiScreenLifecycleEvent::Deactivated { screen_id: below });
                }
                set_entry_phase(&mut self.stack, &entering, UiActivatablePhase::Active);
                self.pending_events.push(UiScreenLifecycleEvent::Activated {
                    screen_id: entering,
                });
            }
            FlowTransitionKind::Pop {
                exiting,
                revealing_below,
            } => {
                self.remove_screen_from_stack(&exiting);
                self.emit_deactivated_and_unload(&exiting);
                if let Some(below) = revealing_below {
                    set_entry_phase(&mut self.stack, &below, UiActivatablePhase::Active);
                    self.pending_events
                        .push(UiScreenLifecycleEvent::Activated { screen_id: below });
                }
            }
            FlowTransitionKind::Replace { exiting, entering } => {
                if let Some(old) = exiting {
                    self.remove_screen_from_stack(&old);
                    self.emit_deactivated_and_unload(&old);
                }
                set_entry_phase(&mut self.stack, &entering, UiActivatablePhase::Active);
                self.pending_events.push(UiScreenLifecycleEvent::Activated {
                    screen_id: entering,
                });
            }
        }
    }

    fn complete_reversed_transition(&mut self, tr: ActiveFlowTransition) {
        match tr.kind {
            FlowTransitionKind::Push {
                entering,
                exiting_below,
            } => {
                self.remove_screen_from_stack(&entering);
                self.emit_deactivated_and_unload(&entering);
                if let Some(below) = exiting_below {
                    set_entry_phase(&mut self.stack, &below, UiActivatablePhase::Active);
                }
            }
            FlowTransitionKind::Pop {
                exiting,
                revealing_below,
            } => {
                if let Some(below) = revealing_below {
                    set_entry_phase(&mut self.stack, &below, UiActivatablePhase::Inactive);
                }
                set_entry_phase(&mut self.stack, &exiting, UiActivatablePhase::Active);
            }
            FlowTransitionKind::Replace { exiting, entering } => {
                self.remove_screen_from_stack(&entering);
                self.emit_deactivated_and_unload(&entering);
                if let Some(old) = exiting {
                    set_entry_phase(&mut self.stack, &old, UiActivatablePhase::Active);
                }
            }
        }
    }

    fn start_next_queued(&mut self) -> bool {
        let Some(cmd) = self.pending_queue.pop_front() else {
            return false;
        };
        match cmd {
            QueuedFlowCommand::Push(id, spec) => {
                if let Some(desc) = self.asset.screen(&id).cloned() {
                    self.begin_push(&desc, spec.unwrap_or(self.asset.default_transition));
                    return true;
                }
            }
            QueuedFlowCommand::Pop(spec) => {
                if self.stack.len() > 1 {
                    self.begin_pop(spec.unwrap_or(self.asset.default_transition));
                    return true;
                }
            }
            QueuedFlowCommand::Replace(id, spec) => {
                if let Some(desc) = self.asset.screen(&id).cloned() {
                    self.begin_replace(&desc, spec.unwrap_or(self.asset.default_transition));
                    return true;
                }
            }
        }
        false
    }

    fn remove_screen_from_stack(&mut self, screen_id: &str) {
        if let Some(idx) = self.stack.iter().rposition(|e| e.screen_id == screen_id) {
            self.stack.remove(idx);
        }
    }

    /// Synchronizes ECS `UiElement::visible` flags across mapped screen root entities so only
    /// active/visible screens on the flow stack stay visible during transitions.
    ///
    /// Returns the number of entities whose visibility changed.
    pub fn sync_screen_visibility(
        &self,
        world: &mut ae_ecs::World,
        screen_roots: &std::collections::BTreeMap<String, ae_ecs::Entity>,
    ) -> usize {
        let mut changed = 0usize;
        for (screen_id, &ent) in screen_roots {
            if !world.contains(ent) {
                continue;
            }
            let in_transition = self
                .active_transition
                .as_ref()
                .is_some_and(|t| match &t.kind {
                    FlowTransitionKind::Push {
                        entering,
                        exiting_below,
                    } => {
                        entering == screen_id
                            || exiting_below.as_deref() == Some(screen_id.as_str())
                    }
                    FlowTransitionKind::Pop {
                        exiting,
                        revealing_below,
                    } => {
                        exiting == screen_id
                            || revealing_below.as_deref() == Some(screen_id.as_str())
                    }
                    FlowTransitionKind::Replace { exiting, entering } => {
                        entering == screen_id || exiting.as_deref() == Some(screen_id.as_str())
                    }
                });
            let visible =
                self.stack.iter().any(|entry| entry.screen_id == *screen_id) || in_transition;
            if world
                .inspect::<ae_plugin_api::UiElement, _>(ent, |el| el.visible != visible)
                .unwrap_or(false)
                && world
                    .mutate::<ae_plugin_api::UiElement, _>(ent, |el| el.visible = visible)
                    .is_ok()
            {
                changed += 1;
            }
        }
        changed
    }

    fn emit_deactivated_and_unload(&mut self, screen_id: &str) {
        self.pending_events
            .push(UiScreenLifecycleEvent::Deactivated {
                screen_id: screen_id.to_string(),
            });
        if let Some(desc) = self.asset.screen(screen_id)
            && desc.unload_assets_on_exit
            && !desc.preload_assets.is_empty()
        {
            self.pending_events
                .push(UiScreenLifecycleEvent::UnloadRequested {
                    screen_id: screen_id.to_string(),
                    assets: desc.preload_assets.clone(),
                });
        }
    }
}

fn make_entry(desc: &UiScreenDescriptor, phase: UiActivatablePhase) -> UiScreenStackEntry {
    UiScreenStackEntry {
        screen_id: desc.screen_id.clone(),
        phase,
        layer: desc.layer,
        traps_focus: desc.traps_focus,
        dismiss_on_outside_click: desc.dismiss_on_outside_click,
        allow_back: desc.allow_back,
    }
}

fn set_entry_phase(stack: &mut [UiScreenStackEntry], screen_id: &str, phase: UiActivatablePhase) {
    if let Some(entry) = stack.iter_mut().rev().find(|e| e.screen_id == screen_id) {
        entry.phase = phase;
    }
}
