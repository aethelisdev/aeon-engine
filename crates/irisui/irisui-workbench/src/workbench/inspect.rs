// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Read-Only UI Inspection & Automation Query API
//!
//! Exposes high-level inspection snapshots ([`UiInspectionSummary`], [`UiNodeDump`],
//! [`UiTreeDump`]) and bounding rectangle lookup helpers on [`Workbench`] and
//! [`WorkbenchHost`](super::WorkbenchHost) so external automation, accessibility,
//! and test harnesses inspect retained UI state without ever borrowing [`irisui_core::UiTree`].

use std::fmt::Debug;
use std::hash::Hash;

use irisui_core::{Rect, UiLayer, UiTree, WidgetId, WidgetNode, WidgetRole};

use super::runner::Workbench;

/// Concise telemetry summary describing active retained UI nodes and popup overlays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiInspectionSummary {
    /// Total widget node count currently allocated in the retained tree.
    pub node_count: usize,
    /// `true` when any context menu, dropdown, or registered popup node is active.
    pub popup_active: bool,
    /// Active combobox dropdown semantic tag, if one is currently expanded.
    pub active_combobox_tag: Option<u64>,
    /// Semantic tags of all currently active popup layers and menus.
    pub active_popup_tags: Vec<u64>,
}

/// Declarative query filter controlling [`Workbench::inspect_ui_nodes`] output volume and depth.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct UiDumpFilter<'a> {
    /// Exact semantic 64-bit tag match filter (`None` accepts any tag).
    pub tag: Option<u64>,
    /// Case-sensitive substring matched against node `name` or `text`.
    pub name_filter: Option<&'a str>,
    /// Restricts results to nodes on `UiLayer::Floating` or higher.
    pub only_popups: bool,
    /// Restricts results to nodes marked `interactive: true`.
    pub interactive_only: bool,
    /// Maximum inclusive hierarchy depth from `UiTree::root()` (`0` = root only).
    pub max_depth: Option<usize>,
    /// Maximum number of node snapshots collected before setting [`UiTreeDump::truncated`].
    pub max_nodes: Option<usize>,
    /// When `true`, populates [`UiTreeDump::tag_rects`].
    pub include_tag_rects: bool,
}

/// Snapshot of a single retained widget node serialized for external UI inspection tools.
#[derive(Debug, Clone, PartialEq)]
pub struct UiNodeDump {
    /// Arena slot debug identifier.
    pub id: String,
    /// Zero-based structural hierarchy depth relative to `UiTree::root()`.
    pub depth: usize,
    /// Optional developer-assigned widget debug name.
    pub name: Option<String>,
    /// Optional debug name of the immediate parent node.
    pub parent_name: Option<String>,
    /// 64-bit semantic interaction tag (`0` when untagged).
    pub tag: u64,
    /// Widget semantic role name.
    pub role: String,
    /// Active paint layer name.
    pub layer: String,
    /// Resolved physical/logical bounding rectangle in UI space.
    pub computed_rect: Rect,
    /// Flexbox positioning mode (`Relative` / `Absolute`).
    pub position: String,
    /// Absolute/relative left inset in logical pixels.
    pub inset_left: Option<f32>,
    /// Absolute/relative top inset in logical pixels.
    pub inset_top: Option<f32>,
    /// Whether pointer/keyboard hit testing considers this node interactive.
    pub interactive: bool,
    /// Optional rendered text label attached to the node.
    pub text: Option<String>,
}

/// Filtered snapshot of retained widget nodes, cached tag rectangles, and active popup tags.
#[derive(Debug, Clone, PartialEq)]
pub struct UiTreeDump {
    /// Matched widget node snapshots in visual preorder traversal.
    pub nodes: Vec<UiNodeDump>,
    /// Total widget nodes currently present in the underlying `UiTree`.
    pub total_tree_nodes: usize,
    /// Total nodes matching the filter prior to `max_nodes` truncation.
    pub total_matching_nodes: usize,
    /// Maximum hierarchy depth observed in the traversed tree.
    pub max_tree_depth: usize,
    /// `true` when `nodes` was capped by `max_nodes`.
    pub truncated: bool,
    /// Cached bounding rectangles indexed by semantic tag (when `include_tag_rects` is enabled).
    pub tag_rects: Vec<(u64, Rect)>,
    /// Semantic tags of currently active popup containers.
    pub active_popup_tags: Vec<u64>,
    /// Semantic tag of the currently open combobox dropdown, if any.
    pub active_combobox_tag: Option<u64>,
}

/// Computes a read-only [`UiInspectionSummary`] from a retained [`UiTree`].
#[must_use]
pub(crate) fn summarize_ui_tree(tree: &UiTree) -> UiInspectionSummary {
    UiInspectionSummary {
        node_count: tree.len(),
        popup_active: tree.has_active_popup_nodes(),
        active_combobox_tag: tree.active_combobox_tag,
        active_popup_tags: tree.active_popup_tags.iter().copied().collect(),
    }
}

/// Visits reachable nodes from [`UiTree::root`] in visual preorder with zero-based depth.
fn visit_tree_preorder<F>(tree: &UiTree, mut visitor: F)
where
    F: FnMut(WidgetId, &WidgetNode, usize),
{
    let Some(root) = tree.root() else {
        return;
    };
    let max_visits = tree.len().saturating_add(1);
    let mut stack = vec![(root, 0usize)];
    let mut visits = 0usize;

    while let Some((id, depth)) = stack.pop() {
        if visits >= max_visits {
            break;
        }
        visits += 1;
        let Some(node) = tree.get(id) else {
            continue;
        };
        visitor(id, node, depth);
        for &child in node.children.iter().rev() {
            stack.push((child, depth.saturating_add(1)));
        }
    }
}

/// Returns whether a node passes every active predicate in `filter`.
#[must_use]
fn node_matches_dump_filter(node: &WidgetNode, depth: usize, filter: &UiDumpFilter<'_>) -> bool {
    if filter.max_depth.is_some_and(|max| depth > max) {
        return false;
    }
    if filter.only_popups && node.layer < UiLayer::Floating {
        return false;
    }
    if filter.interactive_only && !node.interactive {
        return false;
    }
    if filter.tag.is_some_and(|t| node.tag != t) {
        return false;
    }
    if let Some(substr) = filter.name_filter {
        let name_match = node.name.as_deref().is_some_and(|n| n.contains(substr));
        let text_match = node.text.as_deref().is_some_and(|t| t.contains(substr));
        if !name_match && !text_match {
            return false;
        }
    }
    true
}

/// Serializes filtered widget snapshots and tag rectangles from a retained [`UiTree`].
#[must_use]
pub(crate) fn dump_ui_tree(tree: &UiTree, filter: &UiDumpFilter<'_>) -> UiTreeDump {
    let mut nodes = Vec::new();
    let mut total_matching_nodes = 0usize;
    let mut max_tree_depth = 0usize;

    visit_tree_preorder(tree, |id, node, depth| {
        max_tree_depth = max_tree_depth.max(depth);
        if !node_matches_dump_filter(node, depth, filter) {
            return;
        }
        total_matching_nodes += 1;
        if filter.max_nodes.is_some_and(|limit| nodes.len() >= limit) {
            return;
        }
        let parent_name = node
            .parent
            .and_then(|pid| tree.get(pid))
            .and_then(|p| p.name.as_deref())
            .map(str::to_owned);
        nodes.push(UiNodeDump {
            id: format!("{id:?}"),
            depth,
            name: node.name.clone(),
            parent_name,
            tag: node.tag,
            role: format!("{:?}", node.role),
            layer: format!("{:?}", node.layer),
            computed_rect: node.computed_rect,
            position: format!("{:?}", node.style.position),
            inset_left: node.style.inset_left,
            inset_top: node.style.inset_top,
            interactive: node.interactive,
            text: node.text.clone(),
        });
    });

    let tag_rects = if filter.include_tag_rects {
        tree.tag_rects
            .iter()
            .filter(|(tag, _)| filter.tag.is_none_or(|t| t == **tag))
            .map(|(tag, rect)| (*tag, *rect))
            .collect()
    } else {
        Vec::new()
    };

    let truncated = total_matching_nodes > nodes.len();

    UiTreeDump {
        nodes,
        total_tree_nodes: tree.len(),
        total_matching_nodes,
        max_tree_depth,
        truncated,
        tag_rects,
        active_popup_tags: tree.active_popup_tags.iter().copied().collect(),
        active_combobox_tag: tree.active_combobox_tag,
    }
}

/// Strips a leading non-alphanumeric symbol/emoji icon prefix (e.g. `"📊 Stats"` -> `"Stats"`).
///
/// Leaves ASCII punctuation prefixes such as `"-1.0 m"` intact so numeric labels cannot alias
/// unit suffixes during automated widget queries.
#[must_use]
fn strip_leading_icon_prefix(text: &str) -> Option<&str> {
    let ws_idx = text.find(char::is_whitespace)?;
    let prefix = &text[..ws_idx];
    let rest = text[ws_idx..].trim();
    if prefix.is_empty() || rest.is_empty() {
        return None;
    }
    if prefix
        .chars()
        .any(|c| c.is_alphanumeric() || c.is_ascii_punctuation())
    {
        return None;
    }
    Some(rest)
}

/// Returns `true` when `rect` has strictly positive width and height.
#[inline]
#[must_use]
fn has_non_zero_rect(rect: Rect) -> bool {
    rect.width > 0.0 && rect.height > 0.0
}

/// Resolves the actionable click target bounds for a matched widget node.
///
/// Promotes `IrisDockTabLabel` hits to their parent [`WidgetRole::DockTab`] header when valid
/// so tab clicks land on the full interactive tab strip target rather than inner text bounds.
#[must_use]
fn resolve_clickable_rect(tree: &UiTree, node: &WidgetNode) -> Option<Rect> {
    if node.name.as_deref() == Some("IrisDockTabLabel")
        && let Some(parent_id) = node.parent
        && let Some(parent) = tree.get(parent_id)
        && parent.role == WidgetRole::DockTab
        && has_non_zero_rect(parent.computed_rect)
    {
        return Some(parent.computed_rect);
    }
    has_non_zero_rect(node.computed_rect).then_some(node.computed_rect)
}

/// Resolves the resolved non-zero bounding rectangle of the `index`-th widget matching `name`.
///
/// Filters out collapsed (`0x0`) nodes prior to indexing, promotes dock tab labels to their
/// parent `DockTab` header bounds, and falls back to icon-stripped text labels (e.g. `"Stats"`
/// matching `"📊 Stats"`) when no exact name/text match exists.
#[must_use]
pub(crate) fn resolve_widget_rect_in_tree(tree: &UiTree, name: &str, index: usize) -> Option<Rect> {
    if name.is_empty() {
        return None;
    }

    let mut exact_seen = 0usize;
    let mut exact_match = None;
    let mut normalized_seen = 0usize;
    let mut normalized_match = None;

    visit_tree_preorder(tree, |_, node, _| {
        if exact_match.is_some() {
            return;
        }
        let is_exact = node.name.as_deref() == Some(name) || node.text.as_deref() == Some(name);
        if is_exact {
            if let Some(rect) = resolve_clickable_rect(tree, node) {
                if exact_seen == index {
                    exact_match = Some(rect);
                }
                exact_seen += 1;
            }
            return;
        }
        let is_normalized = node.text.as_deref().and_then(strip_leading_icon_prefix) == Some(name);
        if is_normalized
            && normalized_match.is_none()
            && let Some(rect) = resolve_clickable_rect(tree, node)
        {
            if normalized_seen == index {
                normalized_match = Some(rect);
            }
            normalized_seen += 1;
        }
    });

    exact_match.or(normalized_match)
}

impl<TabId, Action, AppState> Workbench<TabId, Action, AppState>
where
    TabId: Clone + Copy + Eq + Hash + Debug + Send + Sync + 'static,
    Action: Send + Sync + 'static,
{
    /// Returns a concise read-only telemetry summary of the retained UI without exposing [`UiTree`].
    #[inline]
    #[must_use]
    pub fn ui_inspection_summary(&self) -> UiInspectionSummary {
        summarize_ui_tree(&self.tree)
    }

    /// Captures a filtered node & tag-bounds snapshot of the active UI for automation or diagnostics.
    #[must_use]
    pub fn inspect_ui_nodes(&self, filter: &UiDumpFilter<'_>) -> UiTreeDump {
        dump_ui_tree(&self.tree, filter)
    }

    /// Resolves the bounding rectangle for a semantic widget `tag`, if laid out with non-zero size.
    #[inline]
    #[must_use]
    pub fn resolve_tag_rect(&self, tag: u64) -> Option<Rect> {
        self.tree.resolve_anchor_rect(tag)
    }

    /// Resolves the non-zero bounding rectangle for the `index`-th widget matching `name` or text.
    #[inline]
    #[must_use]
    pub fn resolve_widget_rect(&self, name: &str, index: usize) -> Option<Rect> {
        resolve_widget_rect_in_tree(&self.tree, name, index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::descriptors::WorkbenchDescriptor;
    use irisui_core::Style;
    use irisui_widgets::UiScope;

    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Tab {
        Main,
    }

    #[test]
    fn test_workbench_inspection_summary_and_queries() {
        let mut wb = Workbench::<Tab, (), ()>::new(WorkbenchDescriptor::new(
            "Test",
            irisui_dock::DockState::from_layout(irisui_dock::DockLayoutNode::tabs(vec![Tab::Main])),
        ));
        let root = wb.tree.create_root().expect("root");
        let rect = Rect::new(12.0, 24.0, 120.0, 32.0);
        {
            let mut scope = UiScope::new(&mut wb.tree, root);
            scope.container_named(
                "TargetButton",
                Style::new()
                    .position_absolute()
                    .left(rect.x)
                    .top(rect.y)
                    .width(rect.width)
                    .height(rect.height),
                |inner| {
                    inner.text("ClickMe");
                },
            );
            scope.finish_layout(Rect::new(0.0, 0.0, 800.0, 600.0));
        }

        if let Some(id) = wb.tree.find_node_by_name("TargetButton")
            && let Some(node) = wb.tree.get_mut(id)
        {
            node.tag = 0x5555;
        }
        wb.tree.open_popup(0x6666);

        let summary = wb.ui_inspection_summary();
        assert!(summary.node_count >= 2);
        assert_eq!(summary.active_popup_tags, vec![0x6666]);

        let dump = wb.inspect_ui_nodes(&UiDumpFilter {
            tag: Some(0x5555),
            include_tag_rects: true,
            ..UiDumpFilter::default()
        });
        assert_eq!(dump.nodes.len(), 1);
        assert_eq!(dump.nodes[0].name.as_deref(), Some("TargetButton"));
        assert_eq!(wb.resolve_widget_rect("TargetButton", 0), Some(rect));
        assert_eq!(wb.resolve_tag_rect(0x5555), Some(rect));
    }

    #[test]
    fn test_dump_ui_tree_depth_interactive_and_limit_filters() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        if let Some(n) = tree.get_mut(root) {
            n.interactive = false;
        }
        let panel = tree.create_node();
        if let Some(n) = tree.get_mut(panel) {
            n.set_name("Panel");
            n.interactive = false;
        }
        let _ = tree.add_child(root, panel);

        let btn = tree.create_node();
        if let Some(n) = tree.get_mut(btn) {
            n.set_name("ActionBtn");
            n.interactive = true;
            n.tag = 0x99;
        }
        let _ = tree.add_child(panel, btn);

        let nested_lbl = tree.create_node();
        if let Some(n) = tree.get_mut(nested_lbl) {
            n.set_name("NestedLabel");
            n.interactive = false;
        }
        let _ = tree.add_child(btn, nested_lbl);
        tree.tag_rects.insert(0x99, Rect::new(1.0, 2.0, 30.0, 12.0));

        // Depth cap 1 includes root (depth 0) and Panel (depth 1), excluding depth >= 2.
        let depth_capped = dump_ui_tree(
            &tree,
            &UiDumpFilter {
                max_depth: Some(1),
                ..UiDumpFilter::default()
            },
        );
        assert_eq!(depth_capped.total_tree_nodes, 4);
        assert_eq!(depth_capped.max_tree_depth, 3);
        assert_eq!(depth_capped.nodes.len(), 2);
        assert!(depth_capped.nodes.iter().all(|n| n.depth <= 1));
        assert!(depth_capped.tag_rects.is_empty());

        // Interactive-only returns only ActionBtn at depth 2.
        let interactive_only = dump_ui_tree(
            &tree,
            &UiDumpFilter {
                interactive_only: true,
                include_tag_rects: true,
                ..UiDumpFilter::default()
            },
        );
        assert_eq!(interactive_only.nodes.len(), 1);
        assert_eq!(interactive_only.nodes[0].name.as_deref(), Some("ActionBtn"));
        assert_eq!(interactive_only.nodes[0].depth, 2);
        assert_eq!(interactive_only.tag_rects.len(), 1);

        // Node limit truncation records total matching count without overflowing slice.
        let limited = dump_ui_tree(
            &tree,
            &UiDumpFilter {
                max_nodes: Some(2),
                ..UiDumpFilter::default()
            },
        );
        assert_eq!(limited.nodes.len(), 2);
        assert_eq!(limited.total_matching_nodes, 4);
        assert!(limited.truncated);
    }

    #[test]
    fn test_resolve_widget_rect_matches_dock_tab_icon_prefix_and_skips_zero_rects() {
        use irisui_core::WidgetRole;

        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");

        // Zero-sized placeholder matching exact name earlier in iteration must be skipped.
        let zero_node = tree.create_node();
        if let Some(n) = tree.get_mut(zero_node) {
            n.set_name("Stats");
            n.computed_rect = Rect::new(0.0, 0.0, 0.0, 0.0);
        }
        let _ = tree.add_child(root, zero_node);

        // Visible dock tab with icon-prefixed child label ("📊 Stats").
        let tab_rect = Rect::new(110.0, 28.0, 90.0, 32.0);
        let dock_tab = tree.create_node();
        if let Some(n) = tree.get_mut(dock_tab) {
            n.set_name("IrisDockTab");
            n.role = WidgetRole::DockTab;
            n.interactive = true;
            n.computed_rect = tab_rect;
        }
        let _ = tree.add_child(root, dock_tab);

        let dock_tab_label = tree.create_node();
        if let Some(n) = tree.get_mut(dock_tab_label) {
            n.set_name("IrisDockTabLabel");
            n.set_text("📊 Stats");
            n.computed_rect = Rect::new(122.0, 35.0, 66.0, 18.0);
        }
        let _ = tree.add_child(dock_tab, dock_tab_label);

        // Icon-prefixed toolbar button ("▶ Play") and variation-selector icon ("⚙️ Inspector").
        let play_rect = Rect::new(500.0, 8.0, 72.0, 24.0);
        let play_btn = tree.create_node();
        if let Some(n) = tree.get_mut(play_btn) {
            n.set_name("ToolbarPlayBtn");
            n.set_text("▶ Play");
            n.interactive = true;
            n.computed_rect = play_rect;
        }
        let _ = tree.add_child(root, play_btn);

        let insp_tab_rect = Rect::new(210.0, 28.0, 96.0, 32.0);
        let insp_tab = tree.create_node();
        if let Some(n) = tree.get_mut(insp_tab) {
            n.set_name("IrisDockTab");
            n.role = WidgetRole::DockTab;
            n.interactive = true;
            n.computed_rect = insp_tab_rect;
        }
        let _ = tree.add_child(root, insp_tab);

        let insp_label = tree.create_node();
        if let Some(n) = tree.get_mut(insp_label) {
            n.set_name("IrisDockTabLabel");
            n.set_text("⚙️ Inspector");
            n.computed_rect = Rect::new(222.0, 35.0, 72.0, 18.0);
        }
        let _ = tree.add_child(insp_tab, insp_label);

        // Numeric unit label that must NOT be falsely stripped as an icon prefix.
        let numeric_label = tree.create_node();
        if let Some(n) = tree.get_mut(numeric_label) {
            n.set_name("OffsetLabel");
            n.set_text("-1.0 m");
            n.computed_rect = Rect::new(10.0, 80.0, 50.0, 16.0);
        }
        let _ = tree.add_child(root, numeric_label);

        assert_eq!(
            resolve_widget_rect_in_tree(&tree, "Stats", 0),
            Some(tab_rect)
        );
        assert_eq!(
            resolve_widget_rect_in_tree(&tree, "Play", 0),
            Some(play_rect)
        );
        assert_eq!(
            resolve_widget_rect_in_tree(&tree, "Inspector", 0),
            Some(insp_tab_rect)
        );
        // Negative / boundary lookups must reject partial substrings and numeric prefixes.
        assert_eq!(resolve_widget_rect_in_tree(&tree, "Stat", 0), None);
        assert_eq!(resolve_widget_rect_in_tree(&tree, "m", 0), None);
        assert_eq!(resolve_widget_rect_in_tree(&tree, "", 0), None);
    }
}
