// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative [`ae_plugin_api::LineRenderer`] Inspector card assembly.
//!
//! Strictly adheres to Rule 1.6 (zero imperative `let` statements) and Rule 5.3 (flat `<= 16`
//! space helper decomposition). All mutations emit deferred undo/redo intents onto `action_bus`.

use ae_plugin_api::{
    EntityGuid, LineAlignment, LineCapStyle, LineCornerStyle, LineReflectionProbeMode,
    LineRenderMode, LineRenderer, LineSubdivision, LineTextureMode,
};
use irisui::core::StackString;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::editors::{draw_color_gradient_editor, draw_points_controls, draw_width_curve_editor};
use super::mapping;
use crate::ui::iris_bridge::icons::{ICON_FOLDER, ICON_LINE_RENDERER};
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section_with_bus;
use crate::ui::iris_bridge::inspector::components::scripting::draw_entity_guid_selector;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::line_renderer_types::{LineAssetSlot, LineRendererEditorState, LineUiAction};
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
    scope.add(
        NumericDrag::new("Shadow Bias", &mut line.shadow_bias)
            .range(0.0..=0.1)
            .speed(0.0005)
            .decimals(4)
            .label_width(crate::ui::iris_bridge::inspector::types::DEFAULT_INSPECTOR_LABEL_WIDTH)
            .box_width(fields::INSPECTOR_CONTROL_WIDTH),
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
        LineSubdivision::Adaptive {
            max_angle_deg,
            max_screen_error_px,
            max_depth,
        } => {
            fields::prop_f32(scope, "Max Angle", max_angle_deg, 0.5..=90.0, 0.5);
            fields::prop_f32(scope, "Max Err Px", max_screen_error_px, 0.0..=32.0, 0.1);
            draw_u8_field(scope, "Max Depth", max_depth, 1..=8);
        }
        LineSubdivision::None => {}
    }
}

pub(crate) fn draw_u8_field(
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

/// Renders a native pickable asset slot row bound onto an optional [`ae_plugin_api::AssetHandle`].
///
/// Clicking Pick emits [`LineUiAction::PickAssetSlot`] onto `action_bus`; clicking Clear resets
/// `slot` to `None`.
pub(crate) fn draw_asset_handle_slot(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    label: &str,
    slot_kind: LineAssetSlot,
    slot: &mut Option<ae_plugin_api::AssetHandle>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope
        .asset_slot_row(
            AssetSlotConfig::untagged(
                label,
                slot.map(fmt_asset_handle)
                    .as_ref()
                    .map_or("", StackString::as_str),
                "Select asset...",
            )
            .with_icon(ICON_FOLDER)
            .with_clearable(slot.is_some()),
        )
        .on_pick(|| {
            action_bus.emit(EngineUiAction::Line(LineUiAction::PickAssetSlot {
                entity,
                slot: slot_kind,
            }));
        })
        .on_clear(|| {
            *slot = None;
        });
}

/// Formats an [`ae_plugin_api::AssetHandle`] compactly for slot readouts.
pub(crate) fn fmt_asset_handle(h: ae_plugin_api::AssetHandle) -> StackString<32> {
    StackString::from_args(format_args!("Asset #{}", h.as_ffi_u32()))
}

fn draw_optional_entity_guid_selector(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    label: &str,
    slot: &mut Option<EntityGuid>,
) {
    draw_entity_guid_selector(
        scope,
        world,
        label,
        slot.unwrap_or(EntityGuid::NIL),
        |next| *slot = (next != EntityGuid::NIL).then_some(next),
    );
}

fn draw_texture_and_sorting(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    line: &mut LineRenderer,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_asset_handle_slot(
        scope,
        entity,
        "Texture",
        LineAssetSlot::Texture,
        &mut line.texture,
        action_bus,
    );
    draw_asset_handle_slot(
        scope,
        entity,
        "Shader",
        LineAssetSlot::CustomShader,
        &mut line.custom_shader,
        action_bus,
    );
    draw_optional_entity_guid_selector(scope, world, "Mat Source", &mut line.material_source);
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

fn draw_depth_and_mask_fields(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    line: &mut LineRenderer,
) {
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
    draw_probe_mode_combo(
        scope,
        line.reflection_probe_mode,
        &mut line.reflection_probe_mode,
    );
    draw_probe_guid_selector(scope, world, &mut line.reflection_probe_mode);
}

fn draw_probe_mode_combo(
    scope: &mut UiScope<'_>,
    previous: LineReflectionProbeMode,
    target: &mut LineReflectionProbeMode,
) {
    fields::prop_combobox(
        scope,
        "Probe Mode",
        mapping::probe_to_idx(&previous),
        &mapping::PROBE_LABELS,
        target,
        |idx| mapping::idx_to_probe_preserving(idx, previous),
    );
}

fn draw_probe_guid_selector(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    mode: &mut LineReflectionProbeMode,
) {
    match mode {
        LineReflectionProbeMode::Single(guid) => {
            draw_entity_guid_selector(scope, world, "Probe Entity", *guid, |next| {
                *guid = next;
            });
        }
        LineReflectionProbeMode::Off | LineReflectionProbeMode::BlendProbes => {}
    }
}

fn draw_viewport_edit_controls(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    ui_state: &mut LineRendererEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    fields::sub_foldout(scope, "line_viewport_edit", "Viewport Editing", true, |s| {
        s.row_with()
            .gap(4.0)
            .align_items(AlignItems::Center)
            .show(|row| draw_edit_mode_buttons(row, entity, ui_state, action_bus));
        s.row_with()
            .gap(6.0)
            .align_items(AlignItems::Center)
            .show(|row| draw_snap_buttons(row, entity, ui_state, action_bus));
        draw_simplify_controls(s, entity, ui_state, action_bus);
    });
}

fn draw_edit_mode_buttons(
    row: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    ui_state: &mut LineRendererEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_mode_btn(
        row,
        "Off",
        ui_state,
        ae_gizmos::LineEditMode::Off,
        entity,
        action_bus,
    );
    draw_mode_btn(
        row,
        "Select Pts",
        ui_state,
        ae_gizmos::LineEditMode::SelectPoints,
        entity,
        action_bus,
    );
    draw_mode_btn(
        row,
        "Append",
        ui_state,
        ae_gizmos::LineEditMode::ContinuousAppend,
        entity,
        action_bus,
    );
}

fn draw_mode_btn(
    row: &mut UiScope<'_>,
    label: &str,
    ui_state: &mut LineRendererEditorState,
    mode: ae_gizmos::LineEditMode,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    row.filter_pill_tagged(
        None,
        label,
        ui_state.edit_mode == mode,
        row.theme().accent,
        66.0,
        entity.to_bits().get() ^ (mode as u64).wrapping_mul(0x9E37_79B9) ^ 0x4C49_4E45_4D00,
    )
    .on_click(|| {
        ui_state.edit_mode = mode;
        action_bus.emit(EngineUiAction::Line(LineUiAction::SetEditMode {
            entity,
            mode,
        }));
    });
}

fn draw_snap_buttons(
    row: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    ui_state: &mut LineRendererEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    row.filter_pill_tagged(
        None,
        "Grid Snap",
        ui_state.snap_to_grid,
        row.theme().accent,
        74.0,
        entity.to_bits().get() ^ 0x4C49_4E45_534E_0001,
    )
    .on_click(|| {
        ui_state.snap_to_grid = !ui_state.snap_to_grid;
        action_bus.emit(EngineUiAction::Line(LineUiAction::SetSnapToGrid(
            ui_state.snap_to_grid,
        )));
    });
    row.filter_pill_tagged(
        None,
        "Surface",
        ui_state.snap_to_surface,
        row.theme().accent,
        64.0,
        entity.to_bits().get() ^ 0x4C49_4E45_534E_0002,
    )
    .on_click(|| {
        ui_state.snap_to_surface = !ui_state.snap_to_surface;
        action_bus.emit(EngineUiAction::Line(LineUiAction::SetSnapToSurface(
            ui_state.snap_to_surface,
        )));
    });
}

fn draw_simplify_controls(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    ui_state: &mut LineRendererEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope
        .prop_f32_styled(
            "Simplify Tol",
            &mut ui_state.simplify_tolerance,
            0.001..=10.0,
            0.01,
            Some(crate::ui::iris_bridge::inspector::DEFAULT_INSPECTOR_LABEL_WIDTH),
            Some(fields::INSPECTOR_CONTROL_WIDTH),
        )
        .on_change(|next| emit_simplify_preview_change(action_bus, entity, ui_state, next));
    scope
        .row_with()
        .gap(4.0)
        .align_items(AlignItems::Center)
        .show(|row| draw_simplify_buttons(row, entity, ui_state, action_bus));
}

fn emit_simplify_preview_change(
    action_bus: &mut ActionBus<EngineUiAction>,
    entity: ae_ecs::Entity,
    ui_state: &LineRendererEditorState,
    next: f32,
) {
    if ui_state.simplify_preview {
        action_bus.emit(EngineUiAction::Line(LineUiAction::SetSimplifyPreview {
            entity,
            tolerance: Some(next),
        }));
    }
}

fn draw_simplify_buttons(
    row: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    ui_state: &mut LineRendererEditorState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    row.filter_pill_tagged(
        None,
        "Preview",
        ui_state.simplify_preview,
        Color::rgba(0.95, 0.30, 0.25, 1.0),
        62.0,
        entity.to_bits().get() ^ 0x4C49_4E45_5349_0001,
    )
    .on_click(|| {
        ui_state.simplify_preview = !ui_state.simplify_preview;
        action_bus.emit(EngineUiAction::Line(LineUiAction::SetSimplifyPreview {
            entity,
            tolerance: ui_state
                .simplify_preview
                .then_some(ui_state.simplify_tolerance),
        }));
    });
    row.small_button("Apply##line_simp_apply").on_click(|| {
        ui_state.simplify_preview = false;
        action_bus.emit(EngineUiAction::Line(LineUiAction::ApplySimplify {
            entity,
            tolerance: ui_state.simplify_tolerance,
        }));
    });
    row.small_button("Del Pts##line_del_pts").on_click(|| {
        action_bus.emit(EngineUiAction::Line(LineUiAction::DeleteSelectedPoints(
            entity,
        )));
    });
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
        .show(|row| draw_bake_buttons(row, entity, action_bus));
}

fn draw_bake_buttons(
    row: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    row.button("Bake to Model##line_bake_model").on_click(|| {
        action_bus.emit(EngineUiAction::Line(LineUiAction::BakeToModel(entity)));
    });
    row.button("Bake Collider2D##line_bake_col2d").on_click(|| {
        action_bus.emit(EngineUiAction::Line(LineUiAction::BakeToCollider2D {
            entity,
            tolerance: DEFAULT_BAKE_COLLIDER_TOLERANCE,
        }));
    });
}

fn draw_line_renderer_body(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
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
    super::advanced::draw_cross_section_fields(card, line, &mut ui_state.profile_page);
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
    draw_points_controls(card, line, &mut ui_state.points_page);
    super::advanced::draw_twist_and_attrs_section(card, entity, line, ui_state);
    super::advanced::draw_uv1_section(card, entity, line, action_bus);
    fields::sub_foldout(card, "line_width_curve", "Width Curve", true, |s| {
        draw_width_curve_editor(s, entity, line, ui_state);
    });
    fields::sub_foldout(card, "line_color_grad", "Color Gradient", true, |s| {
        draw_color_gradient_editor(s, entity, line, ui_state);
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
        draw_texture_and_sorting(s, world, entity, line, action_bus);
    });
    fields::sub_foldout(card, "line_depth_mask", "Depth & Mask", false, |s| {
        draw_depth_and_mask_fields(s, world, line);
    });
    draw_viewport_edit_controls(card, entity, ui_state, action_bus);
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
            draw_line_renderer_body(card, world, entity, draft, ui_state, bus);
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
