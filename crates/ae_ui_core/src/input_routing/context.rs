// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless priority-layered UI Input Context & Action Routing (`UiActionRouter`) synchronizing
//! active UI menus/modals/text inputs cleanly without letting gameplay bindings bleed through.

use crate::layers::LocalPlayerId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Logical UI action routed across [`UiActionRouter`] contexts.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum UiLogicalAction {
    /// Directional focus step upward.
    NavUp,
    /// Directional focus step downward.
    NavDown,
    /// Directional focus step left.
    NavLeft,
    /// Directional focus step right.
    NavRight,
    /// Primary UI submit / accept.
    Confirm,
    /// Back / close / cancel action.
    Cancel,
    /// Previous tab / left shoulder (`LB`, `Shift+Tab`).
    TabPrev,
    /// Next tab / right shoulder (`RB`, `Tab`).
    TabNext,
    /// Previous page / left trigger (`LT`, `PageUp`).
    PageUp,
    /// Next page / right trigger (`RT`, `PageDown`).
    PageDown,
    /// Application-defined custom UI action bar binding (e.g., `"inventory_sort"`, `"drop_item"`).
    Custom(String),
}

/// Priority tier isolating gameplay actions from menus, modals, and active text input.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum UiInputContextTier {
    /// Underlying gameplay layer (`Game`).
    #[default]
    Gameplay = 0,
    /// Non-blocking HUD overlay.
    Overlay = 1,
    /// Active menu navigation stack.
    Menu = 2,
    /// Blocking modal dialog or popup context.
    Modal = 3,
    /// Active text input swallowing character/navigation bindings cleanly.
    TextEdit = 4,
    /// Topmost system/debug override tier.
    System = 5,
}

/// Active context registration pushed onto [`UiActionRouter`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiInputContextEntry {
    /// Unique identifier for pushing/popping this context.
    pub context_id: String,
    /// Priority tier sorting above lower layers.
    pub tier: UiInputContextTier,
    /// Optional local player scope (`None` = applies globally across all local players).
    pub owner_player: Option<LocalPlayerId>,
    /// Actions explicitly handled and consumed by this context.
    pub handled_actions: BTreeSet<UiLogicalAction>,
    /// When `true`, swallows any unhandled actions so they do not fall through to lower tiers.
    pub consume_unhandled: bool,
    push_sequence: u64,
}

impl UiInputContextEntry {
    /// Builds a standard UI navigation context owning directional nav, confirm, cancel, shoulder
    /// tabs, and page actions while optionally blocking unhandled gameplay actions underneath.
    #[must_use]
    pub fn standard_ui(
        context_id: impl Into<String>,
        tier: UiInputContextTier,
        owner_player: Option<LocalPlayerId>,
        consume_unhandled: bool,
    ) -> Self {
        let mut handled = BTreeSet::new();
        for act in [
            UiLogicalAction::NavUp,
            UiLogicalAction::NavDown,
            UiLogicalAction::NavLeft,
            UiLogicalAction::NavRight,
            UiLogicalAction::Confirm,
            UiLogicalAction::Cancel,
            UiLogicalAction::TabPrev,
            UiLogicalAction::TabNext,
            UiLogicalAction::PageUp,
            UiLogicalAction::PageDown,
        ] {
            handled.insert(act);
        }
        Self {
            context_id: context_id.into(),
            tier,
            owner_player,
            handled_actions: handled,
            consume_unhandled,
            push_sequence: 0,
        }
    }
}

/// Deterministic decision returned by [`UiActionRouter::route_action`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiActionRoutingOutcome {
    /// Top matching context claims and executes this action.
    Handled {
        /// Identifier of the claiming context.
        context_id: String,
        /// Tier at which the action matched.
        tier: UiInputContextTier,
    },
    /// Action was swallowed by an opaque higher context (`consume_unhandled == true`).
    Blocked {
        /// Blocking context that swallowed the input.
        blocking_context_id: String,
        /// Blocking tier.
        tier: UiInputContextTier,
    },
    /// No active UI context claimed or blocked the action; pass through to underlying gameplay.
    PassThroughToGameplay,
}

/// Priority-ordered per-player / global UI Input Context & Action Router.
#[derive(Debug, Clone, Default)]
pub struct UiActionRouter {
    contexts: Vec<UiInputContextEntry>,
    next_sequence: u64,
}

impl UiActionRouter {
    /// Creates an empty [`UiActionRouter`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            contexts: Vec::new(),
            next_sequence: 1,
        }
    }

    /// Pushes or updates a context entry sorted by `(tier, push_sequence)`.
    pub fn push_context(&mut self, mut entry: UiInputContextEntry) {
        self.contexts.retain(|c| {
            !(c.context_id == entry.context_id && c.owner_player == entry.owner_player)
        });
        entry.push_sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.contexts.push(entry);
        self.contexts.sort_by_key(|c| (c.tier, c.push_sequence));
    }

    /// Removes any context named `context_id` matching `owner_player` (or all matching if `None`).
    pub fn pop_context(&mut self, context_id: &str, owner_player: Option<LocalPlayerId>) -> bool {
        let before = self.contexts.len();
        self.contexts.retain(|c| {
            if c.context_id != context_id {
                return true;
            }
            if let Some(p) = owner_player {
                c.owner_player != Some(p)
            } else {
                false
            }
        });
        self.contexts.len() != before
    }

    /// Returns currently stacked contexts ordered lowest-to-highest priority.
    #[must_use]
    pub fn contexts(&self) -> &[UiInputContextEntry] {
        &self.contexts
    }

    /// Routes `action` for `player` top-down across active contexts.
    #[must_use]
    pub fn route_action(
        &self,
        player: LocalPlayerId,
        action: &UiLogicalAction,
    ) -> UiActionRoutingOutcome {
        for ctx in self.contexts.iter().rev() {
            if ctx.owner_player.is_some() && ctx.owner_player != Some(player) {
                continue;
            }
            if ctx.handled_actions.contains(action) {
                return UiActionRoutingOutcome::Handled {
                    context_id: ctx.context_id.clone(),
                    tier: ctx.tier,
                };
            }
            if ctx.consume_unhandled {
                return UiActionRoutingOutcome::Blocked {
                    blocking_context_id: ctx.context_id.clone(),
                    tier: ctx.tier,
                };
            }
        }
        UiActionRoutingOutcome::PassThroughToGameplay
    }
}
