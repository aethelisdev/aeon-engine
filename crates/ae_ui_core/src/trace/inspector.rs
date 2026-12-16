// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Minimal [`UiInspectorTrace`] recording per-entity invalidation [`DirtyReason`] lists and
//! deterministic pointer hit-test evaluation paths.

use crate::dirty::{DirtyReason, UiDirtyTracker};
use crate::layout_solver::{SolvedCanvasLayout, SolvedNodeLayout};
use ae_ecs::{Entity, World};
use ae_plugin_api::{UiElement, UiRect};
use std::cmp::Ordering;
use std::collections::BTreeMap;

/// Cause why a candidate node was skipped or rejected during a pointer hit-test trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiHitTestRejectReason {
    /// Target pointer coordinates or node bounds were non-finite (`NaN`/`inf`) or collapsed (`0x0`).
    NonFiniteOrCollapsedBounds,
    /// Node or an ancestor had `visible == false`.
    Invisible,
    /// Node had `UiElement::raycast_target == false`.
    RaycastDisabled,
    /// Pointer fell outside `hit_test_rect` (after applying `hit_test_padding`).
    OutsideBounds,
}

/// Diagnostic trace entry describing a single node evaluated during a pointer hit-test query.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiHitTestProbe {
    /// Evaluated ECS entity ID.
    pub entity: Entity,
    /// Visual layout rectangle for the node.
    pub rect: UiRect,
    /// Effective hit-test rectangle (incorporating `hit_test_padding`).
    pub hit_test_rect: UiRect,
    /// Effective local painter `z_index`.
    pub z_index: i32,
    /// Whether `UiElement::raycast_target` allowed pointer hits.
    pub raycast_target: bool,
    /// Whether the node was effectively visible.
    pub visible: bool,
    /// `true` for the winning hit node where evaluation stopped.
    pub matched: bool,
    /// Rejection reason when [`Self::matched`] is `false`.
    pub rejection_reason: Option<UiHitTestRejectReason>,
}

/// Minimal per-frame diagnostic snapshot surfacing dirty-flag causes and hit-test paths (`v0`).
///
/// Designed as the stable data core consumed by `UiTestDriver` (`U1.5`) and expanded later by
/// the Live UI Debugger (`U7.1`).
#[derive(Debug, Clone, Default)]
pub struct UiInspectorTrace {
    /// Causal dirty reasons keyed by `entity.to_bits().get()`.
    pub dirty_reasons: BTreeMap<u64, Vec<DirtyReason>>,
    /// Front-to-back candidate path recorded during the latest pointer hit test.
    pub last_hit_test_path: Vec<UiHitTestProbe>,
    /// Winning entity returned by the latest hit test, if any.
    pub last_hit_entity: Option<Entity>,
    /// Pointer position `[x, y]` of the latest recorded hit test.
    pub last_pointer: Option<[f32; 2]>,
}

impl UiInspectorTrace {
    /// Creates an empty diagnostic trace buffer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all recorded dirty reasons and hit-test path entries.
    pub fn clear(&mut self) {
        self.dirty_reasons.clear();
        self.last_hit_test_path.clear();
        self.last_hit_entity = None;
        self.last_pointer = None;
    }

    /// Captures dirty reasons from `tracker` for `entities` before dirty flags are cleared.
    ///
    /// Entities with empty reason lists are removed so stale entries do not linger across frames.
    pub fn record_dirty_snapshot(&mut self, tracker: &UiDirtyTracker, entities: &[Entity]) {
        self.dirty_reasons.clear();
        for &entity in entities {
            if let Some(record) = tracker.record_for(entity)
                && !record.reasons.is_empty()
            {
                self.dirty_reasons
                    .insert(entity.to_bits().get(), record.reasons.clone());
            }
        }
    }

    /// Returns the causal [`DirtyReason`] slice recorded for `entity` during the latest snapshot.
    #[must_use]
    pub fn dirty_reasons_for(&self, entity: Entity) -> &[DirtyReason] {
        self.dirty_reasons
            .get(&entity.to_bits().get())
            .map_or(&[], Vec::as_slice)
    }

    /// Evaluates `pointer` against `layout` in front-to-back painter order (`z_index` descending,
    /// then reverse pre-order) and records every probed candidate in [`Self::last_hit_test_path`].
    ///
    /// Returns `None` safely without panicking when `pointer` contains non-finite coordinates or no
    /// visible raycast-enabled node contains the point.
    pub fn record_hit_test(
        &mut self,
        world: &World,
        layout: &SolvedCanvasLayout,
        pointer: [f32; 2],
    ) -> Option<Entity> {
        self.last_hit_test_path.clear();
        self.last_hit_entity = None;
        self.last_pointer = Some(pointer);

        if !pointer[0].is_finite() || !pointer[1].is_finite() {
            return None;
        }

        let mut candidates: Vec<(i32, usize, &SolvedNodeLayout, bool)> = layout
            .ordered_entities()
            .iter()
            .enumerate()
            .filter_map(|(order_idx, &entity)| {
                let node = layout.get(entity)?;
                let elem = world.get_copied::<UiElement>(entity).ok();
                let z_index = elem.map_or(0, |e| e.z_index);
                let raycast_target = elem.is_some_and(|e| e.raycast_target);
                Some((z_index, order_idx, node, raycast_target))
            })
            .collect();

        // Front-to-back order: higher z_index first, breaking ties by later pre-order draw index.
        candidates.sort_by(|a, b| match b.0.cmp(&a.0) {
            Ordering::Equal => b.1.cmp(&a.1),
            other => other,
        });

        for (z_index, _order, node, raycast_target) in candidates {
            let rejection = classify_hit_rejection(node, raycast_target, pointer);
            let matched = rejection.is_none();
            self.last_hit_test_path.push(UiHitTestProbe {
                entity: node.entity,
                rect: node.rect,
                hit_test_rect: node.hit_test_rect,
                z_index,
                raycast_target,
                visible: node.visible,
                matched,
                rejection_reason: rejection,
            });
            if matched {
                self.last_hit_entity = Some(node.entity);
                return Some(node.entity);
            }
        }

        None
    }
}

fn classify_hit_rejection(
    node: &SolvedNodeLayout,
    raycast_target: bool,
    pointer: [f32; 2],
) -> Option<UiHitTestRejectReason> {
    if !node.visible {
        return Some(UiHitTestRejectReason::Invisible);
    }
    if !raycast_target {
        return Some(UiHitTestRejectReason::RaycastDisabled);
    }
    let bounds = node.hit_test_rect;
    let finite_bounds = bounds.min_x.is_finite()
        && bounds.min_y.is_finite()
        && bounds.max_x.is_finite()
        && bounds.max_y.is_finite();
    if !finite_bounds || bounds.width() <= 0.0 || bounds.height() <= 0.0 {
        return Some(UiHitTestRejectReason::NonFiniteOrCollapsedBounds);
    }
    if !bounds.contains(pointer) {
        return Some(UiHitTestRejectReason::OutsideBounds);
    }
    None
}
