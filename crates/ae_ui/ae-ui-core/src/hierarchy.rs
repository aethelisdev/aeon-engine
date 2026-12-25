// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared headless ECS UI hierarchy queries enforcing unified cycle-safe ancestor bounds.

use ae_ecs::{Entity, World};
use ae_plugin_api::{Parent, UiCanvasGroup};

/// Unified maximum ancestor traversal depth when inspecting UI hierarchy chains.
pub const MAX_CANVAS_GROUP_ANCESTOR_DEPTH: usize = 256;

/// Returns `true` when `entity` and every enclosing [`UiCanvasGroup`] permit interaction,
/// honoring [`UiCanvasGroup::ignore_parent_groups`] and terminating safely on cycles.
#[must_use]
pub fn is_canvas_group_chain_interactable(world: &World, entity: Entity) -> bool {
    let mut current = Some(entity);
    let mut depth = 0usize;
    while let Some(node) = current
        && depth < MAX_CANVAS_GROUP_ANCESTOR_DEPTH
    {
        if let Ok(group) = world.get_copied::<UiCanvasGroup>(node) {
            if !group.interactable {
                return false;
            }
            if group.ignore_parent_groups {
                break;
            }
        }
        current = world.get_copied::<Parent>(node).ok().map(|p| p.0);
        depth += 1;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_canvas_group_chain_respects_ignore_parent_groups_and_cycles() {
        let mut world = World::new();
        let disabled_root = world.spawn((UiCanvasGroup {
            interactable: false,
            ..Default::default()
        },));
        let blocked_child = world.spawn((Parent(disabled_root),));
        let escaped_child = world.spawn((
            Parent(disabled_root),
            UiCanvasGroup {
                interactable: true,
                ignore_parent_groups: true,
                ..Default::default()
            },
        ));
        let self_disabled_escaped = world.spawn((
            Parent(disabled_root),
            UiCanvasGroup {
                interactable: false,
                ignore_parent_groups: true,
                ..Default::default()
            },
        ));

        assert!(!is_canvas_group_chain_interactable(&world, blocked_child));
        assert!(is_canvas_group_chain_interactable(&world, escaped_child));
        assert!(!is_canvas_group_chain_interactable(
            &world,
            self_disabled_escaped
        ));

        // Negative case: cyclic Parent pointers must terminate safely instead of looping forever.
        let cycle_a = world.spawn(());
        let cycle_b = world.spawn((Parent(cycle_a),));
        let _ = world.insert_one(cycle_a, Parent(cycle_b));
        assert!(is_canvas_group_chain_interactable(&world, cycle_a));
    }
}
