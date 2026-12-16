// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! DOM-ordered UI event propagation (`Capture -> Target -> Bubble`) with `stopPropagation`,
//! `stopImmediatePropagation`, `preventDefault`, and full diagnostic `UiEventTrace` recording.

use crate::layers::LocalPlayerId;
use ae_ecs::{Entity, World};
use ae_plugin_api::Parent;
use serde::{Deserialize, Serialize};

const MAX_EVENT_ANCESTOR_DEPTH: usize = 256;

/// DOM propagation stage along the root-to-target UI hierarchy path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiEventPhase {
    /// Descends top-down from root ancestor toward the target's direct parent.
    Capture,
    /// Fires directly on the winning target entity itself.
    Target,
    /// Ascends bottom-up from the target's direct parent back toward root.
    Bubble,
}

/// Semantic UI interaction event routed through [`dispatch_dom_event`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiEventKind {
    /// Pointer moved over target bounds.
    PointerMove,
    /// Pointer button pressed on target (`button`: `0` = primary).
    PointerDown {
        /// Pointer button index.
        button: u8,
    },
    /// Pointer button released (`button`: `0` = primary).
    PointerUp {
        /// Pointer button index.
        button: u8,
    },
    /// Activated pointer click (`PointerDown` followed by `PointerUp` inside target).
    Click {
        /// Pointer button index.
        button: u8,
    },
    /// Player keyboard/gamepad focus entered target (non-bubbling, or use `FocusIn` if bubbling desired — here `FocusIn` bubbles like DOM).
    FocusIn,
    /// Player keyboard/gamepad focus left target (non-bubbling).
    FocusOut,
    /// UI cancel / Back action triggered while focused.
    Cancel,
    /// UI confirm / Submit action triggered while focused.
    Submit,
}

impl UiEventKind {
    /// Returns `true` when this event ascends cleanly back up the ancestor chain during `Bubble`.
    #[must_use]
    pub const fn bubbles(self) -> bool {
        !matches!(self, Self::FocusOut)
    }
}

/// Explicit flow-control return directive emitted by an event listener during dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiEventControl {
    /// Continue invoking remaining handlers on this node and proceed along the propagation path.
    #[default]
    Continue,
    /// Prevent further propagation to subsequent nodes while letting local same-node handlers finish.
    StopPropagation,
    /// Immediately halt all further handler invocations even on the current entity.
    StopImmediatePropagation,
}

/// Mutable event payload delivered to listeners at each step of [`dispatch_dom_event`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiRoutedEvent {
    /// Semantic interaction event kind.
    pub kind: UiEventKind,
    /// Owning local player ID.
    pub player: LocalPlayerId,
    /// Logical pointer coordinates `[x, y]` (or `[0.0, 0.0]` for keyboard/gamepad focus events).
    pub pointer: [f32; 2],
    /// Original deepest hit or focused target entity.
    pub target: Entity,
    /// Entity currently receiving this callback along `Capture -> Target -> Bubble`.
    pub current_entity: Entity,
    /// Active propagation phase at this callback invocation.
    pub phase: UiEventPhase,
    /// `true` once a listener halted cross-node propagation.
    pub propagation_stopped: bool,
    /// `true` once a listener halted all remaining callbacks immediately.
    pub immediate_propagation_stopped: bool,
    /// `true` when default widget side-effects should be suppressed by the caller.
    pub default_prevented: bool,
}

impl UiRoutedEvent {
    /// Prevents further propagation to subsequent nodes along the DOM path.
    pub fn stop_propagation(&mut self) {
        self.propagation_stopped = true;
    }

    /// Halts propagation immediately for all subsequent listeners and nodes.
    pub fn stop_immediate_propagation(&mut self) {
        self.propagation_stopped = true;
        self.immediate_propagation_stopped = true;
    }

    /// Marks the event so default widget behavior is suppressed.
    pub fn prevent_default(&mut self) {
        self.default_prevented = true;
    }
}

/// Single step recorded inside [`UiEventTrace`] for Live UI Debugger & test verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiEventTraceEntry {
    /// Visited ECS entity at this step.
    pub entity: Entity,
    /// Active propagation phase (`Capture`, `Target`, or `Bubble`).
    pub phase: UiEventPhase,
    /// `true` when the listener stopped propagation on this entity.
    pub stopped_propagation: bool,
}

/// Complete propagation audit trail returned by [`dispatch_dom_event`].
#[derive(Debug, Clone, PartialEq)]
pub struct UiEventTrace {
    /// Original deepest target entity.
    pub target: Entity,
    /// Dispatched event kind.
    pub kind: UiEventKind,
    /// Player that triggered the event.
    pub player: LocalPlayerId,
    /// Full ancestor path from root down to [`Self::target`].
    pub path_root_to_target: Vec<Entity>,
    /// Ordered step-by-step listener visits (`Capture -> Target -> Bubble`).
    pub entries: Vec<UiEventTraceEntry>,
    /// Exact `(entity, phase)` where propagation stopped, if any listener halted traversal.
    pub propagation_stopped_at: Option<(Entity, UiEventPhase)>,
    /// Final `default_prevented` state after propagation finished.
    pub default_prevented: bool,
}

/// Dispatches `kind` targeting `target` across the ancestor hierarchy in `world` following
/// strict DOM **`Capture -> Target -> Bubble`** order.
///
/// Ancestors above `target` execute top-down during [`UiEventPhase::Capture`], `target` executes
/// during [`UiEventPhase::Target`], and ancestors ascend bottom-up during [`UiEventPhase::Bubble`]
/// (unless stopped earlier by `stop_propagation`, `UiEventControl::StopPropagation`, or
/// [`UiEventKind::bubbles`] returning `false`).
pub fn dispatch_dom_event(
    world: &World,
    target: Entity,
    kind: UiEventKind,
    player: LocalPlayerId,
    pointer: [f32; 2],
    mut listener: impl FnMut(&mut UiRoutedEvent) -> UiEventControl,
) -> UiEventTrace {
    let path_root_to_target = collect_root_to_target_path(world, target);
    let ancestor_count = path_root_to_target.len().saturating_sub(1);

    let mut event = UiRoutedEvent {
        kind,
        player,
        pointer,
        target,
        current_entity: target,
        phase: UiEventPhase::Capture,
        propagation_stopped: false,
        immediate_propagation_stopped: false,
        default_prevented: false,
    };
    let mut entries = Vec::with_capacity(path_root_to_target.len() * 2);
    let mut stopped_at = None;

    // 1. Capture phase: root -> parent(target)
    for &entity in &path_root_to_target[..ancestor_count] {
        visit_entity(
            entity,
            UiEventPhase::Capture,
            &mut event,
            &mut entries,
            &mut stopped_at,
            &mut listener,
        );
        if event.propagation_stopped || event.immediate_propagation_stopped {
            break;
        }
    }

    // 2. Target phase: target itself
    if !event.propagation_stopped && !event.immediate_propagation_stopped {
        visit_entity(
            target,
            UiEventPhase::Target,
            &mut event,
            &mut entries,
            &mut stopped_at,
            &mut listener,
        );
    }

    // 3. Bubble phase: parent(target) -> root
    if kind.bubbles() && !event.propagation_stopped && !event.immediate_propagation_stopped {
        for &entity in path_root_to_target[..ancestor_count].iter().rev() {
            visit_entity(
                entity,
                UiEventPhase::Bubble,
                &mut event,
                &mut entries,
                &mut stopped_at,
                &mut listener,
            );
            if event.propagation_stopped || event.immediate_propagation_stopped {
                break;
            }
        }
    }

    UiEventTrace {
        target,
        kind,
        player,
        path_root_to_target,
        entries,
        propagation_stopped_at: stopped_at,
        default_prevented: event.default_prevented,
    }
}

fn visit_entity(
    entity: Entity,
    phase: UiEventPhase,
    event: &mut UiRoutedEvent,
    entries: &mut Vec<UiEventTraceEntry>,
    stopped_at: &mut Option<(Entity, UiEventPhase)>,
    listener: &mut impl FnMut(&mut UiRoutedEvent) -> UiEventControl,
) {
    event.current_entity = entity;
    event.phase = phase;
    let control = listener(event);
    match control {
        UiEventControl::Continue => {}
        UiEventControl::StopPropagation => event.stop_propagation(),
        UiEventControl::StopImmediatePropagation => event.stop_immediate_propagation(),
    }
    let stopped_here = event.propagation_stopped || event.immediate_propagation_stopped;
    if stopped_here && stopped_at.is_none() {
        *stopped_at = Some((entity, phase));
    }
    entries.push(UiEventTraceEntry {
        entity,
        phase,
        stopped_propagation: stopped_here,
    });
}

fn collect_root_to_target_path(world: &World, target: Entity) -> Vec<Entity> {
    let mut rev = Vec::new();
    let mut cursor = Some(target);
    let mut steps = 0_usize;
    while let Some(curr) = cursor {
        if rev.contains(&curr) {
            break;
        }
        rev.push(curr);
        steps += 1;
        if steps >= MAX_EVENT_ANCESTOR_DEPTH {
            break;
        }
        cursor = world.get_copied::<Parent>(curr).ok().map(|p| p.0);
    }
    rev.reverse();
    rev
}
