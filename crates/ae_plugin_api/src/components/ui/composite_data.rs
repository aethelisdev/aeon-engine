// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Thin ECS state components for large-scale data presentation composite widgets
//! (`UiVirtualList`, `UiTreeView`, `UiTable`).

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeSet;

const MAX_TREE_DEPTH: usize = 64;

/// Thin ECS state component driving a pooled virtualized list/grid controller.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiVirtualList {
    /// Accessible landmark name for the list.
    pub label: String,
    /// Total logical dataset count represented by the backing view model/collection.
    pub item_count: usize,
    /// Fixed/estimated row extent along the main scroll axis in logical pixels (`> 0.0`).
    pub item_extent: f32,
    /// Spacing between consecutive rows/cells in logical pixels (`>= 0.0`).
    pub item_spacing: f32,
    /// Columns per row (vertical mode) or rows per column (horizontal mode, `>= 1`).
    pub cross_axis_count: u32,
    /// Enables $O(\log N)$ Fenwick variable-height extent tracking when `true`.
    #[serde(default)]
    pub variable_extents: bool,
    /// Extra items kept materialized outside viewport edges to hide pop-in during fast scroll.
    pub overscan_items: usize,
    /// Current scroll offset along main axis (`>= 0.0`).
    pub scroll_offset: f32,
    /// Active viewport extent along main axis in logical pixels (`> 0.0`).
    pub viewport_extent: f32,
    /// Currently selected logical dataset row index.
    #[serde(default)]
    pub selected_index: Option<usize>,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiVirtualList {
    fn default() -> Self {
        Self::new("Virtual List", 0, 36.0)
    }
}

impl UiVirtualList {
    /// Constructs a fixed-height vertical virtual list descriptor.
    #[must_use]
    pub fn new(label: impl Into<String>, item_count: usize, item_extent: f32) -> Self {
        Self {
            label: label.into(),
            item_count,
            item_extent: if item_extent.is_finite() && item_extent > 0.0 {
                item_extent
            } else {
                36.0
            },
            item_spacing: 2.0,
            cross_axis_count: 1,
            variable_extents: false,
            overscan_items: 2,
            scroll_offset: 0.0,
            viewport_extent: 240.0,
            selected_index: None,
            is_enabled: true,
        }
    }
}

/// Hierarchical item descriptor stored inside [`UiTreeView`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTreeNode {
    /// Unique stable node identifier.
    pub id: u64,
    /// Parent node identifier (`None` for top-level roots).
    pub parent_id: Option<u64>,
    /// Visible and accessible label.
    pub label: String,
    /// Expands child rows when `true`.
    pub expanded: bool,
    /// Interactive selection enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl UiTreeNode {
    /// Creates an enabled collapsed tree node descriptor.
    #[must_use]
    pub fn new(id: u64, parent_id: Option<u64>, label: impl Into<String>) -> Self {
        Self {
            id,
            parent_id,
            label: label.into(),
            expanded: false,
            is_enabled: true,
        }
    }
}

/// Flattened visible tree row emitted by [`UiTreeView::visible_rows`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiTreeVisibleRow {
    /// Source node ID.
    pub node_id: u64,
    /// Nesting indentation depth (`0` for root nodes).
    pub depth: usize,
    /// Display caption.
    pub label: String,
    /// Active expansion state.
    pub expanded: bool,
    /// `true` when at least one child node references this row as parent.
    pub has_children: bool,
}

/// Thin ECS state component representing an expandable/collapsible hierarchy tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTreeView {
    /// Accessible landmark label.
    pub label: String,
    /// Flat node list linked via [`UiTreeNode::parent_id`].
    pub nodes: Vec<UiTreeNode>,
    /// Currently focused/selected node ID.
    #[serde(default)]
    pub selected_node: Option<u64>,
    /// Horizontal indentation per depth level in logical pixels.
    pub indent_px: f32,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiTreeView {
    fn default() -> Self {
        Self::new("Hierarchy", Vec::new())
    }
}

impl UiTreeView {
    /// Creates a tree view populated with `nodes` and standard `16 px` indentation.
    #[must_use]
    pub fn new(label: impl Into<String>, nodes: Vec<UiTreeNode>) -> Self {
        Self {
            label: label.into(),
            nodes,
            selected_node: None,
            indent_px: 16.0,
            is_enabled: true,
        }
    }

    /// Computes ordered visible rows honoring collapsed ancestors and rejecting cyclic links.
    #[must_use]
    pub fn visible_rows(&self) -> Vec<UiTreeVisibleRow> {
        let mut out = Vec::new();
        let mut visited = BTreeSet::new();
        for node in &self.nodes {
            if node.parent_id.is_none() {
                self.collect_subtree(node, 0, &mut visited, &mut out);
            }
        }
        out
    }

    /// Toggles [`UiTreeNode::expanded`] for `node_id`, returning `true` if found.
    pub fn toggle_expanded(&mut self, node_id: u64) -> bool {
        let Some(node) = self.nodes.iter_mut().find(|n| n.id == node_id) else {
            return false;
        };
        node.expanded = !node.expanded;
        true
    }

    fn collect_subtree(
        &self,
        node: &UiTreeNode,
        depth: usize,
        visited: &mut BTreeSet<u64>,
        out: &mut Vec<UiTreeVisibleRow>,
    ) {
        if depth >= MAX_TREE_DEPTH || !visited.insert(node.id) {
            return;
        }
        let has_children = self.nodes.iter().any(|n| n.parent_id == Some(node.id));
        out.push(UiTreeVisibleRow {
            node_id: node.id,
            depth,
            label: node.label.clone(),
            expanded: node.expanded,
            has_children,
        });
        if node.expanded {
            for child in &self.nodes {
                if child.parent_id == Some(node.id) {
                    self.collect_subtree(child, depth + 1, visited, out);
                }
            }
        }
    }
}

/// Column sort order for multi-column [`UiTable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiTableSortDirection {
    /// Smallest/earliest values ordered first.
    #[default]
    Ascending,
    /// Largest/latest values ordered first.
    Descending,
}

/// Column metadata descriptor inside [`UiTable`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTableColumn {
    /// Programmatic column identifier.
    pub id: String,
    /// Visible column header title.
    pub title: String,
    /// Nominal column width in logical pixels.
    pub width_px: f32,
    /// Permits header click sorting on this column when `true`.
    #[serde(default = "default_true")]
    pub sortable: bool,
}

impl UiTableColumn {
    /// Creates a sortable column header with fixed `width_px`.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>, width_px: f32) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            width_px: if width_px.is_finite() && width_px > 0.0 {
                width_px
            } else {
                100.0
            },
            sortable: true,
        }
    }
}

/// Single data record row inside [`UiTable`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTableRow {
    /// Unique stable row key preserved across column sorting.
    pub row_id: u64,
    /// Ordered cell string values matching [`UiTable::columns`].
    pub cells: Vec<String>,
}

/// Thin ECS state component driving a multi-column sortable data table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTable {
    /// Accessible table landmark name.
    pub label: String,
    /// Column schema definitions.
    pub columns: Vec<UiTableColumn>,
    /// Data rows sorted dynamically via [`Self::sort_by_column`].
    pub rows: Vec<UiTableRow>,
    /// Index of actively sorted column, if any.
    #[serde(default)]
    pub sort_column: Option<usize>,
    /// Active sort direction (`Ascending` or `Descending`).
    #[serde(default)]
    pub sort_direction: UiTableSortDirection,
    /// Currently selected `row_id`.
    #[serde(default)]
    pub selected_row: Option<u64>,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiTable {
    fn default() -> Self {
        Self::new("Data Table", Vec::new(), Vec::new())
    }
}

impl UiTable {
    /// Creates a table initialized with `columns` and `rows`.
    #[must_use]
    pub fn new(
        label: impl Into<String>,
        columns: Vec<UiTableColumn>,
        rows: Vec<UiTableRow>,
    ) -> Self {
        Self {
            label: label.into(),
            columns,
            rows,
            sort_column: None,
            sort_direction: UiTableSortDirection::Ascending,
            selected_row: None,
            is_enabled: true,
        }
    }

    /// Sorts [`Self::rows`] deterministically by column `col_idx` (numeric when finite `f64`,
    /// otherwise case-insensitive lexicographical, tie-broken stably by `row_id`).
    ///
    /// Clicking the already-active column flips `Ascending <-> Descending`.
    pub fn sort_by_column(&mut self, col_idx: usize) -> bool {
        let Some(col) = self.columns.get(col_idx) else {
            return false;
        };
        if !self.is_enabled || !col.sortable {
            return false;
        }
        let next_dir = if self.sort_column == Some(col_idx) {
            match self.sort_direction {
                UiTableSortDirection::Ascending => UiTableSortDirection::Descending,
                UiTableSortDirection::Descending => UiTableSortDirection::Ascending,
            }
        } else {
            UiTableSortDirection::Ascending
        };
        self.sort_column = Some(col_idx);
        self.sort_direction = next_dir;

        self.rows.sort_by(|a, b| {
            let ca = a.cells.get(col_idx).map_or("", String::as_str);
            let cb = b.cells.get(col_idx).map_or("", String::as_str);
            let ord = compare_table_cells(ca, cb);
            let directed = match next_dir {
                UiTableSortDirection::Ascending => ord,
                UiTableSortDirection::Descending => ord.reverse(),
            };
            directed.then_with(|| a.row_id.cmp(&b.row_id))
        });
        true
    }
}

fn compare_table_cells(a: &str, b: &str) -> Ordering {
    if let (Ok(na), Ok(nb)) = (a.trim().parse::<f64>(), b.trim().parse::<f64>())
        && na.is_finite()
        && nb.is_finite()
    {
        return na.total_cmp(&nb);
    }
    a.to_ascii_lowercase()
        .cmp(&b.to_ascii_lowercase())
        .then_with(|| a.cmp(b))
}

const fn default_true() -> bool {
    true
}
