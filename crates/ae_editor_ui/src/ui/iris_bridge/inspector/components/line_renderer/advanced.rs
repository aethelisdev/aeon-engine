// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative Inspector controls for advanced 3D `LineRenderer` geometry:
//! cross-sections (`Planar`, `MultiPlane`, `Tube`, `CustomProfile` inline vertices), signed
//! `twist_curve` `CurveEditor`, per-point attribute inline editors (`width_scale`, `twist_rad`,
//! and HDR/RGBA `color`), and independent `uv1` controls with asset picker slots.
//!
//! Strictly adheres to Rule 1.6 (zero imperative `let` statements) and Rule 5.3 (`<= 16` spaces).

use ae_plugin_api::{LineCrossSection, LinePointAttributes, LineRenderer, LineTextureMode};
use irisui::core::StackString;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::card::{draw_asset_handle_slot, draw_u8_field};
use super::editors::{
    apply_curve_keys_to, collect_curve_keys_from, draw_curve_widget, draw_hdr_rgba_fields,
    draw_paginated,
};
use super::mapping;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::line_renderer_types::{LineAssetSlot, LineRendererEditorState};
use crate::ui::types::EngineUiAction;

const TAG_LINE_TWIST_CURVE: u64 = UiTag::from_str("ae.inspector.line.twist_curve").raw();
const MAX_INLINE_PROFILE_ROWS: usize = 16;
const MAX_INLINE_ATTR_ROWS: usize = 16;

fn fmt_count_label(prefix: &str, count: usize) -> StackString<32> {
    StackString::from_args(format_args!("{prefix}: {count}"))
}

fn fmt_indexed_label(prefix: &str, idx: usize) -> StackString<16> {
    StackString::from_args(format_args!("{prefix}{idx}"))
}

/// Draws the `"Cross Section"` selector and active parameter controls.
pub(crate) fn draw_cross_section_fields(
    scope: &mut UiScope<'_>,
    line: &mut LineRenderer,
    profile_page: &mut usize,
) {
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
        LineCrossSection::CustomProfile(_) => draw_custom_profile_editor(scope, line, profile_page),
    }
}

fn draw_custom_profile_editor(
    scope: &mut UiScope<'_>,
    line: &mut LineRenderer,
    profile_page: &mut usize,
) {
    scope
        .row_with()
        .gap(4.0)
        .align_items(AlignItems::Center)
        .show(|row| draw_profile_toolbar(row, line));
    match &mut line.cross_section {
        LineCrossSection::CustomProfile(pts) => {
            draw_profile_vertex_rows(scope, pts, profile_page);
        }
        LineCrossSection::Planar
        | LineCrossSection::MultiPlane { .. }
        | LineCrossSection::Tube { .. } => {}
    }
}

fn draw_profile_vertex_rows(
    scope: &mut UiScope<'_>,
    pts: &mut [[f32; 2]],
    profile_page: &mut usize,
) {
    draw_paginated(
        scope,
        "LineProfilePage",
        pts.len(),
        MAX_INLINE_PROFILE_ROWS,
        profile_page,
        |s, start, end| {
            for (idx, pt) in pts.iter_mut().enumerate().take(end).skip(start) {
                fields::prop_vec2(
                    s,
                    fmt_indexed_label("V", idx).as_str(),
                    pt,
                    ["S", "N"],
                    0.02,
                );
            }
        },
    );
}

fn push_profile_vertex(line: &mut LineRenderer) {
    match &mut line.cross_section {
        LineCrossSection::CustomProfile(pts) => {
            pts.push([0.0, 0.5]);
            line.bump_revision();
        }
        LineCrossSection::Planar
        | LineCrossSection::MultiPlane { .. }
        | LineCrossSection::Tube { .. } => {}
    }
}

fn pop_profile_vertex(line: &mut LineRenderer) {
    match &mut line.cross_section {
        LineCrossSection::CustomProfile(pts) => {
            if pts.pop().is_some() {
                line.bump_revision();
            }
        }
        LineCrossSection::Planar
        | LineCrossSection::MultiPlane { .. }
        | LineCrossSection::Tube { .. } => {}
    }
}

fn profile_vertex_count(line: &LineRenderer) -> usize {
    match &line.cross_section {
        LineCrossSection::CustomProfile(pts) => pts.len(),
        _ => 0,
    }
}

fn draw_profile_toolbar(row: &mut UiScope<'_>, line: &mut LineRenderer) {
    row.label_styled_passive(
        "LineProfileCount",
        fmt_count_label("Verts", profile_vertex_count(line)).as_str(),
        10.5,
        row.theme().text_muted,
        TextAlign::Left,
        Style::new().height(18.0),
    );
    row.small_button("+ Vert##line_prof_add")
        .on_click(|| push_profile_vertex(line));
    row.small_button("- Vert##line_prof_pop")
        .on_click(|| pop_profile_vertex(line));
}

/// Draws `"Twist & Point Attrs"` with a full signed [`CurveEditor`] for `twist_curve` and
/// inline per-point `width_scale`, `twist_rad`, and HDR/RGBA `color` controls.
pub(crate) fn draw_twist_and_attrs_section(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    line: &mut LineRenderer,
    ui_state: &mut LineRendererEditorState,
) {
    fields::sub_foldout(
        scope,
        "line_twist_attrs",
        "Twist & Point Attrs",
        false,
        |s| {
            draw_twist_curve_editor(s, entity, line, ui_state);
            draw_point_attr_section(s, line, &mut ui_state.attrs_page);
        },
    );
}

#[inline]
#[must_use]
fn twist_curve_bounds(keys: &[CurveEditorKey]) -> (f32, f32) {
    (-twist_curve_max_abs(keys), twist_curve_max_abs(keys))
}

#[inline]
#[must_use]
fn twist_curve_max_abs(keys: &[CurveEditorKey]) -> f32 {
    keys.iter()
        .map(|k| k.value.abs())
        .filter(|v| v.is_finite())
        .fold(12.56_f32, f32::max)
        .max(12.56)
}

fn draw_twist_curve_editor(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    line: &mut LineRenderer,
    ui_state: &mut LineRendererEditorState,
) {
    scope.edit_snapshot(
        &collect_curve_keys_from(&line.twist_curve.keys),
        |s, draft| {
            draw_curve_widget(
                s,
                TAG_LINE_TWIST_CURVE ^ entity.to_bits().get(),
                twist_curve_bounds(draft),
                false,
                draft,
                &mut ui_state.twist_curve_state,
            );
        },
        |_, updated| {
            apply_curve_keys_to(&mut line.twist_curve.keys, updated);
            line.twist_curve.sanitize();
            line.bump_revision();
        },
    );
}

fn draw_point_attr_section(
    scope: &mut UiScope<'_>,
    line: &mut LineRenderer,
    attrs_page: &mut usize,
) {
    scope
        .row_with()
        .gap(6.0)
        .align_items(AlignItems::Center)
        .show(|row| draw_point_attr_toolbar(row, line));
    draw_paginated(
        scope,
        "LineAttrsPage",
        line.point_attributes.len(),
        MAX_INLINE_ATTR_ROWS,
        attrs_page,
        |s, start, end| {
            for (idx, attr) in line
                .point_attributes
                .iter_mut()
                .enumerate()
                .take(end)
                .skip(start)
            {
                draw_single_point_attr(s, idx, attr);
            }
        },
    );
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
        if !line.point_attributes.is_empty() {
            line.point_attributes.clear();
            line.bump_revision();
        }
    });
}

fn draw_single_point_attr(scope: &mut UiScope<'_>, idx: usize, attr: &mut LinePointAttributes) {
    scope.with_id(idx, |s| {
        fields::prop_f32(
            s,
            fmt_indexed_label("W", idx).as_str(),
            &mut attr.width_scale,
            0.0..=16.0,
            0.05,
        );
        fields::prop_f32(
            s,
            fmt_indexed_label("Tw", idx).as_str(),
            &mut attr.twist_rad,
            -12.56..=12.56,
            0.05,
        );
        draw_hdr_rgba_fields(s, fmt_indexed_label("C", idx).as_str(), &mut attr.color);
    });
}

/// Draws `"UV1 Channel"` controls for independent secondary UV mapping, scale, scroll, and texture.
pub(crate) fn draw_uv1_section(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    line: &mut LineRenderer,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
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
        draw_asset_handle_slot(
            s,
            entity,
            "UV1 Texture",
            LineAssetSlot::Uv1Texture,
            &mut line.uv1.texture,
            action_bus,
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
