// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Shared 2D Physics Inspector Helpers
//!
//! Reusable zero-`let` declarative property helpers for optional scalar/vector overrides
//! and shared `ColliderMaterial2D` coefficient editing inside 2D physics cards.

use std::ops::RangeInclusive;

use ae_plugin_api::{ColliderMaterial2D, CombineRule2D};
use irisui::prelude::*;

use crate::ui::iris_bridge::inspector::fields;

/// Static labels for [`CombineRule2D`] dropdowns.
pub(crate) const COMBINE_RULE_LABELS: [&str; 4] = ["Average", "Min", "Multiply", "Max"];

/// Maps a [`CombineRule2D`] to its dropdown index.
#[inline]
#[must_use]
pub(crate) const fn combine_rule_to_index(rule: CombineRule2D) -> usize {
    match rule {
        CombineRule2D::Average => 0,
        CombineRule2D::Min => 1,
        CombineRule2D::Multiply => 2,
        CombineRule2D::Max => 3,
    }
}

/// Maps a dropdown index back to a [`CombineRule2D`].
#[inline]
#[must_use]
pub(crate) const fn index_to_combine_rule(idx: usize) -> CombineRule2D {
    match idx {
        1 => CombineRule2D::Min,
        2 => CombineRule2D::Multiply,
        3 => CombineRule2D::Max,
        _ => CombineRule2D::Average,
    }
}

/// Emits an optional `f32` override checkbox coupled cleanly to a scalar scrubber when enabled.
pub(crate) fn draw_opt_f32_row(
    scope: &mut UiScope<'_>,
    toggle_label: &str,
    value_label: &str,
    opt: &mut Option<f32>,
    default_val: f32,
    range: RangeInclusive<f32>,
    speed: f32,
) {
    fields::prop_toggle(scope, toggle_label, opt.is_some(), || {
        *opt = if opt.is_some() {
            None
        } else {
            Some(default_val)
        };
    });
    scope.when_some(opt.as_mut(), |s, inner| {
        fields::prop_f32(s, value_label, inner, range, speed);
    });
}

/// Emits an optional `[f32; 2]` override checkbox coupled cleanly to an X/Y scrubber when enabled.
pub(crate) fn draw_opt_vec2_row(
    scope: &mut UiScope<'_>,
    toggle_label: &str,
    value_label: &str,
    opt: &mut Option<[f32; 2]>,
    default_val: [f32; 2],
    speed: f32,
) {
    fields::prop_toggle(scope, toggle_label, opt.is_some(), || {
        *opt = if opt.is_some() {
            None
        } else {
            Some(default_val)
        };
    });
    scope.when_some(opt.as_mut(), |s, inner| {
        fields::prop_vec2_xy(s, value_label, inner, speed);
    });
}

/// Emits all surface response coefficients for a [`ColliderMaterial2D`].
pub(crate) fn draw_material_2d_fields(scope: &mut UiScope<'_>, mat: &mut ColliderMaterial2D) {
    fields::prop_f32(scope, "Friction", &mut mat.friction, 0.0..=10.0, 0.02);
    fields::prop_f32(scope, "Restitution", &mut mat.restitution, 0.0..=1.0, 0.02);
    fields::prop_f32(scope, "Density", &mut mat.density, 0.0..=1000.0, 0.05);
    fields::prop_combobox(
        scope,
        "Friction Combine",
        combine_rule_to_index(mat.friction_combine),
        &COMBINE_RULE_LABELS,
        &mut mat.friction_combine,
        index_to_combine_rule,
    );
    fields::prop_combobox(
        scope,
        "Bounce Combine",
        combine_rule_to_index(mat.restitution_combine),
        &COMBINE_RULE_LABELS,
        &mut mat.restitution_combine,
        index_to_combine_rule,
    );
}

/// Draws a compact hex readout + `All` / `None` bitmask toggle strip for a 32-bit layer mask.
pub(crate) fn draw_layer_mask_row(scope: &mut UiScope<'_>, label: &str, mask: &mut u32) {
    scope.row_with().gap(6.0).show(|r| {
        r.label_styled_passive(
            "LayerMaskLbl",
            label,
            11.0,
            r.theme().text_muted,
            TextAlign::Left,
            Style::new().width(105.0).height(22.0),
        );
        r.text_colored_fmt(r.theme().text_primary, |b: &mut StackString<16>| {
            _ = std::fmt::Write::write_fmt(b, format_args!("0x{:08X}", *mask));
        });
        r.button("All##mask_all").on_click(|| *mask = u32::MAX);
        r.button("None##mask_none").on_click(|| *mask = 0);
    });
}
