// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Editable Collections (`editable_list`, `editable_map`, `with_bracket_label`)
//!
//! Provides first-class retained/declarative list and ordered-map scopes on [`UiScope`],
//! handling per-item deterministic [`UiScope::with_id`] isolation, deferred reorder/remove
//! mutations without borrow conflicts, and zero-allocation bracket index labels.

use crate::declarative::scope::core::UiScope;
use crate::declarative::types::ScopeId;
use irisui_core::StackString;
use std::collections::BTreeMap;
use std::fmt::Write;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListRowAction {
    MoveUp,
    MoveDown,
    Remove,
}

/// Interaction summary returned by declarative mutable collection scopes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CollectionEditResponse {
    /// `true` when an element was reordered or removed during this frame.
    pub changed: bool,
}

impl CollectionEditResponse {
    /// Returns `true` when any item reorder or removal occurred during this frame.
    #[inline]
    #[must_use]
    pub const fn changed(&self) -> bool {
        self.changed
    }

    /// Runs `f` when a structural reorder or removal occurred during this frame.
    #[inline]
    pub fn on_change(self, f: impl FnOnce()) -> Self {
        if self.changed {
            f();
        }
        self
    }
}

/// Per-item reorder and removal controls supplied to each closure invocation of [`UiScope::editable_list`].
///
/// Defers structural vector mutations until iteration finishes cleanly, avoiding boilerplate
/// `Option<Mutation>` queues in UI consumer crates.
#[derive(Debug, Clone, Copy)]
pub struct EditableListRow {
    index: usize,
    len: usize,
    pending: Option<ListRowAction>,
}

impl EditableListRow {
    #[inline]
    const fn new(index: usize, len: usize) -> Self {
        Self {
            index,
            len,
            pending: None,
        }
    }

    /// Returns the zero-based position of the current item inside the list.
    #[inline]
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index
    }

    /// Returns total number of items in the list for the current frame.
    #[inline]
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Returns `true` when the containing list is empty.
    #[inline]
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Returns `true` when moving this item one slot earlier (`index - 1`) is valid.
    #[inline]
    #[must_use]
    pub const fn can_move_up(&self) -> bool {
        self.index > 0
    }

    /// Returns `true` when moving this item one slot later (`index + 1`) is valid.
    #[inline]
    #[must_use]
    pub const fn can_move_down(&self) -> bool {
        self.index + 1 < self.len
    }

    /// Emits a move-up button only when [`Self::can_move_up`] is true, queueing a swap on click.
    pub fn move_up_button(&mut self, scope: &mut UiScope<'_>, label: &str) {
        if self.can_move_up() && scope.button(label).clicked() && self.pending.is_none() {
            self.pending = Some(ListRowAction::MoveUp);
        }
    }

    /// Emits a move-down button only when [`Self::can_move_down`] is true, queueing a swap on click.
    pub fn move_down_button(&mut self, scope: &mut UiScope<'_>, label: &str) {
        if self.can_move_down() && scope.button(label).clicked() && self.pending.is_none() {
            self.pending = Some(ListRowAction::MoveDown);
        }
    }

    /// Emits a remove button queueing removal of this item on click.
    pub fn remove_button(&mut self, scope: &mut UiScope<'_>, label: &str) {
        if scope.button(label).clicked() && self.pending.is_none() {
            self.pending = Some(ListRowAction::Remove);
        }
    }

    /// Emits standard compact `↑`, `↓`, and `×` action buttons in sequence.
    pub fn reorder_and_remove_buttons(&mut self, scope: &mut UiScope<'_>) {
        self.move_up_button(scope, "↑");
        self.move_down_button(scope, "↓");
        self.remove_button(scope, "×");
    }
}

/// Per-entry removal control supplied to each invocation of [`UiScope::editable_map`].
#[derive(Debug, Clone, Copy, Default)]
pub struct EditableMapRow {
    remove_requested: bool,
}

impl EditableMapRow {
    /// Emits a remove button queueing deletion of this map key on click.
    pub fn remove_button(&mut self, scope: &mut UiScope<'_>, label: &str) {
        if scope.button(label).clicked() {
            self.remove_requested = true;
        }
    }

    /// Programmatically marks the current map entry for deferred removal after iteration completes.
    #[inline]
    pub const fn mark_removed(&mut self) {
        self.remove_requested = true;
    }
}

impl<'a> UiScope<'a> {
    /// Renders a mutable vector with automatic [`UiScope::with_id`] seed isolation and autonomous
    /// deferred item reordering / removal via [`EditableListRow`].
    pub fn editable_list<T, Id: ScopeId>(
        &mut self,
        items: &mut Vec<T>,
        id_fn: impl Fn(usize, &T) -> Id,
        mut draw_item: impl FnMut(&mut UiScope<'_>, &mut T, &mut EditableListRow),
    ) -> CollectionEditResponse {
        let len = items.len();
        let mut op: Option<(usize, ListRowAction)> = None;
        for (idx, item) in items.iter_mut().enumerate() {
            let item_id = id_fn(idx, item);
            let mut row = EditableListRow::new(idx, len);
            self.with_id(item_id, |item_scope| {
                draw_item(item_scope, item, &mut row);
            });
            if op.is_none()
                && let Some(action) = row.pending
            {
                op = Some((idx, action));
            }
        }
        let changed = apply_list_action(items, op);
        if changed {
            self.tree.mark_scope_changed();
        }
        CollectionEditResponse { changed }
    }

    /// Renders an ordered key-value map (`BTreeMap`) with automatic key-based [`UiScope::with_id`]
    /// isolation and autonomous deferred entry removal via [`EditableMapRow`].
    pub fn editable_map<K: Ord + Clone + AsRef<str>, V>(
        &mut self,
        entries: &mut BTreeMap<K, V>,
        mut draw_entry: impl FnMut(&mut UiScope<'_>, &K, &mut V, &mut EditableMapRow),
    ) -> CollectionEditResponse {
        let mut remove_key: Option<K> = None;
        for (key, value) in entries.iter_mut() {
            let mut row = EditableMapRow::default();
            self.with_id(key.as_ref(), |entry_scope| {
                draw_entry(entry_scope, key, value, &mut row);
            });
            if remove_key.is_none() && row.remove_requested {
                remove_key = Some(key.clone());
            }
        }
        let changed = if let Some(key) = remove_key {
            entries.remove(&key).is_some()
        } else {
            false
        };
        if changed {
            self.tree.mark_scope_changed();
        }
        CollectionEditResponse { changed }
    }

    /// Scopes child widgets under index `idx` alongside a zero-allocation stack-formatted
    /// `"[idx]"` display label.
    pub fn with_bracket_label<R>(
        &mut self,
        idx: usize,
        f: impl FnOnce(&mut UiScope<'_>, &str) -> R,
    ) -> R {
        let mut buf = StackString::<24>::new();
        let _ = buf.write_fmt(format_args!("[{idx}]"));
        self.with_id(idx as u64, |inner| f(inner, buf.as_str()))
    }
}

#[inline]
fn apply_list_action<T>(items: &mut Vec<T>, op: Option<(usize, ListRowAction)>) -> bool {
    match op {
        Some((idx, ListRowAction::Remove)) if idx < items.len() => {
            items.remove(idx);
            true
        }
        Some((idx, ListRowAction::MoveUp)) if idx > 0 && idx < items.len() => {
            items.swap(idx, idx - 1);
            true
        }
        Some((idx, ListRowAction::MoveDown)) if idx + 1 < items.len() => {
            items.swap(idx, idx + 1);
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::{InteractionEvent, MouseButton, Rect, UiTree};

    #[test]
    fn test_editable_list_reorders_and_removes_items_declaratively() {
        let mut items = vec!["Alpha".to_owned(), "Beta".to_owned(), "Gamma".to_owned()];

        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            let resp = scope.editable_list(
                &mut items,
                |idx, _| idx as u64,
                |s, val, row| {
                    s.row(|r| {
                        r.label(val.as_str());
                        row.reorder_and_remove_buttons(r);
                    });
                },
            );
            assert!(!resp.changed());
        }

        // Row 0 must omit MoveUp; find second "↑" button (belongs to Beta) and click it.
        let beta_up_tag = tree
            .iter()
            .find(|(_, n)| n.text.as_deref() == Some("↑"))
            .map(|(_, n)| n.tag)
            .expect("up button for Beta must exist");
        tree.tag_rects
            .insert(beta_up_tag, Rect::new(0.0, 0.0, 20.0, 20.0));
        let click_up = [(
            beta_up_tag,
            InteractionEvent::Click {
                button: MouseButton::Left,
            },
        )];
        let mut tree2 = UiTree::new();
        let root2 = tree2.create_root().expect("root2");
        let mut changed_cb = false;
        {
            let mut scope = UiScope::with_tagged_interactions(&mut tree2, root2, &click_up, None);
            scope
                .editable_list(
                    &mut items,
                    |idx, _| idx as u64,
                    |s, val, row| {
                        s.row(|r| {
                            r.label(val.as_str());
                            row.reorder_and_remove_buttons(r);
                        });
                    },
                )
                .on_change(|| changed_cb = true);
        }
        assert!(changed_cb);
        assert_eq!(items, vec!["Beta", "Alpha", "Gamma"]);

        // First "×" button removes Beta.
        let remove_first_tag = tree2
            .iter()
            .find(|(_, n)| n.text.as_deref() == Some("×"))
            .map(|(_, n)| n.tag)
            .expect("remove button");
        let mut tree3 = UiTree::new();
        let root3 = tree3.create_root().expect("root3");
        let click_rem = [(
            remove_first_tag,
            InteractionEvent::Click {
                button: MouseButton::Left,
            },
        )];
        {
            let mut scope = UiScope::with_tagged_interactions(&mut tree3, root3, &click_rem, None);
            scope.editable_list(
                &mut items,
                |idx, _| idx as u64,
                |s, val, row| {
                    s.row(|r| {
                        r.label(val.as_str());
                        row.reorder_and_remove_buttons(r);
                    });
                },
            );
        }
        assert_eq!(items, vec!["Alpha", "Gamma"]);
    }

    #[test]
    fn test_editable_map_removes_selected_entry_and_empty_is_noop() {
        let mut map: BTreeMap<String, i32> =
            [("damage".to_owned(), 10), ("speed".to_owned(), 5)].into();
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            scope.editable_map(&mut map, |s, k, _v, row| {
                s.row(|r| {
                    r.label(k.as_str());
                    row.remove_button(r, "×");
                });
            });
        }
        let first_del = tree
            .iter()
            .find(|(_, n)| n.text.as_deref() == Some("×"))
            .map(|(_, n)| n.tag)
            .expect("delete button");
        let mut tree2 = UiTree::new();
        let root2 = tree2.create_root().expect("root2");
        let click = [(
            first_del,
            InteractionEvent::Click {
                button: MouseButton::Left,
            },
        )];
        {
            let mut scope = UiScope::with_tagged_interactions(&mut tree2, root2, &click, None);
            let resp = scope.editable_map(&mut map, |s, k, _v, row| {
                s.row(|r| {
                    r.label(k.as_str());
                    row.remove_button(r, "×");
                });
            });
            assert!(resp.changed());
        }
        assert_eq!(map.len(), 1);
        assert!(!map.contains_key("damage"));

        // Negative / empty boundary: empty map renders zero nodes and changed == false.
        let mut empty_map: BTreeMap<String, i32> = BTreeMap::new();
        let mut empty_tree = UiTree::new();
        let empty_root = empty_tree.create_root().expect("root");
        let mut empty_scope = UiScope::new(&mut empty_tree, empty_root);
        let resp = empty_scope.editable_map(&mut empty_map, |s, k, _, row| {
            s.label(k.as_str());
            row.remove_button(s, "×");
        });
        assert!(!resp.changed());

        empty_scope.with_bracket_label(42, |_, txt| assert_eq!(txt, "[42]"));
    }
}
