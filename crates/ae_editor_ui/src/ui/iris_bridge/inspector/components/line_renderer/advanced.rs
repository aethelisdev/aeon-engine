// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative Inspector controls for advanced 3D `LineRenderer` geometry:
//! cross-sections (`Planar`, `MultiPlane`, `Tube`, `CustomProfile` inline vertices), signed
//! twist curve endpoints, per-point attribute inline editors, and independent `uv1` controls.
//!
//! Strictly adheres to Rule 1.6 (zero imperative `let` statements) and Rule 5.3 (`<= 16` spaces).

use ae_plugin_api::{
    AssetHandle, LineCrossSection, LinePointAttributes, LineRenderer, LineTextureMode, WidthKey,
};
use irisui::core::StackString;
use irisui::prelude::*;

use super::card::{draw_slot_row, draw_u8_field};
use super::mapping;
use crate::ui::iris_bridge::inspector::fields;

const MAX_INLINE_PROFILE_ROWS: usize = 16;
const MAX_INLINE_ATTR_ROWS: usize = 16;

fn fmt_count_label(prefix: &str, count: usize) -> StackString<32> {
    StackString::from_args(format_args!("{prefix}: {count}"))
}

fn fmt_indexed_label(prefix: &str, idx: usize) -> StackString<16> {
    StackString::from_args(format_args!("{prefix}{idx}"))
}

fn fmt_asset_handle(h: AssetHandle) -> StackString<32> {
    StackString::from_args(format_args!("Tex #{}", h.as_ffi_u32()))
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
        LineCrossSection::CustomProfile(pts) => draw_custom_profile_editor(scope, pts),
    }
}

fn draw_custom_profile_editor(scope: &mut UiScope<'_>, pts: &mut Vec<[f32; 2]>) {
    scope
        .row_with()
        .gap(4.0)
        .align_items(AlignItems::Center)
        .show(|row| draw_profile_toolbar(row, pts));
    for idx in 0..pts.len().min(MAX_INLINE_PROFILE_ROWS) {
        fields::prop_vec2(
            scope,
            fmt_indexed_label("V", idx).as_str(),
            &mut pts[idx],
            ["S", "N"],
            0.02,
        );
    }
}

fn draw_profile_toolbar(row: &mut UiScope<'_>, pts: &mut Vec<[f32; 2]>) {
    row.label_styled_passive(
        "LineProfileCount",
        fmt_count_label("Verts", pts.len()).as_str(),
        10.5,
        row.theme().text_muted,
        TextAlign::Left,
        Style::new().height(18.0),
    );
    row.small_button("+ Vert##line_prof_add").on_click(|| {
        pts.push([0.0, 0.5]);
    });
    row.small_button("- Vert##line_prof_pop").on_click(|| {
        pts.pop();
    });
}

/// Draws `"Twist & Point Attrs"` controls for signed twist endpoints and per-point overrides.
pub(crate) fn draw_twist_and_attrs_section(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    fields::sub_foldout(
        scope,
        "line_twist_attrs",
        "Twist & Point Attrs",
        false,
        |s| {
            ensure_twist_endpoints(s, line);
            draw_point_attr_section(s, line);
        },
    );
}

fn set_twist_start(line: &mut LineRenderer, next: f32) {
    if line.twist_curve.keys.is_empty() {
        line.twist_curve
            .keys
            .extend_from_slice(&[WidthKey::new(0.0, next), WidthKey::new(1.0, next)]);
    } else {
        line.twist_curve.keys[0].t = 0.0;
        line.twist_curve.keys[0].value = next;
    }
    line.twist_curve.sanitize();
    line.bump_revision();
}

fn set_twist_end(line: &mut LineRenderer, next: f32) {
    if line.twist_curve.keys.len() < 2 {
        line.twist_curve.keys.push(WidthKey::new(1.0, next));
    } else {
        line.twist_curve.keys.last_mut().into_iter().for_each(|k| {
            k.t = 1.0;
            k.value = next;
        });
    }
    line.twist_curve.sanitize();
    line.bump_revision();
}

fn ensure_twist_endpoints(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    scope.edit_snapshot(
        &line.twist_curve.sample(0.0),
        |s, draft| fields::prop_f32(s, "Twist Start", draft, -12.56..=12.56, 0.05),
        |_, next| set_twist_start(line, next),
    );
    scope.edit_snapshot(
        &line.twist_curve.sample(1.0),
        |s, draft| fields::prop_f32(s, "Twist End", draft, -12.56..=12.56, 0.05),
        |_, next| set_twist_end(line, next),
    );
}

fn draw_point_attr_section(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    scope
        .row_with()
        .gap(6.0)
        .align_items(AlignItems::Center)
        .show(|row| draw_point_attr_toolbar(row, line));
    for idx in 0..line.point_attributes.len().min(MAX_INLINE_ATTR_ROWS) {
        draw_single_point_attr(scope, idx, &mut line.point_attributes[idx]);
    }
}

fn draw_point_attr_toolbar(row: &mut UiScope<'_>, line: &mut LineRenderer) {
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
}

fn draw_single_point_attr(scope: &mut UiScope<'_>, idx: usize, attr: &mut LinePointAttributes) {
    fields::prop_f32(
        scope,
        fmt_indexed_label("W", idx).as_str(),
        &mut attr.width_scale,
        0.0..=16.0,
        0.05,
    );
    fields::prop_f32(
        scope,
        fmt_indexed_label("Tw", idx).as_str(),
        &mut attr.twist_rad,
        -12.56..=12.56,
        0.05,
    );
}

/// Draws `"UV1 Channel"` controls for independent secondary UV mapping, scale, scroll, and texture.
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
        draw_slot_row(
            s,
            "UV1 Texture",
            "Clear##line_uv1_tex_clear",
            &mut line.uv1.texture,
            fmt_asset_handle,
        );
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
