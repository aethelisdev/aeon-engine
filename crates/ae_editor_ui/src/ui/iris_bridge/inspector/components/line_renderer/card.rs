// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative [`ae_plugin_api::LineRenderer`] Inspector card assembly.
//!
//! Strictly adheres to Rule 1.6 (zero imperative `let` statements) and Rule 5.3 (flat `<= 16`
//! space helper decomposition). All mutations emit deferred undo/redo intents onto `action_bus`.

use ae_plugin_api::{
    LineAlignment, LineCapStyle, LineCornerStyle, LineRenderMode, LineRenderer, LineSubdivision,
    LineTextureMode,
};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::editors::{draw_color_gradient_editor, draw_points_controls, draw_width_curve_editor};
use super::mapping;
use crate::ui::iris_bridge::icons::ICON_LINE_RENDERER;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section_with_bus;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::line_renderer_types::{LineRendererEditorState, LineUiAction};
use crate::ui::types::EngineUiAction;

const DEFAULT_BAKE_COLLIDER_TOLERANCE: f32 = 0.05;

fn draw_alignment_fields(scope: &mut UiScope<'_>, alignment: &mut LineAlignment) {
    fields::prop_combobox(
        scope,
        "Alignment",
        mapping::alignment_to_idx(alignment),
        &mapping::ALIGNMENT_LABELS,
        alignment,
        mapping::idx_to_alignment,
    );
    match alignment {
        LineAlignment::FixedNormal(n) => {
            fields::prop_vec3(scope, "Normal", n, 0.02, Some([0.0, 1.0, 0.0]));
        }
        LineAlignment::ParallelTransport { initial_normal } => {
            fields::prop_vec3(
                scope,
                "Init Normal",
                initial_normal,
                0.02,
                Some([0.0, 1.0, 0.0]),
            );
        }
        LineAlignment::View | LineAlignment::TransformZ => {}
    }
}

fn draw_render_mode_fields(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    fields::prop_combobox(
        scope,
        "Render Mode",
        mapping::render_mode_to_idx(&line.render_mode),
        &mapping::RENDER_MODE_LABELS,
        &mut line.render_mode,
        mapping::idx_to_render_mode,
    );
    match &mut line.render_mode {
        LineRenderMode::Cutout { alpha_cutoff } => {
            fields::prop_f32(scope, "Alpha Cutoff", alpha_cutoff, 0.0..=1.0, 0.01);
        }
        LineRenderMode::Opaque
        | LineRenderMode::Alpha
        | LineRenderMode::Premultiplied
        | LineRenderMode::Additive => {}
    }
    fields::prop_combobox(
        scope,
        "Lighting",
        mapping::lighting_to_idx(line.lighting_mode),
        &mapping::LIGHTING_MODE_LABELS,
        &mut line.lighting_mode,
        mapping::idx_to_lighting,
    );
    fields::prop_combobox(
        scope,
        "Shadow Mode",
        mapping::shadow_to_idx(line.shadow_mode),
        &mapping::SHADOW_MODE_LABELS,
        &mut line.shadow_mode,
        mapping::idx_to_shadow,
    );
    fields::prop_f32(
        scope,
        "Shadow Bias",
        &mut line.shadow_bias,
        0.0..=0.1,
        0.0005,
    );
    fields::prop_bool(scope, "Recv Shadows", &mut line.receive_shadows);
}

fn draw_corner_cap_subdivision(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    fields::prop_combobox(
        scope,
        "Corner Style",
        mapping::corner_to_idx(&line.corner_style),
        &mapping::CORNER_STYLE_LABELS,
        &mut line.corner_style,
        mapping::idx_to_corner,
    );
    draw_corner_params(scope, &mut line.corner_style);
    fields::prop_combobox(
        scope,
        "Cap Style",
        mapping::cap_to_idx(&line.cap_style),
        &mapping::CAP_STYLE_LABELS,
        &mut line.cap_style,
        mapping::idx_to_cap,
    );
    draw_cap_params(scope, &mut line.cap_style);
    fields::prop_combobox(
        scope,
        "Subdivision",
        mapping::subdivision_to_idx(&line.subdivision),
        &mapping::SUBDIVISION_LABELS,
        &mut line.subdivision,
        mapping::idx_to_subdivision,
    );
    draw_subdivision_params(scope, &mut line.subdivision);
}

fn draw_corner_params(scope: &mut UiScope<'_>, corner: &mut LineCornerStyle) {
    match corner {
        LineCornerStyle::Miter { limit } => {
            fields::prop_f32(scope, "Miter Limit", limit, 1.0..=16.0, 0.1);
        }
        LineCornerStyle::Round { segments } => {
            draw_u8_field(scope, "Corner Segs", segments, 1..=16);
        }
        LineCornerStyle::Bevel => {}
    }
}

fn draw_cap_params(scope: &mut UiScope<'_>, cap: &mut LineCapStyle) {
    match cap {
        LineCapStyle::Round { segments } => {
            draw_u8_field(scope, "Cap Segs", segments, 1..=16);
        }
        LineCapStyle::Flat | LineCapStyle::Square => {}
    }
}

fn draw_subdivision_params(scope: &mut UiScope<'_>, sub: &mut LineSubdivision) {
    match sub {
        LineSubdivision::CatmullRom {
            subdivisions_per_segment,
            alpha,
        } => {
            draw_u8_field(scope, "Subdiv/Seg", subdivisions_per_segment, 1..=32);
            fields::prop_f32(scope, "Spline Alpha", alpha, 0.0..=1.0, 0.02);
        }
        LineSubdivision::None => {}
    }
}

fn draw_u8_field(
    scope: &mut UiScope<'_>,
    label: &str,
    val: &mut u8,
    range: std::ops::RangeInclusive<i32>,
) {
    scope.edit_snapshot(
        &(*val as i32),
        |s, draft| fields::prop_i32(s, label, draft, range),
        |_, next| *val = next.clamp(0, u8::MAX as i32) as u8,
    );
}

fn draw_texture_and_sorting(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    fields::prop_bool(scope, "Tex Premul", &mut line.texture_is_premultiplied);
    fields::prop_vec2(
        scope,
        "Tex Scale",
        &mut line.texture_scale,
        ["U", "V"],
        0.05,
    );
    fields::prop_combobox(
        scope,
        "Tex Mode",
        mapping::texture_mode_to_idx(&line.texture_mode),
        &mapping::TEXTURE_MODE_LABELS,
        &mut line.texture_mode,
        mapping::idx_to_texture_mode,
    );
    draw_texture_mode_params(scope, &mut line.texture_mode);
    fields::prop_vec2(scope, "UV Scroll", &mut line.uv_scroll, ["U", "V"], 0.02);
    fields::prop_i32(
        scope,
        "Sorting Layer",
        &mut line.sorting_layer,
        -10_000..=10_000,
    );
    fields::prop_i32(
        scope,
        "Order in Layer",
        &mut line.order_in_layer,
        -10_000..=10_000,
    );
}

fn draw_texture_mode_params(scope: &mut UiScope<'_>, mode: &mut LineTextureMode) {
    match mode {
        LineTextureMode::Tile { units_per_repeat } => {
            fields::prop_f32(scope, "Units/Repeat", units_per_repeat, 0.01..=100.0, 0.05);
        }
        LineTextureMode::RepeatPerSegment { repeats } => {
            fields::prop_f32(scope, "Repeats", repeats, 0.01..=100.0, 0.05);
        }
        LineTextureMode::Stretch | LineTextureMode::DistributePerSegment => {}
    }
}

fn draw_depth_and_mask_fields(scope: &mut UiScope<'_>, line: &mut LineRenderer) {
    fields::prop_f32(
        scope,
        "Edge Soft Px",
        &mut line.edge_softness_px,
        0.25..=4.0,
        0.05,
    );
    fields::prop_bool(scope, "Depth Test", &mut line.depth_test);
    fields::prop_f32(
        scope,
        "Depth Fade",
        &mut line.depth_fade_distance,
        0.0..=10.0,
        0.05,
    );
    fields::prop_f32(
        scope,
        "Sort Fudge",
        &mut line.sorting_fudge,
        -100.0..=100.0,
        0.1,
    );
    fields::prop_combobox(
        scope,
        "Mask Mode",
        mapping::mask_to_idx(line.mask_interaction),
        &mapping::MASK_LABELS,
        &mut line.mask_interaction,
        mapping::idx_to_mask,
    );
    fields::prop_combobox(
        scope,
        "Probe Mode",
        mapping::probe_to_idx(&line.reflection_probe_mode),
        &mapping::PROBE_LABELS,
        &mut line.reflection_probe_mode,
        mapping::idx_to_probe,
    );
}

fn draw_bake_actions(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope
        .row_with()
        .gap(6.0)
        .align_items(AlignItems::Center)
        .show(|row| {
            row.button("Bake to Model##line_bake_model").on_click(|| {
                action_bus.emit(EngineUiAction::Line(LineUiAction::BakeToModel(entity)));
            });
            row.button("Bake Collider2D##line_bake_col2d").on_click(|| {
                action_bus.emit(EngineUiAction::Line(LineUiAction::BakeToCollider2D {
                    entity,
                    tolerance: DEFAULT_BAKE_COLLIDER_TOLERANCE,
                }));
            });
        });
}

fn draw_line_renderer_body(
    card: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    line: &mut LineRenderer,
    ui_state: &mut LineRendererEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    fields::prop_bool(card, "Enabled", &mut line.enabled);
    fields::prop_combobox(
        card,
        "Space",
        mapping::space_to_idx(line.space),
        &mapping::SPACE_LABELS,
        &mut line.space,
        mapping::idx_to_space,
    );
    fields::prop_bool_pair(
        card,
        "Flags",
        "ScaleW",
        &mut line.scale_width_with_transform,
        "Loop",
        &mut line.closed_loop,
    );
    draw_alignment_fields(card, &mut line.alignment);
    fields::prop_combobox(
        card,
        "Width Mode",
        mapping::width_mode_to_idx(line.width_mode),
        &mapping::WIDTH_MODE_LABELS,
        &mut line.width_mode,
        mapping::idx_to_width_mode,
    );
    fields::prop_f32(
        card,
        "Width Mult",
        &mut line.width_multiplier,
        0.0..=50.0,
        0.02,
    );
    fields::prop_f32(
        card,
        "Min Width Px",
        &mut line.min_screen_width_px,
        0.0..=8.0,
        0.05,
    );
    fields::prop_f32(
        card,
        "Emissive",
        &mut line.emissive_intensity,
        0.0..=20.0,
        0.05,
    );
    draw_points_controls(card, line);
    fields::sub_foldout(card, "line_width_curve", "Width Curve", true, |s| {
        draw_width_curve_editor(s, line, ui_state);
    });
    fields::sub_foldout(card, "line_color_grad", "Color Gradient", true, |s| {
        draw_color_gradient_editor(s, line, ui_state);
    });
    fields::sub_foldout(
        card,
        "line_render_shadow",
        "Rendering & Shadows",
        false,
        |s| {
            draw_render_mode_fields(s, line);
        },
    );
    fields::sub_foldout(card, "line_joins", "Joins & Subdivision", false, |s| {
        draw_corner_cap_subdivision(s, line);
    });
    fields::sub_foldout(card, "line_tex_sort", "Texture & Sorting", false, |s| {
        draw_texture_and_sorting(s, line);
    });
    fields::sub_foldout(card, "line_depth_mask", "Depth & Mask", false, |s| {
        draw_depth_and_mask_fields(s, line);
    });
    draw_bake_actions(card, entity, action_bus);
}

/// Renders the declarative [`LineRenderer`] component card using persistent editor interaction
/// state stored in [`crate::ui::iris_bridge::inspector::state::InspectorPanelState`].
pub fn draw_line_renderer_card_with_state(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    ui_state: &mut LineRendererEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section_with_bus::<LineRenderer>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "LineRendererCard",
            "LineRenderer",
            "Line Renderer",
            "",
            Color::rgba(0.32, 0.84, 0.96, 1.0),
        )
        .atlas_icon(ICON_LINE_RENDERER),
        action_bus,
        |card, bus, draft| {
            draw_line_renderer_body(card, entity, draft, ui_state, bus);
        },
    );
}

/// Registry-compatible entrypoint rendering [`LineRenderer`] with transient default widget state.
pub fn draw_line_renderer_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_line_renderer_card_with_state(
        scope,
        world,
        entity,
        &mut LineRendererEditorState::default(),
        action_bus,
    );
}
