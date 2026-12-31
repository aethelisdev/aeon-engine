// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Priority-ordered UI presentation layer stack (`Game`, `Menu`, `Overlay`, `Popup`, `Modal`,
//! `Toast`) with input blocking, modal focus trap boundaries, and `dismiss_on_outside_click`.

use super::focus::{LocalPlayerId, is_descendant_or_self};
use ae_ecs::{Entity, World};
use serde::{Deserialize, Serialize};

/// Semantic Z/interaction tier inside a [`UiLayerStack`] ordered from lowest (`Game`) to highest
/// (`Toast`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum UiLayerKind {
    /// Diegetic or gameplay HUD layer (`z`-bottom, usually non-blocking).
    #[default]
    Game = 0,
    /// Full-screen or primary navigation menu layer.
    Menu = 1,
    /// Persistent non-blocking overlay bars, minimap containers, or telemetry.
    Overlay = 2,
    /// Transient dropdowns, context menus, or tooltips (`dismiss_on_outside_click`).
    Popup = 3,
    /// Blocking dialog layer trapping keyboard/gamepad focus until dismissed.
    Modal = 4,
    /// Non-blocking temporary toast notifications drawn above modals.
    Toast = 5,
}

/// Active layer registration entry inside [`UiLayerStack`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiLayerEntry {
    /// Deterministic caller- or stack-assigned layer handle ID.
    pub layer_id: u64,
    /// Semantic layer tier.
    pub kind: UiLayerKind,
    /// Root ECS entity of this layer's subtree.
    pub root_entity: Entity,
    /// Prevents hit-testing and input propagation to layers stacked below this entry.
    pub blocks_below_input: bool,
    /// Constrains [`UiFocusManager`](super::UiFocusManager) traversal strictly inside [`Self::root_entity`].
    pub traps_focus: bool,
    /// Dismisses this layer automatically when the user clicks outside [`Self::root_entity`].
    pub dismiss_on_outside_click: bool,
    /// Optional local player owner (`None` = global/shared layer affecting every player).
    pub owner_player: Option<LocalPlayerId>,
    /// Intra-tier painter sorting order (higher sits atop earlier entries in the same [`UiLayerKind`]).
    pub sorting_order: i32,
    /// Monotonic insertion sequence guaranteeing deterministic total ordering on equal `(kind, sorting_order)`.
    pub push_sequence: u64,
}

/// Priority-ordered stack managing UI presentation tiers, modal focus traps, input occlusion,
/// and outside-click popup/modal dismissal.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiLayerStack {
    entries: Vec<UiLayerEntry>,
    next_id: u64,
    next_sequence: u64,
}

impl UiLayerStack {
    /// Creates an empty [`UiLayerStack`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            next_id: 1,
            next_sequence: 1,
        }
    }

    /// Returns all active layers ordered from lowest priority to highest topmost priority.
    #[must_use]
    pub fn layers(&self) -> &[UiLayerEntry] {
        &self.entries
    }

    /// Returns total active layer count.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when zero layers are pushed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Pushes a layer onto the stack with tier-appropriate defaults and returns its assigned `layer_id`.
    pub fn push_layer(
        &mut self,
        kind: UiLayerKind,
        root_entity: Entity,
        owner_player: Option<LocalPlayerId>,
        sorting_order: i32,
        dismiss_on_outside_click: bool,
    ) -> u64 {
        let blocks_below_input = matches!(kind, UiLayerKind::Menu | UiLayerKind::Modal);
        let traps_focus = matches!(kind, UiLayerKind::Modal | UiLayerKind::Menu);
        self.push_configured(UiLayerEntry {
            layer_id: 0,
            kind,
            root_entity,
            blocks_below_input,
            traps_focus,
            dismiss_on_outside_click,
            owner_player,
            sorting_order,
            push_sequence: 0,
        })
    }

    /// Pushes a fully customized [`UiLayerEntry`], assigning canonical `layer_id` and `push_sequence`.
    pub fn push_configured(&mut self, mut entry: UiLayerEntry) -> u64 {
        let id = if entry.layer_id == 0 {
            let assigned = self.next_id;
            self.next_id = self.next_id.saturating_add(1);
            assigned
        } else {
            self.next_id = self.next_id.max(entry.layer_id.saturating_add(1));
            entry.layer_id
        };
        entry.layer_id = id;
        entry.push_sequence = self.next_sequence;
        self.next_sequence = self.next_sequence.saturating_add(1);
        self.entries.push(entry);
        self.entries
            .sort_by_key(|e| (e.kind, e.sorting_order, e.push_sequence));
        id
    }

    /// Removes and returns the layer identified by `layer_id`, if present.
    pub fn pop_by_id(&mut self, layer_id: u64) -> Option<UiLayerEntry> {
        let idx = self.entries.iter().position(|e| e.layer_id == layer_id)?;
        Some(self.entries.remove(idx))
    }

    /// Removes all layer entries backed by `root_entity` and returns how many were removed.
    pub fn remove_by_root(&mut self, root_entity: Entity) -> usize {
        let before = self.entries.len();
        self.entries.retain(|e| e.root_entity != root_entity);
        before.saturating_sub(self.entries.len())
    }

    /// Removes all layer entries (including modal focus traps and input blockers) whose
    /// `root_entity` is no longer alive in `world`.
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        let before = self.entries.len();
        self.entries.retain(|e| world.contains(e.root_entity));
        before.saturating_sub(self.entries.len())
    }

    /// Returns the topmost layer entry relevant to `player` (matching `owner_player == Some(player)`
    /// or shared `owner_player == None`), if any.
    #[must_use]
    pub fn top_layer_for_player(&self, player: LocalPlayerId) -> Option<&UiLayerEntry> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.owner_player.is_none() || e.owner_player == Some(player))
    }

    /// Returns the topmost input-blocking layer for `player`, if any.
    ///
    /// Pointer hits targeting entities outside this blocking layer's subtree must be rejected so
    /// clicks never bleed through a modal dialog onto underlying HUD buttons.
    #[must_use]
    pub fn top_blocking_layer(&self, player: LocalPlayerId) -> Option<&UiLayerEntry> {
        self.entries.iter().rev().find(|e| {
            e.blocks_below_input && (e.owner_player.is_none() || e.owner_player == Some(player))
        })
    }

    /// Returns the topmost layer subtree root that actively traps focus for `player`.
    #[must_use]
    pub fn top_focus_trap_root(&self, player: LocalPlayerId) -> Option<Entity> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.traps_focus && (e.owner_player.is_none() || e.owner_player == Some(player)))
            .map(|e| e.root_entity)
    }

    /// Evaluates whether an entity belongs to an interactable (unblocked) layer for `player`.
    ///
    /// Returns `true` when zero blocking layers exist or `entity` is a descendant of (or sits above)
    /// the topmost blocking layer root.
    #[must_use]
    pub fn is_entity_unblocked_for_player(
        &self,
        world: &World,
        player: LocalPlayerId,
        entity: Entity,
    ) -> bool {
        let Some(blocking_idx) = self.entries.iter().rposition(|e| {
            e.blocks_below_input && (e.owner_player.is_none() || e.owner_player == Some(player))
        }) else {
            return true;
        };

        self.entries[blocking_idx..].iter().any(|layer| {
            (layer.owner_player.is_none() || layer.owner_player == Some(player))
                && is_descendant_or_self(world, entity, layer.root_entity)
        })
    }

    /// Processes a primary pointer down on `hit_entity` for `player` and pops topmost layers
    /// flagged with `dismiss_on_outside_click` whenever `hit_entity` lies outside their subtree.
    ///
    /// Stops descending at the first input-blocking layer (`blocks_below_input`) so clicking the
    /// backdrop of a modal dismisses that modal without leaking down to menus underneath.
    ///
    /// Returns the ordered list of dismissed [`UiLayerEntry`] items.
    pub fn dismiss_outside_clicked_layers(
        &mut self,
        world: &World,
        player: LocalPlayerId,
        hit_entity: Option<Entity>,
    ) -> Vec<UiLayerEntry> {
        let mut to_remove_ids = Vec::new();
        for entry in self.entries.iter().rev() {
            if entry.owner_player.is_some() && entry.owner_player != Some(player) {
                continue;
            }
            let clicked_inside =
                hit_entity.is_some_and(|hit| is_descendant_or_self(world, hit, entry.root_entity));
            if clicked_inside {
                if entry.blocks_below_input {
                    break;
                }
                continue;
            }
            if entry.dismiss_on_outside_click {
                to_remove_ids.push(entry.layer_id);
            }
            if entry.blocks_below_input {
                break;
            }
        }

        let mut dismissed = Vec::with_capacity(to_remove_ids.len());
        for id in to_remove_ids {
            if let Some(entry) = self.pop_by_id(id) {
                dismissed.push(entry);
            }
        }
        dismissed
    }
}
