// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Node search, subtree traversal, and spatial rectangle queries for the UI tree.

use crate::event::FileDropTarget;
use crate::geometry::{Point, Rect};
use crate::id::WidgetId;
use crate::node::{WidgetNode, WidgetRole};

use super::arena::UiTree;

impl UiTree {
    /// Searches the tree for the first widget node possessing the specified semantic tag.
    ///
    /// Performs an $O(N)$ linear scan over the active node arena and returns the first
    /// matching generational [`WidgetId`].
    ///
    /// # Arguments
    /// * `tag` - 64-bit persistent semantic interaction tag to locate.
    ///
    /// Returns `Some(WidgetId)` if found, or `None` if `tag == 0` or no matching node exists.
    #[inline]
    #[must_use]
    pub fn find_node_by_tag(&self, tag: u64) -> Option<WidgetId> {
        if tag == 0 {
            return None;
        }
        for (id, node) in &self.nodes {
            if node.tag == tag {
                return Some(id);
            }
        }
        None
    }

    /// Returns a shared reference to the first node matching the specified name without requiring an intermediate ID.
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the target widget node.
    #[inline]
    #[must_use]
    pub fn node_named(&self, name: &str) -> Option<&WidgetNode> {
        self.find_node_by_name(name).and_then(|id| self.get(id))
    }

    /// Returns a shared reference to the first node matching the specified semantic tag without requiring an intermediate ID.
    ///
    /// # Arguments
    /// * `tag` - 64-bit semantic tag assigned to the target widget node.
    #[inline]
    #[must_use]
    pub fn node_tagged(&self, tag: u64) -> Option<&WidgetNode> {
        self.find_node_by_tag(tag).and_then(|id| self.get(id))
    }

    /// Returns a mutable reference to the first node matching the specified semantic tag without requiring an intermediate ID.
    ///
    /// # Arguments
    /// * `tag` - 64-bit semantic tag assigned to the target widget node.
    #[inline]
    #[must_use]
    pub fn node_tagged_mut(&mut self, tag: u64) -> Option<&mut WidgetNode> {
        self.find_node_by_tag(tag).and_then(|id| self.get_mut(id))
    }

    /// In-place updates the text content of the widget node tagged with `tag` if it differs from `new_text`.
    ///
    /// Returns `true` if the text was changed, or `false` if unchanged or the node was not found.
    /// Eliminates full tree reconstruction and layout passes when updating dynamic telemetry labels.
    ///
    /// # Arguments
    /// * `tag` - 64-bit semantic tag assigned to the target widget node.
    /// * `new_text` - New text string to assign.
    pub fn set_text_if_changed(&mut self, tag: u64, new_text: &str) -> bool {
        if let Some(node) = self.node_tagged_mut(tag) {
            if let Some(existing) = &node.text
                && existing == new_text
            {
                return false;
            }
            node.set_text(new_text);
            return true;
        }
        false
    }

    /// Returns a shared reference to the first node within a subtree matching the specified name.
    ///
    /// # Arguments
    /// * `root_id` - Root container node where subtree traversal begins.
    /// * `name` - Exact string name assigned to the target descendant node.
    #[inline]
    #[must_use]
    pub fn node_named_in_subtree(&self, root_id: WidgetId, name: &str) -> Option<&WidgetNode> {
        self.find_node_by_name_in_subtree(root_id, name)
            .and_then(|id| self.get(id))
    }

    /// Returns the computed bounding rectangle of the widget node tagged with `tag`,
    /// translated by an optional root coordinate offset (such as a parent panel position).
    ///
    /// Eliminates linear tree searches and manual coordinate math when anchoring floating popups.
    ///
    /// # Arguments
    /// * `tag` - 64-bit semantic tag assigned to the target widget node.
    /// * `offset` - Translation offset vector applied to the local computed bounds.
    ///
    /// # Returns
    /// `Some(Rect)` if a node matching `tag` exists, or `None` otherwise.
    #[inline]
    #[must_use]
    pub fn node_rect_tagged(&self, tag: u64, offset: Point) -> Option<Rect> {
        self.node_tagged(tag).map(|node| {
            Rect::new(
                offset.x + node.computed_rect.x,
                offset.y + node.computed_rect.y,
                node.computed_rect.width,
                node.computed_rect.height,
            )
        })
    }

    /// Resolves the best available non-zero screen-space bounding rectangle for `tag`.
    ///
    /// Checks the active arena node's `computed_rect` first, ignoring zero-sized
    /// placeholders created prior to layout resolution, and falls back to the
    /// persistent last-frame [`Self::tag_rect`] cache preserved across tree rebuilds.
    ///
    /// # Arguments
    /// * `tag` - Semantic 64-bit tag of the anchor widget (0 always returns `None`).
    #[inline]
    #[must_use]
    pub fn resolve_anchor_rect(&self, tag: u64) -> Option<Rect> {
        if tag == 0 {
            return None;
        }
        self.node_rect_tagged(tag, Point::ZERO)
            .filter(|r| r.width > 0.0 && r.height > 0.0)
            .or_else(|| {
                self.tag_rect(tag)
                    .filter(|r| r.width > 0.0 && r.height > 0.0)
            })
    }

    /// Returns the computed bounding rectangle of the widget node with the given `name`,
    /// translated by an optional root coordinate offset (such as a parent panel position).
    ///
    /// Eliminates linear tree searches and manual coordinate math when anchoring floating popups.
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the widget node.
    /// * `offset` - Translation offset vector applied to the local computed bounds.
    ///
    /// # Returns
    /// `Some(Rect)` if a node matching `name` exists, or `None` otherwise.
    #[inline]
    #[must_use]
    pub fn node_rect_named(&self, name: &str, offset: Point) -> Option<Rect> {
        self.node_named(name).map(|node| {
            Rect::new(
                offset.x + node.computed_rect.x,
                offset.y + node.computed_rect.y,
                node.computed_rect.width,
                node.computed_rect.height,
            )
        })
    }

    /// Finds the first widget identifier in the tree matching the specified debug or semantic name.
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the widget node during scope creation.
    ///
    /// # Returns
    /// `Some(WidgetId)` if a node with matching name exists, or `None` otherwise.
    #[inline]
    #[must_use]
    pub fn find_node_by_name(&self, name: &str) -> Option<WidgetId> {
        for (id, node) in &self.nodes {
            if node.name.as_deref() == Some(name) {
                return Some(id);
            }
        }
        None
    }

    /// Finds the first widget identifier whose text content matches the specified string.
    ///
    /// # Arguments
    /// * `text` - Expected textual content string.
    ///
    /// # Returns
    /// `Some(WidgetId)` if a node with matching text exists, or `None` otherwise.
    #[inline]
    #[must_use]
    pub fn find_node_by_text(&self, text: &str) -> Option<WidgetId> {
        for (id, node) in &self.nodes {
            if node.text.as_deref() == Some(text) {
                return Some(id);
            }
        }
        None
    }

    /// Finds the first widget identifier within a specific subtree matching the specified name.
    ///
    /// # Arguments
    /// * `root_id` - Root container node where subtree traversal begins.
    /// * `name` - Exact string name assigned to the target descendant node.
    ///
    /// # Returns
    /// `Some(WidgetId)` if a matching descendant node is found, or `None` otherwise.
    #[must_use]
    pub fn find_node_by_name_in_subtree(&self, root_id: WidgetId, name: &str) -> Option<WidgetId> {
        let mut target = None;
        self.traverse_depth_first(root_id, &mut |id, node| {
            if target.is_none() && node.name.as_deref() == Some(name) {
                target = Some(id);
            }
        });
        target
    }

    /// Finds the first widget identifier within a specific subtree matching the specified role.
    ///
    /// # Arguments
    /// * `root_id` - Root container node where subtree traversal begins.
    /// * `role` - Expected [`WidgetRole`] variant.
    ///
    /// # Returns
    /// `Some(WidgetId)` if a matching descendant node with the role is found, or `None` otherwise.
    #[must_use]
    pub fn find_node_by_role_in_subtree(
        &self,
        root_id: WidgetId,
        role: WidgetRole,
    ) -> Option<WidgetId> {
        let mut target = None;
        self.traverse_depth_first(root_id, &mut |id, node| {
            if target.is_none() && node.role == role {
                target = Some(id);
            }
        });
        target
    }

    /// Finds the first widget identifier within a specific subtree matching the specified semantic tag.
    ///
    /// # Arguments
    /// * `root_id` - Root container node where subtree traversal begins.
    /// * `tag` - 64-bit semantic tag assigned to the target descendant node.
    ///
    /// # Returns
    /// `Some(WidgetId)` if a matching descendant node with non-zero tag is found, or `None` otherwise.
    #[must_use]
    pub fn find_node_by_tag_in_subtree(&self, root_id: WidgetId, tag: u64) -> Option<WidgetId> {
        if tag == 0 {
            return None;
        }
        let mut target = None;
        self.traverse_depth_first(root_id, &mut |id, node| {
            if target.is_none() && node.tag == tag {
                target = Some(id);
            }
        });
        target
    }

    /// Checks whether any widget node within the subtree matches the specified predicate.
    ///
    /// # Arguments
    /// * `root_id` - Root container node where subtree traversal begins.
    /// * `predicate` - Boolean evaluation function executed on each visited node.
    ///
    /// # Returns
    /// `true` if at least one descendant satisfies the predicate, `false` otherwise.
    #[must_use]
    pub fn any_in_subtree<F>(&self, root_id: WidgetId, mut predicate: F) -> bool
    where
        F: FnMut(&WidgetNode) -> bool,
    {
        let mut found = false;
        self.traverse_depth_first(root_id, &mut |_id, node| {
            if !found && predicate(node) {
                found = true;
            }
        });
        found
    }

    /// Traverses the subtree starting from `root_id` in depth-first order.
    pub fn traverse_depth_first<'a, F>(&'a self, root_id: WidgetId, visitor: &mut F)
    where
        F: FnMut(WidgetId, &'a WidgetNode),
    {
        if let Some(node) = self.nodes.get(root_id) {
            visitor(root_id, node);
            for &child_id in &node.children {
                self.traverse_depth_first(child_id, visitor);
            }
        }
    }

    /// Traverses and mutates the subtree starting from `root_id` in depth-first order.
    pub fn traverse_depth_first_mut<F>(&mut self, root_id: WidgetId, visitor: &mut F)
    where
        F: FnMut(WidgetId, &mut WidgetNode),
    {
        if let Some(node) = self.nodes.get_mut(root_id) {
            visitor(root_id, node);
        }
        let child_count = self.nodes.get(root_id).map_or(0, |n| n.children.len());
        for i in 0..child_count {
            if let Some(child_id) = self
                .nodes
                .get(root_id)
                .and_then(|n| n.children.get(i).copied())
            {
                self.traverse_depth_first_mut(child_id, visitor);
            }
        }
    }

    /// Checks if `potential_descendant` is a descendant of `ancestor`.
    ///
    /// Climbs the parent pointer chain from `potential_descendant` towards the root.
    /// Returns `true` if `ancestor` is encountered at any level, `false` otherwise.
    pub fn is_descendant_of(&self, potential_descendant: WidgetId, ancestor: WidgetId) -> bool {
        let mut current = Some(potential_descendant);
        while let Some(curr_id) = current {
            if curr_id == ancestor {
                return true;
            }
            current = self.nodes.get(curr_id).and_then(|n| n.parent);
        }
        false
    }

    /// Returns `true` if a widget node with the given name exists in the tree.
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the target widget node.
    #[inline]
    #[must_use]
    pub fn has_node_named(&self, name: &str) -> bool {
        self.node_named(name).is_some()
    }

    /// Returns the computed bounding rectangle of the widget node with the given name, if present.
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the target widget node.
    #[inline]
    #[must_use]
    pub fn node_rect(&self, name: &str) -> Option<Rect> {
        self.node_named(name).map(|n| n.computed_rect)
    }

    /// Returns the computed bounding rectangle of the named widget node, panicking if not found.
    ///
    /// Designed for declarative test assertions without intermediate variable bindings.
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the target widget node.
    #[inline]
    pub fn assert_node_rect(&self, name: &str) -> Rect {
        self.node_named(name)
            .map(|n| n.computed_rect)
            .unwrap_or_else(|| {
                panic!("Assertion failed: Widget node named '{name}' not found in UiTree")
            })
    }

    /// Asserts that a widget node exists with the expected role.
    ///
    /// Returns a shared reference to the validated [`WidgetNode`].
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the target widget node.
    /// * `expected_role` - Expected [`WidgetRole`] variant.
    #[inline]
    pub fn assert_node(&self, name: &str, expected_role: WidgetRole) -> &WidgetNode {
        let node = self.node_named(name).unwrap_or_else(|| {
            panic!("Assertion failed: Widget node named '{name}' not found in UiTree")
        });
        assert_eq!(
            node.role, expected_role,
            "Assertion failed: Widget node '{name}' expected role {:?}, but found {:?}",
            expected_role, node.role
        );
        node
    }

    /// Asserts that a widget node exists with the expected role and non-zero layout dimensions.
    ///
    /// Returns a shared reference to the validated [`WidgetNode`].
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the target widget node.
    /// * `expected_role` - Expected [`WidgetRole`] variant.
    #[inline]
    pub fn assert_node_layout(&self, name: &str, expected_role: WidgetRole) -> &WidgetNode {
        let node = self.assert_node(name, expected_role);
        assert!(
            node.computed_rect.width > 0.0,
            "Assertion failed: Widget node '{name}' width must be non-zero after layout (was {})",
            node.computed_rect.width
        );
        assert!(
            node.computed_rect.height > 0.0,
            "Assertion failed: Widget node '{name}' height must be non-zero after layout (was {})",
            node.computed_rect.height
        );
        node
    }

    /// Asserts that all specified widget nodes exist with the given role and non-zero layout dimensions.
    ///
    /// Eliminates imperative loop boilerplate in test suites across editor and framework modules.
    ///
    /// # Arguments
    /// * `names` - Slice of widget node names to assert.
    /// * `expected_role` - Expected [`WidgetRole`] variant for all nodes.
    #[inline]
    pub fn assert_widgets(&self, names: &[&str], expected_role: WidgetRole) {
        for &name in names {
            self.assert_node_layout(name, expected_role);
        }
    }

    /// Asserts that a widget node with the given name exists in the tree.
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the target widget node.
    #[inline]
    pub fn assert_node_exists(&self, name: &str) -> &WidgetNode {
        self.node_named(name).unwrap_or_else(|| {
            panic!("Assertion failed: Widget node named '{name}' was expected to exist in UiTree")
        })
    }

    /// Asserts that no widget node with the given name exists in the tree.
    ///
    /// # Arguments
    /// * `name` - Exact string name prohibited from appearing in the tree.
    #[inline]
    pub fn assert_node_absent(&self, name: &str) {
        assert!(
            !self.has_node_named(name),
            "Assertion failed: Widget node named '{name}' was expected NOT to exist in UiTree, but was found"
        );
    }

    /// Asserts that a widget node exists and has the expected text content.
    ///
    /// # Arguments
    /// * `name` - Exact string name assigned to the target widget node.
    /// * `expected_text` - Expected textual content string.
    #[inline]
    pub fn assert_node_text(&self, name: &str, expected_text: &str) {
        let node = self.node_named(name).unwrap_or_else(|| {
            panic!("Assertion failed: Widget node named '{name}' not found in UiTree")
        });
        assert_eq!(
            node.text.as_deref(),
            Some(expected_text),
            "Assertion failed: Widget node '{name}' expected text '{expected_text}', but found '{:?}'",
            node.text
        );
    }

    /// Locates an existing direct child of `parent_id` matching the specified layer portal.
    ///
    /// # Arguments
    /// * `parent_id` - Identifier of the parent container node.
    /// * `layer` - Target stacking context layer.
    ///
    /// # Returns
    /// An optional [`WidgetId`] of the first matching child node.
    #[must_use]
    pub fn find_layer_portal(
        &self,
        parent_id: WidgetId,
        layer: crate::node::UiLayer,
    ) -> Option<WidgetId> {
        let parent = self.nodes.get(parent_id)?;
        for &child_id in &parent.children {
            if let Some(child) = self.nodes.get(child_id)
                && child.layer == layer
            {
                return Some(child_id);
            }
        }
        None
    }

    /// Returns an iterator over all active widget nodes assigned to the given stacking layer.
    pub fn nodes_in_layer(
        &self,
        layer: crate::node::UiLayer,
    ) -> impl Iterator<Item = (WidgetId, &WidgetNode)> {
        self.nodes
            .iter()
            .filter(move |(_, node)| node.layer == layer)
    }

    /// Resolves the file drop target beneath a screen coordinate by evaluating layered hit-testing,
    /// semantic widget tags, and ancestor invalidation boundary roots.
    ///
    /// # Arguments
    /// * `point` - Cursor coordinate in screen pixels.
    ///
    /// # Returns
    /// An optional [`FileDropTarget`] descriptor if an interactive widget node exists at `point`.
    #[must_use]
    pub fn resolve_file_drop_target(&self, point: Point) -> Option<FileDropTarget> {
        let widget_id = self.hit_test_layered(point)?;
        let tag = self.get(widget_id).map_or(0, |n| n.tag);
        let boundary_id = self.find_invalidation_boundary(widget_id);
        Some(FileDropTarget::new(widget_id, tag, boundary_id))
    }

    /// Queries the active operating system files dropped onto the UI hierarchy during the current frame,
    /// resolving the underlying target widget and boundary panel.
    ///
    /// # Returns
    /// An optional tuple `(dropped_paths, drop_point, target_metadata)` if files were dropped this frame.
    #[must_use]
    pub fn frame_dropped_files(
        &self,
    ) -> Option<(&[std::path::PathBuf], Option<Point>, Option<FileDropTarget>)> {
        let (_, _, paths, point) = self.event_state.frame_dropped_files.as_ref()?;
        let target = point.and_then(|pt| self.resolve_file_drop_target(pt));
        Some((paths.as_slice(), *point, target))
    }

    /// Queries the active operating system file currently being hovered over the UI hierarchy,
    /// resolving the underlying target widget and boundary panel without heap allocation.
    ///
    /// # Returns
    /// An optional tuple `(hovered_path, hover_point, target_metadata)` if a file is hovering.
    #[must_use]
    pub fn hovered_file(
        &self,
    ) -> Option<(&std::path::Path, Option<Point>, Option<FileDropTarget>)> {
        let (path, point) = self.event_state.hovered_file.as_ref()?;
        let target = point.and_then(|pt| self.resolve_file_drop_target(pt));
        Some((path.as_path(), *point, target))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_anchor_rect_falls_back_when_live_node_is_zero_sized() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        let btn = tree.create_node();
        const ANCHOR_TAG: u64 = 0xCAFE_0001;
        let cached = Rect::new(420.0, 280.0, 64.0, 24.0);
        if let Some(node) = tree.get_mut(btn) {
            node.tag = ANCHOR_TAG;
            node.computed_rect = Rect::ZERO;
        }
        let _ = tree.add_child(root, btn);
        tree.set_tag_rect(ANCHOR_TAG, cached);

        assert_eq!(tree.resolve_anchor_rect(0), None);
        assert_eq!(tree.resolve_anchor_rect(ANCHOR_TAG), Some(cached));

        let live = Rect::new(430.0, 290.0, 64.0, 24.0);
        if let Some(node) = tree.get_mut(btn) {
            node.computed_rect = live;
        }
        assert_eq!(tree.resolve_anchor_rect(ANCHOR_TAG), Some(live));
    }
}
