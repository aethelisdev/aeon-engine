// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-independent 2D interactive handle gizmo state machine for Collider2D vertices and Joint2D anchors.

use crate::debug_shapes::{DebugLineVertex, DebugShapes2D};

/// Semantic target bound to an editable 2D viewport handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Physics2DHandleKind {
    /// Editable polygon, polyline, segment, or triangle vertex inside a `Collider2D`.
    ColliderVertex {
        /// Packed `Entity::to_bits().get()`.
        entity_bits: u64,
        /// Sub-shape index for `Compound` outlines, or `None` for direct top-level shapes.
        part_index: Option<usize>,
        /// Zero-based vertex index within the shape's point list.
        vertex_index: usize,
    },
    /// Primary joint attachment anchor (`anchor_a` / `Target::local_anchor`).
    JointAnchorA {
        /// Packed `Entity::to_bits().get()` owning the `Joint2D`.
        entity_bits: u64,
    },
    /// Secondary joint attachment anchor (`anchor_b` or `Target::target` world position).
    JointAnchorB {
        /// Packed `Entity::to_bits().get()` owning the `Joint2D`.
        entity_bits: u64,
    },
}

/// Interactive handle positioned in 2D world XY space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics2DHandle {
    /// Semantic target mutated when this handle is dragged.
    pub kind: Physics2DHandleKind,
    /// Authoritative current world-space XY handle coordinate.
    pub world_pos: [f32; 2],
}

/// Pure CPU hit-test and drag-tracking tool for 2D collider vertices and joint anchors.
#[derive(Debug, Clone, Default)]
pub struct Physics2DGizmoTool {
    /// Handles populated for the currently selected 2D physics entity.
    pub handles: Vec<Physics2DHandle>,
    /// Index into [`Self::handles`] currently under the editor pointer.
    pub hovered_handle: Option<usize>,
    /// Index into [`Self::handles`] actively captured by a pointer drag.
    pub active_handle: Option<usize>,
}

impl Physics2DGizmoTool {
    /// Creates an empty 2D handle gizmo controller.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Clears all populated handles while resetting active drag/hover if no drag is in progress.
    pub fn clear_handles(&mut self) {
        self.handles.clear();
        self.hovered_handle = None;
        self.active_handle = None;
    }

    /// Clears handle geometry without discarding an active drag's tracked index.
    pub fn begin_populate(&mut self) {
        self.handles.clear();
    }

    /// Registers a handle in deterministic insertion order, ignoring non-finite positions.
    pub fn push_handle(&mut self, kind: Physics2DHandleKind, world_pos: [f32; 2]) {
        if !world_pos[0].is_finite() || !world_pos[1].is_finite() {
            return;
        }
        self.handles.push(Physics2DHandle { kind, world_pos });
    }

    /// Returns the closest handle index within `pick_radius` of `world_xy`, preferring later handles on ties.
    #[must_use]
    pub fn hit_test(&self, world_xy: [f32; 2], pick_radius: f32) -> Option<usize> {
        if !world_xy[0].is_finite()
            || !world_xy[1].is_finite()
            || !pick_radius.is_finite()
            || pick_radius <= 0.0
        {
            return None;
        }
        let max_sq = pick_radius * pick_radius;
        let mut best: Option<(usize, f32)> = None;
        for (idx, h) in self.handles.iter().enumerate() {
            let dx = h.world_pos[0] - world_xy[0];
            let dy = h.world_pos[1] - world_xy[1];
            let d2 = dx * dx + dy * dy;
            if d2 <= max_sq {
                let replace = match best {
                    None => true,
                    Some((_, best_d2)) => d2 <= best_d2,
                };
                if replace {
                    best = Some((idx, d2));
                }
            }
        }
        best.map(|(idx, _)| idx)
    }

    /// Updates [`Self::hovered_handle`] from the pointer position and returns the hovered index.
    pub fn update_hover(&mut self, world_xy: [f32; 2], pick_radius: f32) -> Option<usize> {
        self.hovered_handle = self.hit_test(world_xy, pick_radius);
        self.hovered_handle
    }

    /// Begins dragging whichever handle hits `world_xy` within `pick_radius`.
    pub fn begin_drag(&mut self, world_xy: [f32; 2], pick_radius: f32) -> Option<Physics2DHandle> {
        let hit = self.hit_test(world_xy, pick_radius)?;
        self.active_handle = Some(hit);
        self.hovered_handle = Some(hit);
        self.handles.get(hit).copied()
    }

    /// Returns the semantic target currently being dragged, if any.
    #[must_use]
    pub fn active_target(&self) -> Option<Physics2DHandleKind> {
        self.active_handle
            .and_then(|idx| self.handles.get(idx))
            .map(|h| h.kind)
    }

    /// Returns `true` when a vertex or joint anchor handle drag is active.
    #[must_use]
    pub const fn is_dragging(&self) -> bool {
        self.active_handle.is_some()
    }

    /// Releases the active handle capture cleanly without discarding populated handles.
    pub fn end_drag(&mut self) {
        self.active_handle = None;
    }

    /// Emits wireframe handle glyphs (`square` for vertices, `diamond` for joint anchors) into `verts`.
    pub fn emit_overlay_lines(
        &self,
        verts: &mut Vec<DebugLineVertex>,
        half_size: f32,
        z_plane: f32,
    ) {
        if !half_size.is_finite() || half_size <= 0.0 || !z_plane.is_finite() {
            return;
        }
        for (idx, h) in self.handles.iter().enumerate() {
            let is_active = self.active_handle == Some(idx);
            let is_hovered = self.hovered_handle == Some(idx);
            let size = if is_active || is_hovered {
                half_size * 1.3
            } else {
                half_size
            };
            let color = if is_active {
                [1.0, 0.55, 0.1]
            } else if is_hovered {
                [1.0, 0.95, 0.25]
            } else {
                match h.kind {
                    Physics2DHandleKind::ColliderVertex { .. } => [0.25, 0.9, 1.0],
                    Physics2DHandleKind::JointAnchorA { .. } => [0.35, 1.0, 0.45],
                    Physics2DHandleKind::JointAnchorB { .. } => [1.0, 0.4, 0.75],
                }
            };

            match h.kind {
                Physics2DHandleKind::ColliderVertex { .. } => {
                    DebugShapes2D::generate_handle_square(verts, h.world_pos, size, z_plane, color);
                }
                Physics2DHandleKind::JointAnchorA { .. }
                | Physics2DHandleKind::JointAnchorB { .. } => {
                    DebugShapes2D::generate_handle_diamond(
                        verts,
                        h.world_pos,
                        size * 1.15,
                        z_plane,
                        color,
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_handle_hit_test_drag_lifecycle_and_negative_guards() {
        let mut tool = Physics2DGizmoTool::new();
        // Non-finite handle position must be skipped cleanly.
        tool.push_handle(
            Physics2DHandleKind::ColliderVertex {
                entity_bits: 1,
                part_index: None,
                vertex_index: 0,
            },
            [f32::NAN, 0.0],
        );
        assert!(tool.handles.is_empty());

        tool.push_handle(
            Physics2DHandleKind::ColliderVertex {
                entity_bits: 1,
                part_index: None,
                vertex_index: 0,
            },
            [1.0, 2.0],
        );
        tool.push_handle(
            Physics2DHandleKind::JointAnchorA { entity_bits: 1 },
            [3.0, 2.0],
        );

        assert_eq!(tool.hit_test([f32::NAN, 2.0], 0.5), None);
        assert_eq!(tool.hit_test([1.0, 2.0], -0.2), None);
        assert_eq!(tool.hit_test([0.0, 0.0], 0.2), None);
        assert_eq!(tool.hit_test([3.05, 2.05], 0.2), Some(1));

        let dragged = tool.begin_drag([1.02, 1.98], 0.25).expect("hit vertex");
        assert_eq!(
            dragged.kind,
            Physics2DHandleKind::ColliderVertex {
                entity_bits: 1,
                part_index: None,
                vertex_index: 0,
            }
        );
        assert!(tool.is_dragging());

        let mut verts = Vec::new();
        tool.emit_overlay_lines(&mut verts, 0.1, 0.02);
        assert_eq!(verts.len(), 16);

        tool.end_drag();
        assert!(!tool.is_dragging());
    }
}
