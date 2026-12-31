// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-player UI focus routing (`LocalPlayerId`, `focused_entity[player]`), modal focus
//! trapping, pre-modal focus restoration, and deterministic nearest-neighbor `FallbackFocus`.

use super::layer_stack::UiLayerStack;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiButton, UiCheckbox, UiDropdown, UiElement, UiKeybindWidget, UiRadioOption,
    UiScrollBar, UiSlider, UiSpinBox, UiTextInput,
};
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_ANCESTOR_DEPTH: usize = 256;

/// Stable local multiplayer slot identifier isolating UI focus, layer ownership, and input routing.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct LocalPlayerId(pub u8);

/// Diagnostic cause describing why a player's active focus target transitioned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UiFocusChangeReason {
    /// Focus was set explicitly by application/navigation input.
    Explicit,
    /// Focus was snapped inside an opening modal trap.
    ModalTrap,
    /// Focus was restored back to the saved pre-modal target when the modal closed.
    ModalRestored,
    /// Previous focus despawned/disabled/hid and recovered cleanly via nearest-neighbor `FallbackFocus`.
    FallbackNearest,
    /// Focus was explicitly cleared or no valid focusable target remained.
    Cleared,
}

/// Per-player focus ownership snapshot including saved pre-modal restoration stack.
#[derive(Debug, Clone, Default)]
pub struct UiPlayerFocusState {
    /// Currently focused entity for this local player.
    pub focused_entity: Option<Entity>,
    /// Last known logical center `[x, y]` of [`Self::focused_entity`] used by `FallbackFocus`.
    pub last_focus_center: Option<[f32; 2]>,
    /// Stack of `(trap_root_entity, saved_pre_trap_focus)` restored on modal dismissal.
    pub modal_restore_stack: Vec<(Entity, Entity)>,
    /// Cause of the most recent focus transition.
    pub last_reason: Option<UiFocusChangeReason>,
}

/// Manages per-player UI focus (`focused_entity[player]`), modal focus traps, and `FallbackFocus`.
#[derive(Debug, Clone, Default)]
pub struct UiFocusManager {
    players: BTreeMap<LocalPlayerId, UiPlayerFocusState>,
}

impl UiFocusManager {
    /// Creates an empty focus manager with no active focus targets.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the currently focused entity for `player`, if any.
    #[must_use]
    pub fn focused_entity(&self, player: LocalPlayerId) -> Option<Entity> {
        self.players.get(&player).and_then(|s| s.focused_entity)
    }

    /// Borrows the complete [`UiPlayerFocusState`] for `player`, if initialized.
    #[must_use]
    pub fn player_state(&self, player: LocalPlayerId) -> Option<&UiPlayerFocusState> {
        self.players.get(&player)
    }

    /// Clears focus for `player` explicitly.
    pub fn clear_focus(&mut self, player: LocalPlayerId) {
        let state = self.players.entry(player).or_default();
        state.focused_entity = None;
        state.last_reason = Some(UiFocusChangeReason::Cleared);
    }

    /// Attempts to assign `target` as `focused_entity[player]` while strictly enforcing focusability
    /// and any active modal focus trap inside `layers`.
    ///
    /// Returns the resulting active focus entity (unchanged if `target` was rejected outside the
    /// active modal trap or non-focusable).
    pub fn set_focus(
        &mut self,
        player: LocalPlayerId,
        target: Option<Entity>,
        world: &World,
        layout: &SolvedCanvasLayout,
        layers: &UiLayerStack,
    ) -> Option<Entity> {
        let Some(candidate) = target else {
            self.clear_focus(player);
            return None;
        };

        let trap_root = layers.top_focus_trap_root(player);
        if !is_candidate_valid(world, layout, candidate, trap_root) {
            return self.focused_entity(player);
        }

        let center = layout.get(candidate).map(|n| n.rect.center());
        let state = self.players.entry(player).or_default();
        if let Some(trap) = trap_root
            && let Some(prev) = state.focused_entity
            && prev != candidate
            && !is_descendant_or_self(world, prev, trap)
        {
            state.modal_restore_stack.push((trap, prev));
            state.last_reason = Some(UiFocusChangeReason::ModalTrap);
        } else {
            state.last_reason = Some(UiFocusChangeReason::Explicit);
        }
        state.focused_entity = Some(candidate);
        state.last_focus_center = center;
        Some(candidate)
    }

    /// Called when a focus-trapping layer rooted at `trap_root` enters atop the stack: saves any
    /// prior focus outside the trap and shifts focus onto the first valid descendant inside `trap_root`.
    pub fn enter_modal_trap(
        &mut self,
        player: LocalPlayerId,
        trap_root: Entity,
        world: &World,
        layout: &SolvedCanvasLayout,
    ) -> Option<Entity> {
        let state = self.players.entry(player).or_default();
        if let Some(prev) = state.focused_entity
            && !is_descendant_or_self(world, prev, trap_root)
        {
            state.modal_restore_stack.push((trap_root, prev));
        }

        let anchor = state.last_focus_center;
        let next = pick_fallback_candidate(world, layout, Some(trap_root), anchor);
        state.focused_entity = next;
        state.last_focus_center = next.and_then(|e| layout.get(e).map(|n| n.rect.center()));
        state.last_reason = Some(if next.is_some() {
            UiFocusChangeReason::ModalTrap
        } else {
            UiFocusChangeReason::Cleared
        });
        next
    }

    /// Called when a layer rooted at `closed_root` is popped: restores pre-modal focus if it
    /// remains valid inside the new active scope, or falls back to [`Self::reconcile_focus_or_fallback`].
    pub fn on_layer_closed(
        &mut self,
        player: LocalPlayerId,
        closed_root: Entity,
        world: &World,
        layout: &SolvedCanvasLayout,
        layers: &UiLayerStack,
    ) -> Option<Entity> {
        let trap_root = layers.top_focus_trap_root(player);
        let state = self.players.entry(player).or_default();

        while let Some(&(saved_trap, restored)) = state.modal_restore_stack.last() {
            if saved_trap != closed_root {
                break;
            }
            state.modal_restore_stack.pop();
            if is_candidate_valid(world, layout, restored, trap_root) {
                state.focused_entity = Some(restored);
                state.last_focus_center = layout.get(restored).map(|n| n.rect.center());
                state.last_reason = Some(UiFocusChangeReason::ModalRestored);
                return Some(restored);
            }
        }

        self.reconcile_focus_or_fallback(player, world, layout, layers)
    }

    /// Validates `focused_entity[player]` against current ECS visibility, enabled flags, solved
    /// bounds, and active modal traps.
    ///
    /// When the current target was despawned, hidden, disabled, or stranded outside an active modal
    /// trap, deterministically activates **`FallbackFocus`**: selects the nearest valid focusable
    /// entity to the last known focus center (tie-breaking by `tab_index` then entity ID).
    pub fn reconcile_focus_or_fallback(
        &mut self,
        player: LocalPlayerId,
        world: &World,
        layout: &SolvedCanvasLayout,
        layers: &UiLayerStack,
    ) -> Option<Entity> {
        let trap_root = layers.top_focus_trap_root(player);
        let state = self.players.entry(player).or_default();

        if let Some(current) = state.focused_entity
            && is_candidate_valid(world, layout, current, trap_root)
        {
            state.last_focus_center = layout.get(current).map(|n| n.rect.center());
            return Some(current);
        }

        let fallback = pick_fallback_candidate(world, layout, trap_root, state.last_focus_center);
        state.focused_entity = fallback;
        state.last_focus_center = fallback.and_then(|e| layout.get(e).map(|n| n.rect.center()));
        state.last_reason = Some(if fallback.is_some() {
            UiFocusChangeReason::FallbackNearest
        } else {
            UiFocusChangeReason::Cleared
        });
        fallback
    }

    /// Clears focus and modal restoration references targeting entities no longer alive in `world`,
    /// preserving focus owned by surviving entities (such as persistent HUD or loading screens).
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        let mut pruned = 0usize;
        for state in self.players.values_mut() {
            if let Some(focused) = state.focused_entity
                && !world.contains(focused)
            {
                state.focused_entity = None;
                state.last_focus_center = None;
                state.last_reason = Some(UiFocusChangeReason::Cleared);
                pruned += 1;
            }
            let before = state.modal_restore_stack.len();
            state
                .modal_restore_stack
                .retain(|&(trap, prev)| world.contains(trap) && world.contains(prev));
            pruned += before - state.modal_restore_stack.len();
        }
        pruned
    }
}

/// Returns `true` when `entity` equals `ancestor` or reaches `ancestor` via [`Parent`] links.
///
/// Guards against corrupted cycles cleanly via a bounded traversal step limit.
#[must_use]
pub fn is_descendant_or_self(world: &World, entity: Entity, ancestor: Entity) -> bool {
    let mut cursor = Some(entity);
    let mut steps = 0_usize;
    while let Some(curr) = cursor {
        if curr == ancestor {
            return true;
        }
        steps += 1;
        if steps >= MAX_ANCESTOR_DEPTH {
            return false;
        }
        cursor = world.get_copied::<Parent>(curr).ok().map(|p| p.0);
    }
    false
}

/// Returns `true` when `entity` can hold UI keyboard/gamepad focus (explicit `tab_index` or
/// interactive control, alive in `world`, interactable across ancestor [`UiCanvasGroup`]s).
#[must_use]
pub fn is_node_focusable(world: &World, entity: Entity) -> bool {
    let Ok(elem) = world.get_copied::<UiElement>(entity) else {
        return false;
    };
    if !elem.visible {
        return false;
    }

    if let Ok(button) = world.inspect::<UiButton, _>(entity, |b| b.is_enabled)
        && !button
    {
        return false;
    }
    if let Ok(spin) = world.inspect::<UiSpinBox, _>(entity, |s| s.is_enabled)
        && !spin
    {
        return false;
    }
    if let Ok(radio) = world.inspect::<UiRadioOption, _>(entity, |r| r.is_enabled)
        && !radio
    {
        return false;
    }
    if let Ok(input_enabled) = world.inspect::<UiTextInput, _>(entity, |i| i.is_enabled)
        && !input_enabled
    {
        return false;
    }
    if let Ok(dd_enabled) = world.inspect::<UiDropdown, _>(entity, |d| d.is_enabled)
        && !dd_enabled
    {
        return false;
    }
    if let Ok(sb_enabled) = world.inspect::<UiScrollBar, _>(entity, |s| s.is_enabled)
        && !sb_enabled
    {
        return false;
    }
    if let Ok(kb_enabled) = world.inspect::<UiKeybindWidget, _>(entity, |k| k.is_enabled)
        && !kb_enabled
    {
        return false;
    }

    let interactive_widget = elem.tab_index.is_some()
        || world.has::<UiButton>(entity)
        || world.has::<UiSlider>(entity)
        || world.has::<UiCheckbox>(entity)
        || world.has::<UiSpinBox>(entity)
        || world.has::<UiRadioOption>(entity)
        || world.has::<UiDropdown>(entity)
        || world.has::<UiScrollBar>(entity)
        || world.has::<UiKeybindWidget>(entity)
        || world.has::<UiTextInput>(entity);
    if !interactive_widget {
        return false;
    }

    ae_ui_core::is_canvas_group_chain_interactable(world, entity)
}

pub(crate) fn is_candidate_valid(
    world: &World,
    layout: &SolvedCanvasLayout,
    entity: Entity,
    trap_root: Option<Entity>,
) -> bool {
    let Some(node) = layout.get(entity) else {
        return false;
    };
    if !node.visible || node.rect.width() <= 0.0 || node.rect.height() <= 0.0 {
        return false;
    }
    if !is_node_focusable(world, entity) {
        return false;
    }
    if let Some(root) = trap_root
        && !is_descendant_or_self(world, entity, root)
    {
        return false;
    }
    true
}

fn pick_fallback_candidate(
    world: &World,
    layout: &SolvedCanvasLayout,
    trap_root: Option<Entity>,
    reference_center: Option<[f32; 2]>,
) -> Option<Entity> {
    let mut best: Option<(f32, i32, u64, Entity)> = None;
    for &entity in layout.ordered_entities() {
        if !is_candidate_valid(world, layout, entity, trap_root) {
            continue;
        }
        let Some(node) = layout.get(entity) else {
            continue;
        };
        let dist_sq = match reference_center {
            Some(ref_pt) => {
                let c = node.rect.center();
                let dx = c[0] - ref_pt[0];
                let dy = c[1] - ref_pt[1];
                let raw = dx * dx + dy * dy;
                if raw.is_finite() { raw } else { f32::MAX }
            }
            None => 0.0,
        };
        let tab = world
            .get_copied::<UiElement>(entity)
            .ok()
            .and_then(|e| e.tab_index)
            .unwrap_or(i32::MAX);
        let bits = entity.to_bits().get();

        let better = match best {
            None => true,
            Some((b_dist, b_tab, b_bits, _)) => {
                (dist_sq < b_dist - 1e-4)
                    || ((dist_sq - b_dist).abs() <= 1e-4
                        && (tab < b_tab || (tab == b_tab && bits < b_bits)))
            }
        };
        if better {
            best = Some((dist_sq, tab, bits, entity));
        }
    }
    best.map(|(_, _, _, e)| e)
}
