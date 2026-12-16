// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Priority-layered Input Context routing (`InputContextRouter`) isolating Gameplay, UI Menu,
//! Modal, and TextEntry action channels so higher contexts swallow conflicting actions.

use crate::action_map::ActionMap;
use crate::manager::InputManager;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Input priority tier ordered from lowest (`Gameplay`) to highest (`SystemOverride`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum InputContextPriority {
    /// Active 2D/3D player movement and combat actions.
    #[default]
    Gameplay = 0,
    /// Persistent non-blocking HUD overlays.
    HudOverlay = 1,
    /// Full-screen or primary navigation menus.
    Menu = 2,
    /// Blocking dialog or popup contexts consuming navigation/confirm/cancel exclusively.
    Modal = 3,
    /// Active text input widget consuming keyboard character/shortcut actions.
    TextEntry = 4,
    /// Topmost system/pause/debug override context.
    SystemOverride = 5,
}

/// Active context layer pushed onto [`InputContextRouter`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputContextLayer {
    /// Unique identifier for pushing/popping this layer cleanly.
    pub context_id: String,
    /// Priority tier sorting this layer above lower contexts.
    pub priority: InputContextPriority,
    /// When `true`, blocks lower layers from receiving actions not explicitly allowed/consumed here.
    pub blocks_lower_contexts: bool,
    /// Action names owned or permitted cleanly when evaluating at this layer (`empty` = permit all non-blocked).
    pub allowed_actions: BTreeSet<String>,
    /// Explicit action names suppressed by this layer from lower contexts.
    pub blocked_actions: BTreeSet<String>,
    push_sequence: u64,
}

impl InputContextLayer {
    /// Creates a blocking UI menu/modal context owning UI navigation actions while blocking lower gameplay.
    #[must_use]
    pub fn ui_blocking(context_id: impl Into<String>, priority: InputContextPriority) -> Self {
        let mut allowed = BTreeSet::new();
        for name in [
            "UiNavUp",
            "UiNavDown",
            "UiNavLeft",
            "UiNavRight",
            "UiConfirm",
            "UiCancel",
            "UiTabPrev",
            "UiTabNext",
            "UiPageUp",
            "UiPageDown",
            "Pause",
        ] {
            allowed.insert(name.to_string());
        }
        Self {
            context_id: context_id.into(),
            priority,
            blocks_lower_contexts: true,
            allowed_actions: allowed,
            blocked_actions: BTreeSet::new(),
            push_sequence: 0,
        }
    }
}

/// Manages stacked input contexts and routes [`ActionMap`] queries through priority isolation.
#[derive(Debug, Clone, Default)]
pub struct InputContextRouter {
    layers: Vec<InputContextLayer>,
    next_sequence: u64,
}

impl InputContextRouter {
    /// Creates an empty [`InputContextRouter`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            layers: Vec::new(),
            next_sequence: 1,
        }
    }

    /// Returns currently active contexts sorted lowest-to-highest priority.
    #[must_use]
    pub fn layers(&self) -> &[InputContextLayer] {
        &self.layers
    }

    /// Pushes or replaces a layer identified by [`InputContextLayer::context_id`].
    pub fn push_layer(&mut self, mut layer: InputContextLayer) {
        self.layers.retain(|l| l.context_id != layer.context_id);
        layer.push_sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.layers.push(layer);
        self.layers.sort_by_key(|l| (l.priority, l.push_sequence));
    }

    /// Removes the context layer named `context_id`, returning `true` when found.
    pub fn pop_layer(&mut self, context_id: &str) -> bool {
        let before = self.layers.len();
        self.layers.retain(|l| l.context_id != context_id);
        self.layers.len() != before
    }

    /// Evaluates whether `action_name` is permitted at `target_priority` under the current stack.
    ///
    /// Higher layers with `blocks_lower_contexts == true` block lower tiers unless a layer explicitly
    /// allows the action without a higher block overriding it.
    #[must_use]
    pub fn is_action_routed(
        &self,
        target_priority: InputContextPriority,
        action_name: &str,
    ) -> bool {
        for layer in self.layers.iter().rev() {
            if layer.priority < target_priority {
                break;
            }
            if layer.blocked_actions.contains(action_name) {
                return false;
            }
            if layer.priority > target_priority && layer.blocks_lower_contexts {
                return false;
            }
            if layer.priority == target_priority && !layer.allowed_actions.is_empty() {
                return layer.allowed_actions.contains(action_name);
            }
        }
        true
    }

    /// Returns `true` if `action_name` is both routed to `target_priority` and currently pressed.
    #[must_use]
    pub fn is_action_pressed(
        &self,
        input: &InputManager,
        target_priority: InputContextPriority,
        action_name: &str,
    ) -> bool {
        self.is_action_routed(target_priority, action_name) && input.is_action_pressed(action_name)
    }

    /// Returns `true` if `action_name` is routed to `target_priority` and was just pressed this frame.
    #[must_use]
    pub fn is_action_just_pressed(
        &self,
        input: &InputManager,
        target_priority: InputContextPriority,
        action_name: &str,
    ) -> bool {
        self.is_action_routed(target_priority, action_name)
            && input.is_action_just_pressed(action_name)
    }

    /// Evaluates a clamped analog axis inside `target_priority` using an explicit [`ActionMap`].
    #[must_use]
    pub fn get_axis(
        &self,
        map: &ActionMap,
        input: &InputManager,
        target_priority: InputContextPriority,
        axis_name: &str,
    ) -> f32 {
        if !self.is_action_routed(target_priority, axis_name) {
            return 0.0;
        }
        map.get_axis(input, axis_name)
    }
}
