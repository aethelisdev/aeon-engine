// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Granular per-entity dirty flagging with [`DirtyReason`] trace history and
//! [`UiRelayoutBoundary`] parent-bubbling isolation.

use ae_ecs::{Entity, World};
use ae_plugin_api::{Parent, UiCanvas, UiDirtyFlags, UiRelayoutBoundary};
use std::collections::{BTreeMap, BTreeSet};

/// Explicit diagnostic cause explaining why a UI entity was invalidated during a frame.
///
/// Surfaced directly by `UiInspectorTrace` (`U1.5`) and Live UI Debugger (`U7.1`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DirtyReason {
    /// Entity was newly spawned or initialized without prior solved geometry.
    InitialSpawn,
    /// `UiElement` layout geometry (`anchored_position`, `size_delta`, `anchor`, `pivot`) changed.
    TransformChanged,
    /// `UiPadding`, `UiSizeConstraint`, `UiAspectRatio`, or `UiLayoutGroup` settings changed.
    ConstraintChanged,
    /// Rendered text string, font size, wrapping width, or locale token changed.
    TextChanged,
    /// Entity parent/child hierarchy or `ignore_layout` status changed.
    HierarchyChanged,
    /// Stylesheet token, theme, or color override changed.
    StyleChanged,
    /// Ancestor [`UiCanvas`] resolution or DPI scale factor changed.
    CanvasScaleChanged,
    /// Post-layout [`UiRenderTransform`](ae_plugin_api::UiRenderTransform) matrix changed.
    RenderTransformChanged,
    /// Accessibility semantics (`role`, `label`, `value`, `disabled`) changed.
    SemanticsChanged,
}

/// Accumulated dirty state and causal reasons recorded for one entity.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EntityDirtyRecord {
    /// Combined per-domain invalidation flags.
    pub flags: UiDirtyFlags,
    /// Ordered deduplicated list of triggers that dirtied this entity since last clear.
    pub reasons: Vec<DirtyReason>,
}

impl EntityDirtyRecord {
    /// Records `flags` and appends `reason` if not already recorded in this cycle.
    fn merge(&mut self, flags: UiDirtyFlags, reason: DirtyReason) {
        self.flags.layout_dirty |= flags.layout_dirty;
        self.flags.paint_dirty |= flags.paint_dirty;
        self.flags.render_transform_dirty |= flags.render_transform_dirty;
        self.flags.style_dirty |= flags.style_dirty;
        self.flags.semantics_dirty |= flags.semantics_dirty;
        if !self.reasons.contains(&reason) {
            self.reasons.push(reason);
        }
    }
}

/// Deterministic invalidation tracker respecting [`UiRelayoutBoundary`] subtree isolation.
#[derive(Debug, Clone, Default)]
pub struct UiDirtyTracker {
    records: BTreeMap<u64, EntityDirtyRecord>,
    dirty_relayout_roots: BTreeSet<u64>,
    full_tree_layout_dirty: bool,
}

impl UiDirtyTracker {
    /// Creates an empty dirty tracker.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks the entire UI tree for a full layout pass (e.g. viewport resize or canvas scale change).
    pub fn mark_full_layout_dirty(&mut self, reason: DirtyReason) {
        self.full_tree_layout_dirty = true;
        let _ = reason;
    }

    /// Returns `true` when global viewport/canvas scaling demands a root layout pass.
    #[must_use]
    pub const fn is_full_tree_layout_dirty(&self) -> bool {
        self.full_tree_layout_dirty
    }

    /// Marks `entity` dirty with `flags` and `reason`, updating its ECS [`UiDirtyFlags`] when
    /// attached and bubbling `layout_dirty` upward only until hitting an active [`UiRelayoutBoundary`].
    ///
    /// Returns the entity bits of the resolved relayout root (`UiRelayoutBoundary`, `UiCanvas`,
    /// or top-most ancestor reached).
    pub fn mark_dirty(
        &mut self,
        world: &mut World,
        entity: Entity,
        flags: UiDirtyFlags,
        reason: DirtyReason,
    ) -> Option<Entity> {
        if !world.contains(entity) {
            return None;
        }
        Self::sync_entity_ecs_flags(world, entity, flags);
        self.records
            .entry(entity.to_bits().get())
            .or_default()
            .merge(flags, reason);

        if !flags.layout_dirty {
            return None;
        }

        // Bubble layout invalidation upward, stopping strictly at the first active
        // UiRelayoutBoundary or UiCanvas root so isolated panels never invalidate siblings.
        let mut cursor = entity;
        let mut guard = 0usize;
        let root_hit = loop {
            guard += 1;
            if guard > 512 {
                break cursor;
            }
            if cursor != entity
                && (world
                    .get_copied::<UiRelayoutBoundary>(cursor)
                    .is_ok_and(|b| b.isolate_layout)
                    || world.has::<UiCanvas>(cursor))
            {
                break cursor;
            }
            let parent_ent = world.get_copied::<Parent>(cursor).ok().map(|p| p.0);
            let Some(parent) = parent_ent else {
                break cursor;
            };
            if !world.contains(parent) {
                break cursor;
            }
            Self::sync_entity_ecs_flags(
                world,
                parent,
                UiDirtyFlags {
                    layout_dirty: true,
                    ..UiDirtyFlags::clean()
                },
            );
            self.records
                .entry(parent.to_bits().get())
                .or_default()
                .merge(
                    UiDirtyFlags {
                        layout_dirty: true,
                        ..UiDirtyFlags::clean()
                    },
                    reason,
                );
            // Stop immediately if `parent` itself is an active relayout boundary or canvas root.
            if world
                .get_copied::<UiRelayoutBoundary>(parent)
                .is_ok_and(|b| b.isolate_layout)
                || world.has::<UiCanvas>(parent)
            {
                break parent;
            }
            cursor = parent;
        };

        self.dirty_relayout_roots.insert(root_hit.to_bits().get());
        Some(root_hit)
    }

    fn sync_entity_ecs_flags(world: &mut World, entity: Entity, flags: UiDirtyFlags) {
        let _ = world.mutate::<UiDirtyFlags, _>(entity, |ecs_flags| {
            ecs_flags.layout_dirty |= flags.layout_dirty;
            ecs_flags.paint_dirty |= flags.paint_dirty;
            ecs_flags.render_transform_dirty |= flags.render_transform_dirty;
            ecs_flags.style_dirty |= flags.style_dirty;
            ecs_flags.semantics_dirty |= flags.semantics_dirty;
        });
    }

    /// Returns recorded dirty reasons and flags for `entity`, if any.
    #[must_use]
    pub fn record_for(&self, entity: Entity) -> Option<&EntityDirtyRecord> {
        self.records.get(&entity.to_bits().get())
    }

    /// Returns deterministically ordered entity bit IDs of currently dirty relayout roots.
    #[must_use]
    pub fn dirty_relayout_roots(&self) -> Vec<Entity> {
        self.dirty_relayout_roots
            .iter()
            .filter_map(|&bits| Entity::from_bits(bits))
            .collect()
    }

    /// Returns `true` when any entity requires paint, render-transform, or layout work.
    #[must_use]
    pub fn has_any_dirty(&self) -> bool {
        self.full_tree_layout_dirty
            || !self.dirty_relayout_roots.is_empty()
            || self.records.values().any(|r| r.flags.is_any_dirty())
    }

    /// Removes dirty records and relayout root references for entities no longer alive in `world`.
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        let before_records = self.records.len();
        self.records
            .retain(|&bits, _| Entity::from_bits(bits).is_some_and(|e| world.contains(e)));
        let before_roots = self.dirty_relayout_roots.len();
        self.dirty_relayout_roots
            .retain(|&bits| Entity::from_bits(bits).is_some_and(|e| world.contains(e)));
        (before_records - self.records.len()) + (before_roots - self.dirty_relayout_roots.len())
    }

    /// Clears in-memory dirty records after a clean render pass without requiring `&mut World`.
    pub fn clear_records_only(&mut self) {
        self.records.clear();
        self.dirty_relayout_roots.clear();
        self.full_tree_layout_dirty = false;
    }

    /// Merges and drains pending dirty records from an auxiliary [`UiDirtyTracker`] (`other`).
    pub fn merge_and_drain_from(&mut self, other: &mut UiDirtyTracker) {
        self.full_tree_layout_dirty |= other.full_tree_layout_dirty;
        self.dirty_relayout_roots
            .extend(other.dirty_relayout_roots.iter().copied());
        for (&bits, rec) in &other.records {
            let entry = self.records.entry(bits).or_default();
            for &reason in &rec.reasons {
                entry.merge(rec.flags, reason);
            }
        }
        other.clear_records_only();
    }

    /// Clears all tracked dirty flags in both the tracker and live [`UiDirtyFlags`] components.
    pub fn clear_all(&mut self, world: &mut World) {
        for flags in world.query_mut::<&mut UiDirtyFlags>() {
            *flags = UiDirtyFlags::clean();
        }
        self.records.clear();
        self.dirty_relayout_roots.clear();
        self.full_tree_layout_dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_relayout_boundary_blocks_upward_layout_invalidation() {
        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(), UiDirtyFlags::clean()));
        let panel_boundary = world.spawn((
            Parent(canvas),
            UiRelayoutBoundary::default(),
            UiDirtyFlags::clean(),
        ));
        let inner_child = world.spawn((Parent(panel_boundary), UiDirtyFlags::clean()));

        let mut tracker = UiDirtyTracker::new();
        let root_hit = tracker.mark_dirty(
            &mut world,
            inner_child,
            UiDirtyFlags {
                layout_dirty: true,
                paint_dirty: true,
                ..UiDirtyFlags::clean()
            },
            DirtyReason::TextChanged,
        );

        assert_eq!(root_hit, Some(panel_boundary));
        assert_eq!(tracker.dirty_relayout_roots(), vec![panel_boundary]);
        assert!(
            !world
                .get_copied::<UiDirtyFlags>(canvas)
                .expect("canvas flags")
                .layout_dirty,
            "Layout invalidation must stop at UiRelayoutBoundary without dirtying root canvas"
        );
        assert!(
            world
                .get_copied::<UiDirtyFlags>(panel_boundary)
                .expect("boundary flags")
                .layout_dirty
        );
        assert_eq!(
            tracker
                .record_for(inner_child)
                .expect("inner record")
                .reasons,
            vec![DirtyReason::TextChanged]
        );
    }

    #[test]
    fn test_paint_or_render_transform_only_never_dirties_layout_and_handles_missing_entity() {
        let mut world = World::new();
        let canvas = world.spawn((UiCanvas::default(), UiDirtyFlags::clean()));
        let leaf = world.spawn((Parent(canvas), UiDirtyFlags::clean()));

        let mut tracker = UiDirtyTracker::new();
        let hit = tracker.mark_dirty(
            &mut world,
            leaf,
            UiDirtyFlags {
                render_transform_dirty: true,
                paint_dirty: true,
                ..UiDirtyFlags::clean()
            },
            DirtyReason::RenderTransformChanged,
        );
        assert_eq!(hit, None);
        assert!(tracker.dirty_relayout_roots().is_empty());
        assert!(
            !world
                .get_copied::<UiDirtyFlags>(canvas)
                .expect("canvas")
                .layout_dirty
        );

        // Negative boundary: dead/dangling entity is safely ignored.
        assert_eq!(
            tracker.mark_dirty(
                &mut world,
                Entity::DANGLING,
                UiDirtyFlags::all(),
                DirtyReason::InitialSpawn
            ),
            None
        );
    }
}
