// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative Inspector controls for advanced 3D `LineRenderer` geometry:
//! cross-sections (`Planar`, `MultiPlane`, `Tube`, `CustomProfile`), twist curve endpoints,
//! per-point attribute initialization/clearing, and independent `uv1` channel controls.
//!
//! Strictly adheres to Rule 1.6 (zero imperative `let` statements) and Rule 5.3 (flat nesting).

use ae_plugin_api::{
    LineCrossSection, LinePointAttributes, LineRenderer, LineTextureMode, WidthKey,
};
use irisui::core::StackString;
use irisui::prelude::*;

use super::card::draw_u8_field;
use super::mapping;
use crate::ui::iris_bridge::inspector::fields;

fn fmt_count_label(prefix: &str, count: usize) -> StackString<32> {
    StackString::from_args(format_args!("{prefix}: {count}"))
}

/// Draws the `"Cross Section"` selector and active parameter controls.
pub(crate) fn draw_cross_section_fields(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    fields::prop_combobox(
        scope,
        "Cross Sec",
        mapping::cross_section_to_idx(&line.cross_section),
        &mapping::CROSS_SECTION_LABELS,
        &mut line.cross_section,
        mapping::idx_to_cross_section,
    );
    match &mut line.cross_section {
        LineCrossSection::Planar => {}
        LineCrossSection::MultiPlane { planes } => {
            draw_u8_field(scope, "Planes", planes, 2..=4);
        }
        LineCrossSection::Tube { sides } => {
            draw_u8_field(scope, "Tube Sides", sides, 3..=32);
        }
        LineCrossSection::CustomProfile(pts) => {
            scope.property_row_styled("Profile", Some(105.0), |col| {
                col.label_styled_passive(
                    "LineProfileCount",
                    fmt_count_label("Verts", pts.len()).as_str(),
                    10.5,
                    col.theme().text_muted,
                    TextAlign::Left,
                    Style::new().height(18.0),
                );
            });
        }
    }
}

/// Draws `"Twist & Point Attrs"` controls for signed twist endpoints and parallel attribute rows.
pub(crate) fn draw_twist_and_attrs_section(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    fields::sub_foldout(
        scope,
        "line_twist_attrs",
        "Twist & Point Attrs",
        false,
        |s| {
            ensure_twist_endpoints(s, line);
            draw_point_attr_row(s, line);
        },
    );
}

fn ensure_twist_endpoints(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    scope.edit_snapshot(
        &line.twist_curve.sample(0.0),
        |s, draft| fields::prop_f32(s, "Twist Start", draft, -12.56..=12.56, 0.05),
        |_, next| {
            if line.twist_curve.keys.is_empty() {
                line.twist_curve
                    .keys
                    .extend_from_slice(&[WidthKey::new(0.0, next), WidthKey::new(1.0, next)]);
            } else {
                line.twist_curve.keys[0].value = next;
            }
            line.twist_curve.sanitize();
            line.bump_revision();
        },
    );
    scope.edit_snapshot(
        &line.twist_curve.sample(1.0),
        |s, draft| fields::prop_f32(s, "Twist End", draft, -12.56..=12.56, 0.05),
        |_, next| {
            if line.twist_curve.keys.len() < 2 {
                line.twist_curve.keys.push(WidthKey::new(1.0, next));
            } else {
                line.twist_curve
                    .keys
                    .last_mut()
                    .into_iter()
                    .for_each(|k| k.value = next);
            }
            line.twist_curve.sanitize();
            line.bump_revision();
        },
    );
}

fn draw_point_attr_row(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    scope
        .row_with()
        .gap(6.0)
        .align_items(AlignItems::Center)
        .show(|row| {
            row.label_styled_passive(
                "LineAttrCount",
                fmt_count_label("Attrs", line.point_attributes.len()).as_str(),
                10.5,
                row.theme().text_muted,
                TextAlign::Left,
                Style::new().height(18.0),
            );
            row.small_button("Sync Attrs##line_attr_sync").on_click(|| {
                line.point_attributes
                    .resize(line.points.len(), LinePointAttributes::default());
                line.bump_revision();
            });
            row.small_button("Clear##line_attr_clear").on_click(|| {
                line.point_attributes.clear();
                line.bump_revision();
            });
        });
}

/// Draws `"UV1 Channel"` controls for independent secondary UV mapping, scale, and scroll.
pub(crate) fn draw_uv1_section(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    fields::sub_foldout(scope, "line_uv1_channel", "UV1 Channel", false, |s| {
        fields::prop_combobox(
            s,
            "UV1 Mode",
            mapping::texture_mode_to_idx(&line.uv1.texture_mode),
            &mapping::TEXTURE_MODE_LABELS,
            &mut line.uv1.texture_mode,
            mapping::idx_to_texture_mode,
        );
        draw_uv1_mode_params(s, &mut line.uv1.texture_mode);
        fields::prop_vec2(
            s,
            "UV1 Scale",
            &mut line.uv1.texture_scale,
            ["U", "V"],
            0.02,
        );
        fields::prop_vec2(s, "UV1 Scroll", &mut line.uv1.uv_scroll, ["U", "V"], 0.02);
    });
}

fn draw_uv1_mode_params(scope: &mut UiScope<'_>, mode: &mut LineTextureMode) {
    match mode {
        LineTextureMode::Tile { units_per_repeat } => {
            fields::prop_f32(scope, "UV1 Tile", units_per_repeat, 0.01..=100.0, 0.05);
        }
        LineTextureMode::RepeatPerSegment { repeats } => {
            fields::prop_f32(scope, "UV1 Rep/Seg", repeats, 0.01..=64.0, 0.05);
        }
        LineTextureMode::Stretch | LineTextureMode::DistributePerSegment => {}
    }
}
