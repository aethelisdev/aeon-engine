// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Aligned Inspector Property Field Helpers
//!
//! Enforces one unified vertical label column (`105px`) and aligned right-hand control column
//! (`144px`) across all 2D and 3D Inspector sections using purely existing [`irisui`] `UiScope`
//! primitives without modifying `crates/irisui/*` or introducing imperative `let` plumbing.

use std::ops::RangeInclusive;

use irisui::prelude::*;
use irisui::widgets::declarative::scope::ComboRowLayout;

use super::types::DEFAULT_INSPECTOR_LABEL_WIDTH;

/// Unified width in logical pixels for single-column Inspector controls (matches `prop_vec2` width).
pub const INSPECTOR_CONTROL_WIDTH: f32 = 144.0;

/// XOR salt isolating `prop_toggle` checkbox tags from component remove tags.
const TOGGLE_TAG_SALT: u64 = 0x544F_4747_4C45_0000;
/// XOR salt isolating compact `prop_bool_pair` channel A tags.
const PAIR_A_TAG_SALT: u64 = 0x5041_4952_5F41_0000;
/// XOR salt isolating compact `prop_bool_pair` channel B tags.
const PAIR_B_TAG_SALT: u64 = 0x5041_4952_5F42_0000;
/// XOR salt isolating aligned foldout header tags.
const FOLDOUT_TAG_SALT: u64 = 0x464F_4C44_4F55_5400;

/// Emits a boolean checkbox row aligned to [`DEFAULT_INSPECTOR_LABEL_WIDTH`].
#[inline]
pub fn prop_bool(scope: &mut UiScope<'_>, label: &str, checked: &mut bool) {
    scope.prop_bool_styled(label, checked, Some(DEFAULT_INSPECTOR_LABEL_WIDTH));
}

/// Emits a read-only toggle checkbox row aligned to [`DEFAULT_INSPECTOR_LABEL_WIDTH`].
pub fn prop_toggle(scope: &mut UiScope<'_>, label: &str, checked: bool, on_toggle: impl FnOnce()) {
    scope.property_row_styled(label, Some(DEFAULT_INSPECTOR_LABEL_WIDTH), |slot| {
        slot.checkbox_val_tagged("", UiScope::action_tag(label) ^ TOGGLE_TAG_SALT, checked)
            .on_click(on_toggle);
    });
}

/// Emits two compact boolean toggles side by side (e.g. `Flip: [ ] X  [ ] Y`) aligned to
/// [`DEFAULT_INSPECTOR_LABEL_WIDTH`].
pub fn prop_bool_pair(
    scope: &mut UiScope<'_>,
    label: &str,
    label_a: &str,
    val_a: &mut bool,
    label_b: &str,
    val_b: &mut bool,
) {
    scope.property_row_styled(label, Some(DEFAULT_INSPECTOR_LABEL_WIDTH), |slot| {
        slot.row_with()
            .gap(10.0)
            .align_items(AlignItems::Center)
            .show(|pair| {
                draw_compact_check(
                    pair,
                    label_a,
                    UiScope::action_tag(label) ^ PAIR_A_TAG_SALT,
                    val_a,
                );
                draw_compact_check(
                    pair,
                    label_b,
                    UiScope::action_tag(label) ^ PAIR_B_TAG_SALT,
                    val_b,
                );
            });
    });
}

fn draw_compact_check(scope: &mut UiScope<'_>, caption: &str, tag: u64, checked: &mut bool) {
    scope
        .row_with()
        .gap(4.0)
        .align_items(AlignItems::Center)
        .show(|item| {
            item.checkbox_tagged("", tag, checked);
            item.label_styled_passive(
                "PairCheckLbl",
                caption,
                11.0,
                item.theme().text_muted,
                TextAlign::Left,
                Style::new().height(16.0),
            );
        });
}

/// Emits an `f32` scrubber row aligned to [`DEFAULT_INSPECTOR_LABEL_WIDTH`] and [`INSPECTOR_CONTROL_WIDTH`].
#[inline]
pub fn prop_f32(
    scope: &mut UiScope<'_>,
    label: &str,
    value: &mut f32,
    range: RangeInclusive<f32>,
    speed: f32,
) {
    scope.prop_f32_styled(
        label,
        value,
        range,
        speed,
        Some(DEFAULT_INSPECTOR_LABEL_WIDTH),
        Some(INSPECTOR_CONTROL_WIDTH),
    );
}

/// Emits an `i32` integer scrubber row aligned to [`DEFAULT_INSPECTOR_LABEL_WIDTH`] and
/// [`INSPECTOR_CONTROL_WIDTH`].
#[inline]
pub fn prop_i32(scope: &mut UiScope<'_>, label: &str, value: &mut i32, range: RangeInclusive<i32>) {
    scope.prop_i32_styled(
        label,
        value,
        range,
        Some(DEFAULT_INSPECTOR_LABEL_WIDTH),
        Some(INSPECTOR_CONTROL_WIDTH),
    );
}

/// Emits a 2D vector property row with custom axis labels aligned to [`DEFAULT_INSPECTOR_LABEL_WIDTH`].
#[inline]
pub fn prop_vec2(
    scope: &mut UiScope<'_>,
    label: &str,
    values: &mut [f32; 2],
    axis_labels: [&str; 2],
    speed: f32,
) {
    scope.prop_vec2_styled(
        label,
        values,
        axis_labels,
        speed,
        Some(DEFAULT_INSPECTOR_LABEL_WIDTH),
        None,
    );
}

/// Emits a standard `["X", "Y"]` 2D vector property row aligned to [`DEFAULT_INSPECTOR_LABEL_WIDTH`].
#[inline]
pub fn prop_vec2_xy(scope: &mut UiScope<'_>, label: &str, values: &mut [f32; 2], speed: f32) {
    prop_vec2(scope, label, values, ["X", "Y"], speed);
}

/// Emits a mapped enum combobox row aligned to [`DEFAULT_INSPECTOR_LABEL_WIDTH`] and
/// [`INSPECTOR_CONTROL_WIDTH`].
#[inline]
pub fn prop_combobox<T>(
    scope: &mut UiScope<'_>,
    label: &str,
    current_idx: usize,
    options: &[&str],
    target: &mut T,
    map_fn: impl FnOnce(usize) -> T,
) {
    scope.prop_combobox_mapped_styled(
        label,
        current_idx,
        options,
        ComboRowLayout::new(DEFAULT_INSPECTOR_LABEL_WIDTH, INSPECTOR_CONTROL_WIDTH),
        target,
        map_fn,
    );
}

/// Emits an RGBA color swatch row aligned to [`DEFAULT_INSPECTOR_LABEL_WIDTH`] and
/// [`INSPECTOR_CONTROL_WIDTH`].
pub fn prop_color_rgba(scope: &mut UiScope<'_>, label: &str, rgba: &mut [f32; 4]) {
    scope.edit_snapshot(
        &Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3]),
        |s, col| {
            s.prop_color_styled(
                label,
                col,
                Some(DEFAULT_INSPECTOR_LABEL_WIDTH),
                Some(INSPECTOR_CONTROL_WIDTH),
            );
        },
        |_, next| *rgba = [next.r, next.g, next.b, next.a],
    );
}

/// Emits a right-column-aligned secondary action button (e.g. `"Auto Outline from Sprite"`).
pub fn prop_action_button(
    scope: &mut UiScope<'_>,
    name: &'static str,
    caption: &str,
    on_click: impl FnOnce(),
) {
    scope.property_row_styled("", Some(DEFAULT_INSPECTOR_LABEL_WIDTH), |slot| {
        slot.container_tagged_resp(
            name,
            Style::new()
                .width(INSPECTOR_CONTROL_WIDTH)
                .height(22.0)
                .align_items(AlignItems::Center)
                .justify_content(JustifyContent::Center)
                .border_radius(4.0)
                .border(1.0, slot.theme().card_border)
                .background(slot.theme().card_bg),
            WidgetRole::Button,
            UiScope::action_tag(name),
            |btn| {
                btn.label_styled_passive(
                    "ActionBtnLbl",
                    caption,
                    10.5,
                    btn.theme().text_primary,
                    TextAlign::Center,
                    Style::new().height(16.0),
                );
            },
        )
        .on_click(on_click);
    });
}

/// Emits a lightweight indented sub-foldout (`▸` / `▾`) without heavy inner card boxes.
pub fn sub_foldout(
    scope: &mut UiScope<'_>,
    key: &str,
    title: &str,
    default_open: bool,
    body: impl FnOnce(&mut UiScope<'_>),
) {
    draw_foldout_toggle(
        scope,
        key,
        title,
        scope.is_collapsing_open(UiScope::action_tag(key) ^ FOLDOUT_TAG_SALT, default_open),
        default_open,
    );
    scope.when(
        scope.is_collapsing_open(UiScope::action_tag(key) ^ FOLDOUT_TAG_SALT, default_open),
        |inner| {
            inner.container_named(
                "SubFoldoutBody",
                Style::new()
                    .flex_col()
                    .align_items(AlignItems::Stretch)
                    .padding_insets(Insets::new(2.0, 0.0, 4.0, 10.0))
                    .gap(2.0),
                body,
            );
        },
    );
}

fn draw_foldout_toggle(
    scope: &mut UiScope<'_>,
    key: &str,
    title: &str,
    is_open: bool,
    default_open: bool,
) {
    scope
        .container_tagged_resp(
            "SubFoldoutHeader",
            Style::new()
                .flex_row()
                .align_items(AlignItems::Center)
                .height(21.0)
                .gap(4.0)
                .padding_insets(Insets::new(0.0, 4.0, 0.0, 2.0))
                .border_radius(3.0)
                .background(scope.theme().panel_bg),
            WidgetRole::Button,
            UiScope::action_tag(key) ^ FOLDOUT_TAG_SALT,
            |hdr| {
                hdr.label_styled_passive(
                    "SubFoldoutArrow",
                    if is_open { "▾" } else { "▸" },
                    10.0,
                    hdr.theme().text_muted,
                    TextAlign::Center,
                    Style::new().width(12.0).height(15.0),
                );
                hdr.label_styled_passive(
                    "SubFoldoutTitle",
                    title,
                    11.0,
                    hdr.theme().text_secondary,
                    TextAlign::Left,
                    Style::new().height(16.0),
                );
            },
        )
        .on_click(|| {
            scope.set_collapsing_open(
                UiScope::action_tag(key) ^ FOLDOUT_TAG_SALT,
                !scope
                    .is_collapsing_open(UiScope::action_tag(key) ^ FOLDOUT_TAG_SALT, default_open),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_aligned_fields_share_exact_label_width_across_bool_vec2_f32_and_combo() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let mut b = true;
        let mut f = 1.5_f32;
        let mut v = [2.0_f32, 3.0];
        let mut pair_a = false;
        let mut pair_b = true;
        let mut choice = 0_usize;
        let mut rgba = [0.2_f32, 0.5, 0.8, 1.0];

        {
            let mut scope = UiScope::new(&mut tree, root);
            scope.column(|col| {
                prop_bool(col, "Enabled:", &mut b);
                prop_f32(col, "Gravity:", &mut f, 0.0..=10.0, 0.1);
                prop_vec2_xy(col, "Scale", &mut v, 0.01);
                prop_bool_pair(col, "Flip", "X", &mut pair_a, "Y", &mut pair_b);
                prop_combobox(col, "Mode:", choice, &["A", "B"], &mut choice, |i| i);
                prop_color_rgba(col, "Tint:", &mut rgba);
            });
        }
        UiScope::new(&mut tree, root).finish_layout(Rect::new(0.0, 0.0, 320.0, 600.0));

        let control_xs: Vec<f32> = tree
            .iter()
            .filter(|(_, n)| {
                n.role == WidgetRole::Checkbox
                    || n.name.as_deref() == Some("ComboPill")
                    || n.name.as_deref() == Some("ColorSwatchPill")
                    || n.name.as_deref() == Some("NumBox_Scale_X")
                    || n.name.as_deref() == Some("DragPill")
            })
            .filter(|(_, n)| n.tag != (UiScope::action_tag("Flip") ^ PAIR_B_TAG_SALT))
            .map(|(_, n)| n.computed_rect.x)
            .collect();
        assert!(
            control_xs.len() >= 5,
            "Expected >= 5 aligned row controls, got {:?}",
            control_xs
        );
        let first_x = control_xs[0];
        assert!(
            control_xs.iter().all(|&x| (x - first_x).abs() < 4.5),
            "All Inspector row controls must start on the same vertical seam (~{first_x}), got {:?}",
            control_xs
        );
    }

    #[test]
    fn test_sub_foldout_toggles_and_respects_default_closed_state() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            sub_foldout(&mut scope, "Extra", "Additional Settings", false, |s| {
                s.label_desc("FoldoutChild", "Hidden initially");
            });
        }
        assert!(tree.find_node_by_name("FoldoutChild").is_none());

        // Click to open.
        tree.clear();
        let root = tree.create_root().expect("root");
        tree.event_state.frame_clicked_tag = Some(UiScope::action_tag("Extra") ^ FOLDOUT_TAG_SALT);
        {
            let mut scope = UiScope::new(&mut tree, root);
            sub_foldout(&mut scope, "Extra", "Additional Settings", false, |s| {
                s.label_desc("FoldoutChild", "Hidden initially");
            });
        }
        tree.event_state.frame_clicked_tag = None;
        tree.clear();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            sub_foldout(&mut scope, "Extra", "Additional Settings", false, |s| {
                s.label_desc("FoldoutChild", "Hidden initially");
            });
        }
        assert!(tree.find_node_by_name("FoldoutChild").is_some());
    }
}
