// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Unidirectional Value-Bound Property Controls (`prop_*_val`)
//!
//! Renders stateless / snapshot-driven property editors over copied values and `&str` slices,
//! invoking `on_change(next_value)` when modified and signaling enclosing [`UiScope::on_any_change`]
//! blocks natively inside `irisui`.

use super::sliders::PropertySliderOptions;
use crate::declarative::scope::core::UiScope;
use std::ops::RangeInclusive;

impl<'a> UiScope<'a> {
    /// Emits a read-only 64-bit integer scrubber invoking `on_change(next)` when edited.
    pub fn prop_i64_val(
        &mut self,
        label: &str,
        value: i64,
        range: RangeInclusive<i64>,
        on_change: impl FnOnce(i64),
    ) {
        let mut draft = value;
        if self.prop_i64(label, &mut draft, range).changed() {
            on_change(draft);
        }
    }

    /// Emits a read-only 32-bit float scrubber invoking `on_change(next)` when edited.
    pub fn prop_f32_val(
        &mut self,
        label: &str,
        value: f32,
        range: RangeInclusive<f32>,
        speed: f32,
        on_change: impl FnOnce(f32),
    ) {
        let mut draft = value;
        if self.prop_f32(label, &mut draft, range, speed).changed() {
            on_change(draft);
        }
    }

    /// Emits a read-only bounded property slider invoking `on_change(next)` when dragged or edited.
    pub fn prop_slider_val(
        &mut self,
        label: &str,
        value: f32,
        options: PropertySliderOptions<'_>,
        on_change: impl FnOnce(f32),
    ) {
        let mut draft = value;
        if self
            .property_slider_with_options(label, &mut draft, options)
            .changed()
        {
            on_change(draft);
        }
    }

    /// Emits a read-only 3D vector scrubber invoking `on_change(next)` when any axis changes.
    pub fn prop_vec3_val(
        &mut self,
        label: &str,
        value: [f32; 3],
        step: f32,
        on_change: impl FnOnce([f32; 3]),
    ) {
        let mut draft = value;
        self.prop_vec3(label, &mut draft, step, None)
            .on_change(on_change);
    }

    /// Emits a read-only RGBA color swatch property row invoking `on_change([r, g, b, a])` when changed.
    pub fn prop_color_rgba_val(
        &mut self,
        label: &str,
        rgba: [f32; 4],
        on_change: impl FnOnce([f32; 4]),
    ) {
        let [mut r, mut g, mut b, mut a] = rgba;
        self.prop_color_rgba(label, (&mut r, &mut g, &mut b, &mut a))
            .on_change(|c| on_change([c.r, c.g, c.b, c.a]));
    }

    /// Emits a read-only single-line text property row invoking `on_change(next)` when edited.
    pub fn prop_text_val(&mut self, label: &str, value: &str, on_change: impl FnOnce(String)) {
        let mut draft = value.to_owned();
        if self.prop_text(label, &mut draft).changed() {
            on_change(draft);
        }
    }

    /// Evaluates `build` against a cloned local draft of `current` and invokes `on_change(current, updated)`
    /// only when the edited value diverges from `current`.
    ///
    /// Enables snapshot-based declarative editing of `Clone + PartialEq` component models without
    /// interior-mutable world borrows or intermediate UI bindings.
    pub fn edit_snapshot<T: Clone + PartialEq>(
        &mut self,
        current: &T,
        build: impl FnOnce(&mut Self, &mut T),
        on_change: impl FnOnce(&T, T),
    ) {
        let mut draft = current.clone();
        build(self, &mut draft);
        if &draft != current {
            on_change(current, draft);
        }
    }

    /// Snapshot-editing variant of [`Self::edit_snapshot`] threading mutable `shared` state
    /// sequentially into both `build` and `on_change` without borrow conflicts.
    pub fn edit_snapshot_with<Shared, T: Clone + PartialEq>(
        &mut self,
        shared: &mut Shared,
        current: &T,
        build: impl FnOnce(&mut Self, &mut Shared, &mut T),
        on_change: impl FnOnce(&mut Shared, &T, T),
    ) {
        let mut draft = current.clone();
        build(self, shared, &mut draft);
        if &draft != current {
            on_change(shared, current, draft);
        }
    }

    /// Evaluates `build` against a cloned local draft of `current`, separating continuous
    /// preview edits (`on_live`) from discrete finalized commits (`on_commit`).
    ///
    /// During continuous pointer dragging or un-submitted typing inside child widgets, retains
    /// the pre-gesture baseline on [`UiTree`] indexed by `tag` and invokes `on_live(current, updated)`
    /// without pushing redundant undo steps. When editing concludes (Enter, blur, drag release,
    /// reset button, checkbox, or combobox) and the final value diverges from the stored baseline,
    /// consumes the baseline and invokes `on_commit(origin, final_value)`.
    pub fn edit_snapshot_committed<T: Clone + PartialEq + Send + Sync + 'static>(
        &mut self,
        tag: u64,
        current: &T,
        build: impl FnOnce(&mut Self, &mut T),
        on_live: impl FnOnce(&T, T),
        on_commit: impl FnOnce(T, T),
    ) {
        let mut unit = ();
        self.edit_snapshot_committed_with(
            &mut unit,
            tag,
            current,
            |s, (), draft| build(s, draft),
            |(), prev, next| on_live(prev, next),
            |(), origin, next| on_commit(origin, next),
        );
    }

    /// Two-phase live/commit snapshot editor threading mutable `shared` state sequentially
    /// across `build`, `on_live`, and `on_commit` without borrow conflicts.
    pub fn edit_snapshot_committed_with<Shared, T: Clone + PartialEq + Send + Sync + 'static>(
        &mut self,
        shared: &mut Shared,
        tag: u64,
        current: &T,
        build: impl FnOnce(&mut Self, &mut Shared, &mut T),
        on_live: impl FnOnce(&mut Shared, &T, T),
        on_commit: impl FnOnce(&mut Shared, T, T),
    ) {
        let mut draft = current.clone();
        self.tree.push_commit_scope();
        build(self, shared, &mut draft);
        let (committed, live_drag) = self.tree.pop_commit_scope();

        if live_drag && !committed {
            if &draft != current {
                self.tree.record_snapshot_origin(tag, current);
                on_live(shared, current, draft);
            }
            return;
        }

        let origin = self
            .tree
            .take_snapshot_origin::<T>(tag)
            .unwrap_or_else(|| current.clone());
        if draft != origin {
            on_commit(shared, origin, draft);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::{InteractionEvent, Point, Rect, UiTree, WidgetRole};

    #[test]
    fn test_edit_snapshot_invokes_callback_only_on_mutation() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let mut scope = UiScope::new(&mut tree, root);
        let base = ("initial".to_string(), 10_i32);
        let mut calls = 0_u32;

        scope.edit_snapshot(
            &base,
            |_s, draft| {
                let _ = draft.1;
            },
            |_old, _new| calls += 1,
        );
        assert_eq!(calls, 0);

        let mut captured = None;
        scope.edit_snapshot(
            &base,
            |_s, draft| {
                draft.0.push_str("_edited");
                draft.1 = 25;
            },
            |old, new| {
                assert_eq!(old.1, 10);
                captured = Some(new);
            },
        );
        assert_eq!(captured, Some(("initial_edited".to_string(), 25)));
    }

    #[test]
    fn test_prop_val_and_on_any_change_scope_emit_without_manual_flags() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let mut outer_idle = false;
        {
            let mut scope = UiScope::new(&mut tree, root);
            scope.on_any_change(
                |s| {
                    s.prop_i64_val("Health", 50, 0..=100, |_| {});
                },
                || outer_idle = true,
            );
        }
        assert!(!outer_idle);

        let num_tag = tree
            .iter()
            .find(|(_, n)| n.role == WidgetRole::NumericInput && n.tag != 0)
            .map(|(_, n)| n.tag)
            .expect("numeric input must be tagged");
        let mut tree2 = UiTree::new();
        let root2 = tree2.create_root().expect("root2");
        tree2
            .tag_rects
            .insert(num_tag, Rect::new(0.0, 0.0, 90.0, 22.0));
        let drag = [(
            num_tag,
            InteractionEvent::Drag {
                delta: Point::new(40.0, 0.0),
            },
        )];
        let mut emitted = None;
        let mut outer_changed = false;
        let mut inner_changed = false;
        {
            let mut scope = UiScope::with_tagged_interactions(&mut tree2, root2, &drag, None);
            scope.on_any_change(
                |outer| {
                    outer.on_any_change(
                        |inner| inner.prop_i64_val("Health", 50, 0..=100, |v| emitted = Some(v)),
                        || inner_changed = true,
                    );
                },
                || outer_changed = true,
            );
        }
        assert!(emitted.is_some_and(|v| v > 50));
        assert!(inner_changed && outer_changed);
    }

    #[test]
    fn test_edit_snapshot_committed_tracks_live_drag_and_commits_origin_on_release() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let scope_tag = 0xAA01_u64;
        let drag_tag = {
            let mut probe = UiScope::new(&mut tree, root);
            probe.prop_f32("Intensity", &mut 1.0, 0.0..=10.0, 0.1);
            probe.tree.clear();
            let s = UiScope::new(&mut tree, root);
            s.tag_for("Intensity")
        };

        // Re-create clean tree and seed drag tag rect so drag interactions hit.
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        tree.tag_rects
            .insert(drag_tag, Rect::new(0.0, 0.0, 80.0, 22.0));

        let mut model = 1.0_f32;
        let mut live_calls = Vec::new();
        let mut commits = Vec::new();

        // 1. Live drag frames must emit only on_live and keep origin=1.0.
        let drag1 = [(
            drag_tag,
            InteractionEvent::Drag {
                delta: Point::new(10.0, 0.0),
            },
        )];
        tree.event_state.is_pointer_drag_active = true;
        tree.event_state.pointer_capture_tag = Some(drag_tag);
        {
            let cur = model;
            let mut scope = UiScope::with_tagged_interactions(&mut tree, root, &drag1, None);
            scope.edit_snapshot_committed(
                scope_tag,
                &cur,
                |s, draft| {
                    s.prop_f32("Intensity", draft, 0.0..=10.0, 0.1);
                },
                |prev, next| {
                    live_calls.push((*prev, next));
                    model = next;
                },
                |orig, final_v| commits.push((orig, final_v)),
            );
        }
        assert_eq!(live_calls.len(), 1);
        assert!(commits.is_empty());
        assert!((model - 2.0).abs() < 1e-4);

        // 2. Drag release frame must emit exactly one commit with full origin=1.0 -> 2.0.
        tree.clear();
        let root2 = tree.create_root().expect("root2");
        tree.event_state.is_pointer_drag_active = false;
        tree.event_state.pointer_capture_tag = None;
        tree.event_state.frame_drag_released_tag = Some(drag_tag);
        {
            let mut scope = UiScope::new(&mut tree, root2);
            scope.edit_snapshot_committed(
                scope_tag,
                &model,
                |s, draft| {
                    s.prop_f32("Intensity", draft, 0.0..=10.0, 0.1);
                },
                |_, _| panic!("drag release must commit instead of calling on_live"),
                |orig, final_v| commits.push((orig, final_v)),
            );
        }
        assert_eq!(commits.len(), 1);
        assert!((commits[0].0 - 1.0).abs() < 1e-4);
        assert!((commits[0].1 - 2.0).abs() < 1e-4);

        // 3. Negative case: unchanged idle frame must emit neither live nor commit.
        tree.clear();
        let root3 = tree.create_root().expect("root3");
        tree.event_state.frame_drag_released_tag = None;
        let mut unexpected_live = false;
        let mut unexpected_commit = false;
        {
            let mut scope = UiScope::new(&mut tree, root3);
            scope.edit_snapshot_committed(
                scope_tag,
                &model,
                |s, draft| {
                    s.prop_f32("Intensity", draft, 0.0..=10.0, 0.1);
                },
                |_, _| unexpected_live = true,
                |_, _| unexpected_commit = true,
            );
        }
        assert!(!unexpected_live && !unexpected_commit);
    }
}
