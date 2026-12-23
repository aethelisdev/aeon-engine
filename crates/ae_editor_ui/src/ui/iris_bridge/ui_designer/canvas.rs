// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Virtual Canvas (`PanZoomViewport`-Backed)
//!
//! Delegates letterbox aspect-fitting, zoom/pan navigation, coordinate transforms, grid drawing,
//! multi-selection drag boxes, lock guards, atomic Undo/Redo commits, and anchor pin guides cleanly
//! to [`irisui::prelude::UiScope::pan_zoom_viewport`] with zero `let` statements and flat helpers.

use super::canvas_guides::{
    draw_alt_measure_arrows, draw_canvas_rulers, draw_overdraw_heatmap_overlay,
    draw_smart_snap_guides,
};
use super::canvas_handles::{TransformHandleCtx, emit_selection_transform_handles};
use super::panes::{draw_hit_test_overlay, draw_safe_area_guides};
use super::types::{
    UI_DESIGNER_TAG_CANVAS_BOARD, UI_DESIGNER_TAG_LETTERBOX, UiDesignerState, UiDragState,
    encode_element_tag,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiAnchor, UiElement, UiRect, UiText};
use ae_ui::{UiDrawCommand, UiLayoutResolver, UiTextAlignment};
use ae_uidesign::{
    MockViewModelPreview, SnapGuideLine, UiBindingEditorState, UiBindingTarget, UiResizeDragState,
    UiRotateDragState, compute_smart_snap,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::collections::BTreeSet;

#[inline]
#[must_use]
const fn map_text_align(align: UiTextAlignment) -> TextAlign {
    match align {
        UiTextAlignment::Left => TextAlign::Left,
        UiTextAlignment::Center => TextAlign::Center,
        UiTextAlignment::Right => TextAlign::Right,
    }
}

#[inline]
#[must_use]
const fn anchor_label(anchor: UiAnchor) -> &'static str {
    match anchor {
        UiAnchor::TopLeft => "TopLeft",
        UiAnchor::TopCenter => "TopCenter",
        UiAnchor::TopRight => "TopRight",
        UiAnchor::CenterLeft => "CenterLeft",
        UiAnchor::Center => "Center",
        UiAnchor::CenterRight => "CenterRight",
        UiAnchor::BottomLeft => "BottomLeft",
        UiAnchor::BottomCenter => "BottomCenter",
        UiAnchor::BottomRight => "BottomRight",
    }
}

struct DragEmitCtx<'a> {
    world: &'a ae_ecs::World,
    selected: &'a [ae_ecs::Entity],
    drag_state: &'a mut Option<UiDragState>,
    resize_drag: &'a mut Option<UiResizeDragState>,
    rotate_drag: &'a mut Option<UiRotateDragState>,
    pivot_drag: &'a mut Option<ae_uidesign::UiPivotDragState>,
    active_snap_guides: &'a mut Vec<SnapGuideLine>,
    locked_entities: &'a BTreeSet<ae_ecs::Entity>,
    snap_grid: Option<f32>,
    smart_snap_enabled: bool,
    smart_snap_threshold: f32,
    show_rulers: bool,
    show_anchor_guides: bool,
    show_overdraw_heatmap: bool,
    sizing_mode_preview: ae_uidesign::UiSizingMode,
    pseudo_state_lock: ae_uidesign::UiPseudoStateLock,
    dpi_scale_curve: ae_uidesign::UiDpiScaleCurve,
    active_breakpoint: Option<ae_uidesign::UiBreakpointPreset>,
    show_safe_area_guides: bool,
    mock_vm: &'a MockViewModelPreview,
    binding_editor: &'a UiBindingEditorState,
    debugger: &'a ae_ui::UiDebuggerState,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    notifier: &'a mut DeferredNotifier<PanelId>,
}

fn sibling_rects_excluding(
    world: &ae_ecs::World,
    drag: &UiDragState,
    virtual_size: Size,
) -> Vec<UiRect> {
    world
        .query::<(ae_ecs::Entity, &UiElement)>()
        .iter()
        .filter(|(ent, elem)| elem.visible && !drag.initial_elements.iter().any(|(d, _)| d == ent))
        .map(|(_, elem)| elem.compute_rect(virtual_size.width, virtual_size.height))
        .collect()
}

fn shifted_element(elem: &UiElement, delta: Point, snap_grid: Option<f32>) -> UiElement {
    UiElement {
        anchored_position: [
            snap_scalar(elem.anchored_position[0] + delta.x, snap_grid),
            snap_scalar(elem.anchored_position[1] + delta.y, snap_grid),
        ],
        ..*elem
    }
}

fn shifted_by_raw(elem: &UiElement, delta: [f32; 2]) -> UiElement {
    UiElement {
        anchored_position: [
            elem.anchored_position[0] + delta[0],
            elem.anchored_position[1] + delta[1],
        ],
        ..*elem
    }
}

fn snap_drag_against_canvas(
    drag: &UiDragState,
    init: &UiElement,
    total_delta: Point,
    virtual_size: Size,
    ctx: &DragEmitCtx<'_>,
) -> ae_uidesign::SnapResult {
    compute_smart_snap(
        shifted_element(init, total_delta, None)
            .compute_rect(virtual_size.width, virtual_size.height),
        UiRect::new(0.0, 0.0, virtual_size.width, virtual_size.height),
        &sibling_rects_excluding(ctx.world, drag, virtual_size),
        ctx.smart_snap_threshold,
        ctx.snap_grid,
    )
}

fn emit_snapped_pair(
    bus: &mut ActionBus<EngineUiAction>,
    ent: ae_ecs::Entity,
    init_elem: &UiElement,
    delta: [f32; 2],
) {
    bus.emit(EngineUiAction::modify_component(
        ent,
        "UiElement",
        &shifted_by_raw(init_elem, delta),
    ));
}

fn compute_drag_snap(
    drag: &UiDragState,
    total_delta: Point,
    virtual_size: Size,
    ctx: &DragEmitCtx<'_>,
) -> Option<ae_uidesign::SnapResult> {
    drag.initial_elements
        .iter()
        .find(|(e, _)| *e == drag.entity)
        .map(|(_, init)| snap_drag_against_canvas(drag, init, total_delta, virtual_size, ctx))
}

fn emit_smart_snapped_drag(total_delta: Point, virtual_size: Size, ctx: &mut DragEmitCtx<'_>) {
    ctx.drag_state
        .as_ref()
        .and_then(|drag| compute_drag_snap(drag, total_delta, virtual_size, ctx))
        .into_iter()
        .for_each(|snap| {
            *ctx.active_snap_guides = snap.guides;
            emit_all_drag_deltas(
                ctx,
                [total_delta.x + snap.delta[0], total_delta.y + snap.delta[1]],
            );
        });
}

fn emit_all_drag_deltas(ctx: &mut DragEmitCtx<'_>, delta: [f32; 2]) {
    ctx.drag_state
        .iter()
        .flat_map(|drag| drag.initial_elements.iter())
        .for_each(|(ent, init_elem)| emit_snapped_pair(ctx.action_bus, *ent, init_elem, delta));
}

fn emit_grid_drag_pair(
    bus: &mut ActionBus<EngineUiAction>,
    ent: ae_ecs::Entity,
    init_elem: &UiElement,
    total_delta: Point,
    snap_grid: Option<f32>,
) {
    bus.emit(EngineUiAction::modify_component(
        ent,
        "UiElement",
        &shifted_element(init_elem, total_delta, snap_grid),
    ));
}

fn emit_multi_drag_update(total_delta: Point, virtual_size: Size, ctx: &mut DragEmitCtx<'_>) {
    if ctx.drag_state.is_none() {
        return;
    }
    if ctx.smart_snap_enabled {
        emit_smart_snapped_drag(total_delta, virtual_size, ctx);
    } else {
        ctx.active_snap_guides.clear();
        ctx.drag_state
            .iter()
            .flat_map(|drag| drag.initial_elements.iter())
            .for_each(|(e, init)| {
                emit_grid_drag_pair(ctx.action_bus, *e, init, total_delta, ctx.snap_grid)
            });
    }
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

pub(super) fn serialize_ui_diff_pair(
    ent: ae_ecs::Entity,
    old_elem: UiElement,
    new_elem: UiElement,
) -> Option<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)> {
    (new_elem != old_elem).then(|| {
        (
            ent,
            "UiElement",
            postcard::to_stdvec(&old_elem).unwrap_or_default(),
            postcard::to_stdvec(&new_elem).unwrap_or_default(),
        )
    })
}

fn serialize_ui_diff(
    world: &ae_ecs::World,
    ent: ae_ecs::Entity,
    old_elem: UiElement,
) -> Option<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)> {
    world
        .get_copied::<UiElement>(ent)
        .ok()
        .and_then(|new_elem| serialize_ui_diff_pair(ent, old_elem, new_elem))
}

fn collect_drag_batch(
    world: &ae_ecs::World,
    drag: UiDragState,
) -> Vec<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)> {
    drag.initial_elements
        .into_iter()
        .filter_map(|(ent, old_elem)| serialize_ui_diff(world, ent, old_elem))
        .collect()
}

fn commit_active_drag(ctx: &mut DragEmitCtx<'_>) {
    ctx.active_snap_guides.clear();
    ctx.drag_state.take().into_iter().for_each(|drag| {
        ctx.action_bus
            .emit(EngineUiAction::CommitComponentModifyBatch(
                collect_drag_batch(ctx.world, drag),
            ));
        ctx.notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn build_element_box_spec(
    elem: &UiElement,
    ent: ae_ecs::Entity,
    virtual_size: Size,
    is_selected: bool,
    show_anchor_guides: bool,
) -> PanZoomBoxSpec {
    PanZoomBoxSpec::new(
        "UiCanvasElement",
        encode_element_tag(ent),
        [
            elem.compute_rect(virtual_size.width, virtual_size.height)
                .min_x,
            elem.compute_rect(virtual_size.width, virtual_size.height)
                .min_y,
            elem.compute_rect(virtual_size.width, virtual_size.height)
                .max_x,
            elem.compute_rect(virtual_size.width, virtual_size.height)
                .max_y,
        ],
        is_selected,
    )
    .with_anchor_guide(
        is_selected && show_anchor_guides,
        Point::new(
            elem.anchor_preset()
                .compute_origin(virtual_size.width, virtual_size.height)[0],
            elem.anchor_preset()
                .compute_origin(virtual_size.width, virtual_size.height)[1],
        ),
        anchor_label(elem.anchor_preset()),
    )
}

#[must_use]
const fn border_color_if_visible(rgba: [f32; 4], width: f32) -> Option<Color> {
    if rgba[3] > 0.01 && width > 0.0 {
        Some(Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3]))
    } else {
        None
    }
}

fn binding_targets_entity(target: &UiBindingTarget, entity: ae_ecs::Entity) -> bool {
    matches!(target, UiBindingTarget::WidgetProperty { entity: t, .. } if *t == entity)
}

fn resolve_mock_bound_text<'a>(
    entity: ae_ecs::Entity,
    fallback: &'a str,
    mock_vm: &'a MockViewModelPreview,
    bindings: &UiBindingEditorState,
) -> &'a str {
    bindings
        .bindings
        .iter()
        .find(|b| b.enabled && binding_targets_entity(&b.target, entity))
        .and_then(|b| mock_vm.values.get(&b.source_path.to_string()))
        .map_or_else(|| mock_vm.resolve_text(fallback, fallback), String::as_str)
}

fn text_anchor_pos(rect: UiRect, alignment: UiTextAlignment) -> Point {
    match alignment {
        UiTextAlignment::Left => Point::new(rect.min_x, rect.min_y + rect.height() * 0.5),
        UiTextAlignment::Center => Point::new(
            rect.min_x + rect.width() * 0.5,
            rect.min_y + rect.height() * 0.5,
        ),
        UiTextAlignment::Right => Point::new(rect.max_x, rect.min_y + rect.height() * 0.5),
    }
}

fn emit_draw_command_with_mock(
    pz: &mut PanZoomScope<'_, '_>,
    cmd: &UiDrawCommand,
    mock_vm: &MockViewModelPreview,
) {
    match cmd {
        UiDrawCommand::Rect {
            rect,
            fill_color,
            border_color,
            border_width,
            border_radius,
            ..
        } => pz.draw_filled_rect_virtual(
            [rect.min_x, rect.min_y, rect.max_x, rect.max_y],
            Color::rgba(fill_color[0], fill_color[1], fill_color[2], fill_color[3]),
            border_color_if_visible(*border_color, *border_width),
            *border_width,
            *border_radius,
        ),
        UiDrawCommand::Text {
            pos,
            text,
            font_size,
            color,
            alignment,
            ..
        } => pz.draw_text_virtual(
            Point::new(pos[0], pos[1]),
            mock_vm.resolve_text(text.as_str(), text.as_str()),
            *font_size,
            Color::rgba(color[0], color[1], color[2], color[3]),
            map_text_align(*alignment),
        ),
        UiDrawCommand::Image { rect, tint, .. } => pz.draw_image_rect_virtual(
            [rect.min_x, rect.min_y, rect.max_x, rect.max_y],
            Color::rgba(tint[0], tint[1], tint[2], tint[3]),
        ),
    }
}

fn emit_single_mock_text(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: &UiElement,
    text: &UiText,
    ctx: &DragEmitCtx<'_>,
) {
    pz.draw_text_virtual(
        text_anchor_pos(
            elem.compute_rect(
                pz.transform().virtual_size.width,
                pz.transform().virtual_size.height,
            ),
            text.alignment,
        ),
        resolve_mock_bound_text(ent, text.text.as_str(), ctx.mock_vm, ctx.binding_editor),
        text.font_size,
        Color::rgba(text.color[0], text.color[1], text.color[2], text.color[3]),
        map_text_align(text.alignment),
    );
}

fn emit_standalone_mock_texts(pz: &mut PanZoomScope<'_, '_>, ctx: &DragEmitCtx<'_>) {
    for (ent, elem, text) in ctx
        .world
        .query::<(ae_ecs::Entity, &UiElement, &UiText)>()
        .iter()
    {
        if elem.visible {
            emit_single_mock_text(pz, ent, elem, text, ctx);
        }
    }
}

fn handle_element_click(ent: ae_ecs::Entity, multi_select: bool, ctx: &mut DragEmitCtx<'_>) {
    *ctx.drag_state = None;
    ctx.active_snap_guides.clear();
    ctx.action_bus.emit(if multi_select {
        EngineUiAction::ToggleSelectEntity(ent)
    } else {
        EngineUiAction::SelectEntity(Some(ent))
    });
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

fn handle_element_drag(
    ent: ae_ecs::Entity,
    elem: &UiElement,
    total_delta: Point,
    virtual_size: Size,
    ctx: &mut DragEmitCtx<'_>,
) {
    if ctx.locked_entities.contains(&ent) {
        return;
    }
    if ctx.drag_state.as_ref().is_none_or(|d| d.entity != ent) {
        *ctx.drag_state = ae_uidesign::capture_drag_start(
            ctx.world,
            ent,
            ctx.selected,
            ctx.locked_entities,
            elem.anchor_preset()
                .compute_origin(virtual_size.width, virtual_size.height),
        );
        if !ctx.selected.contains(&ent) {
            ctx.action_bus.emit(EngineUiAction::SelectEntity(Some(ent)));
        }
    }
    emit_multi_drag_update(total_delta, virtual_size, ctx);
}

fn emit_single_element_box(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: &UiElement,
    multi_select: bool,
    ctx: &mut DragEmitCtx<'_>,
) {
    pz.draggable_box(build_element_box_spec(
        elem,
        ent,
        pz.transform().virtual_size,
        ctx.selected.contains(&ent),
        ctx.show_anchor_guides,
    ))
    .on_click(|| handle_element_click(ent, multi_select, ctx))
    .on_drag_total_virtual(|d| handle_element_drag(ent, elem, d, pz.transform().virtual_size, ctx))
    .on_drag_end(|| commit_active_drag(ctx));
}

fn emit_canvas_draw_commands(pz: &mut PanZoomScope<'_, '_>, ctx: &DragEmitCtx<'_>) {
    if ctx.mock_vm.enabled {
        for cmd in UiLayoutResolver::resolve_non_text_entity_draw_commands(
            ctx.world,
            pz.transform().virtual_size.width,
            pz.transform().virtual_size.height,
            pz.pointer_virtual_pos().map(|p| [p.x, p.y]),
        )
        .iter()
        {
            emit_draw_command_with_mock(pz, cmd, ctx.mock_vm);
        }
        emit_standalone_mock_texts(pz, ctx);
        return;
    }
    for cmd in UiLayoutResolver::resolve_draw_commands(
        ctx.world,
        pz.transform().virtual_size.width,
        pz.transform().virtual_size.height,
        pz.pointer_virtual_pos().map(|p| [p.x, p.y]),
        false,
    )
    .iter()
    {
        emit_draw_command_with_mock(pz, cmd, ctx.mock_vm);
    }
}

fn pseudo_lock_tint(lock: ae_uidesign::UiPseudoStateLock) -> Option<(Color, Color)> {
    match lock {
        ae_uidesign::UiPseudoStateLock::None => None,
        ae_uidesign::UiPseudoStateLock::Hover => Some((
            Color::rgba(0.28, 0.72, 1.0, 0.14),
            Color::rgba(0.28, 0.72, 1.0, 0.90),
        )),
        ae_uidesign::UiPseudoStateLock::Pressed => Some((
            Color::rgba(0.18, 0.45, 0.95, 0.24),
            Color::rgba(0.95, 0.72, 0.22, 0.95),
        )),
        ae_uidesign::UiPseudoStateLock::Focused => Some((
            Color::rgba(0.25, 0.92, 0.65, 0.10),
            Color::rgba(0.25, 0.92, 0.65, 0.95),
        )),
        ae_uidesign::UiPseudoStateLock::Disabled => Some((
            Color::rgba(0.08, 0.09, 0.12, 0.45),
            Color::rgba(0.55, 0.58, 0.64, 0.70),
        )),
    }
}

fn element_virtual_bounds(elem: UiElement, virtual_size: Size) -> [f32; 4] {
    [
        elem.compute_rect(virtual_size.width, virtual_size.height)
            .min_x,
        elem.compute_rect(virtual_size.width, virtual_size.height)
            .min_y,
        elem.compute_rect(virtual_size.width, virtual_size.height)
            .max_x,
        elem.compute_rect(virtual_size.width, virtual_size.height)
            .max_y,
    ]
}

fn preview_hug_width(
    elem: UiElement,
    ent: ae_ecs::Entity,
    world: &ae_ecs::World,
    virtual_size: Size,
) -> f32 {
    world.get_cloned::<UiText>(ent).ok().map_or(
        element_virtual_bounds(elem, virtual_size)[2]
            - element_virtual_bounds(elem, virtual_size)[0],
        |t| super::panes::audit::measure_ui_text_width(&t.text, t.font_size) + 16.0,
    )
}

fn preview_sizing_bounds(
    elem: UiElement,
    ent: ae_ecs::Entity,
    world: &ae_ecs::World,
    virtual_size: Size,
    mode: ae_uidesign::UiSizingMode,
) -> [f32; 4] {
    [
        element_virtual_bounds(elem, virtual_size)[0],
        element_virtual_bounds(elem, virtual_size)[1],
        element_virtual_bounds(elem, virtual_size)[0]
            + ae_uidesign::resolve_axis_extent(
                mode,
                preview_hug_width(elem, ent, world, virtual_size),
                virtual_size.width,
            ),
        element_virtual_bounds(elem, virtual_size)[3],
    ]
}

fn draw_pseudo_lock_overlay(
    pz: &mut PanZoomScope<'_, '_>,
    bounds: [f32; 4],
    lock: ae_uidesign::UiPseudoStateLock,
) {
    pseudo_lock_tint(lock)
        .into_iter()
        .for_each(|(fill, border)| {
            pz.draw_filled_rect_virtual(bounds, fill, Some(border), 1.5, 2.0)
        });
}

fn dpi_readout_text(scale: f32) -> StackString<32> {
    StackString::<32>::from_args(format_args!("DPI {scale:.2}x"))
}

fn eval_dpi_scale(curve: &ae_uidesign::UiDpiScaleCurve, pz: &PanZoomScope<'_, '_>) -> f32 {
    curve.evaluate(pz.transform().virtual_size.width)
}

fn emit_productivity_preview_overlays(pz: &mut PanZoomScope<'_, '_>, ctx: &DragEmitCtx<'_>) {
    ctx.selected
        .first()
        .copied()
        .and_then(|ent| {
            ctx.world
                .get_copied::<UiElement>(ent)
                .ok()
                .map(|e| (ent, e))
        })
        .into_iter()
        .for_each(|(ent, elem)| emit_selected_preview_decorations(pz, ent, elem, ctx));
    if (eval_dpi_scale(&ctx.dpi_scale_curve, pz) - 1.0).abs() > 0.01 {
        pz.draw_text_virtual(
            Point::new(10.0, 14.0),
            dpi_readout_text(eval_dpi_scale(&ctx.dpi_scale_curve, pz)).as_str(),
            11.0,
            Color::rgba(0.64, 0.80, 0.98, 0.95),
            TextAlign::Left,
        );
    }
}

fn emit_selected_preview_decorations(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: UiElement,
    ctx: &DragEmitCtx<'_>,
) {
    if !matches!(ctx.sizing_mode_preview, ae_uidesign::UiSizingMode::Fixed(_)) {
        pz.draw_filled_rect_virtual(
            preview_sizing_bounds(
                elem,
                ent,
                ctx.world,
                pz.transform().virtual_size,
                ctx.sizing_mode_preview,
            ),
            Color::rgba(0.95, 0.72, 0.20, 0.06),
            Some(Color::rgba(0.95, 0.72, 0.20, 0.85)),
            1.25,
            2.0,
        );
    }
    draw_pseudo_lock_overlay(
        pz,
        element_virtual_bounds(elem, pz.transform().virtual_size),
        ctx.pseudo_state_lock,
    );
}

fn emit_canvas_body(pz: &mut PanZoomScope<'_, '_>, ctx: &mut DragEmitCtx<'_>) {
    emit_canvas_draw_commands(pz, ctx);
    emit_canvas_elements(pz, pz.modifiers().ctrl || pz.modifiers().shift, ctx);
    emit_selection_transform_handles(
        pz,
        pz.transform().virtual_size,
        &mut TransformHandleCtx {
            world: ctx.world,
            selected: ctx.selected,
            locked_entities: ctx.locked_entities,
            resize_drag: ctx.resize_drag,
            rotate_drag: ctx.rotate_drag,
            pivot_drag: ctx.pivot_drag,
            action_bus: ctx.action_bus,
            notifier: ctx.notifier,
        },
    );
    emit_productivity_preview_overlays(pz, ctx);
    draw_smart_snap_guides(pz, ctx.active_snap_guides);
    draw_alt_measure_arrows(pz, ctx.world, ctx.selected, pz.transform().virtual_size);
    draw_canvas_rulers(
        pz,
        pz.transform().virtual_size,
        pz.transform().zoom,
        ctx.show_rulers,
    );
    draw_safe_area_guides(pz, ctx.active_breakpoint, ctx.show_safe_area_guides);
    draw_overdraw_heatmap_overlay(
        pz,
        ctx.world,
        pz.transform().virtual_size,
        ctx.show_overdraw_heatmap,
    );
    draw_hit_test_overlay(pz, ctx.debugger);
}

fn emit_canvas_elements(
    pz: &mut PanZoomScope<'_, '_>,
    multi_select: bool,
    ctx: &mut DragEmitCtx<'_>,
) {
    for (ent, elem) in ctx.world.query::<(ae_ecs::Entity, &UiElement)>().iter() {
        if elem.visible {
            emit_single_element_box(pz, ent, elem, multi_select, ctx);
        }
    }
}

fn canvas_virtual_size(resolution: [f32; 2]) -> Size {
    Size::new(resolution[0], resolution[1])
}

struct ViewportViewRef<'a> {
    resolution: [f32; 2],
    zoom: &'a mut f32,
    pan_offset: &'a mut [f32; 2],
    show_grid: bool,
}

fn render_canvas_viewport(
    scope: &mut UiScope<'_>,
    view: ViewportViewRef<'_>,
    mut ctx: DragEmitCtx<'_>,
) -> PanZoomTransform {
    scope
        .pan_zoom_viewport(
            PanZoomSpec::new(
                UI_DESIGNER_TAG_LETTERBOX,
                UI_DESIGNER_TAG_CANVAS_BOARD,
                canvas_virtual_size(view.resolution),
                view.zoom,
                view.pan_offset,
            )
            .with_names("UiDesignerLetterbox", "UiDesignerCanvasSurface")
            .grid(view.show_grid, 64.0),
            |pz| emit_canvas_body(pz, &mut ctx),
        )
        .on_view_changed(|| ctx.notifier.tag_redraw(PanelId::UiDesigner))
        .on_background_click(|| {
            *ctx.drag_state = None;
            ctx.active_snap_guides.clear();
            ctx.action_bus.emit(EngineUiAction::SelectEntity(None));
            ctx.notifier.tag_redraw(PanelId::UiDesigner);
        })
        .transform
}

/// Builds the [`PanZoomViewport`](irisui::prelude::UiScope::pan_zoom_viewport)-backed virtual
/// canvas surface, element hierarchy projection, and multi-selection drag/undo handlers.
pub fn build_designer_canvas(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    debugger: &ae_ui::UiDebuggerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) -> PanZoomTransform {
    render_canvas_viewport(
        scope,
        ViewportViewRef {
            resolution: state.canvas_resolution(),
            zoom: &mut state.zoom,
            pan_offset: &mut state.pan_offset,
            show_grid: state.show_grid,
        },
        DragEmitCtx {
            world,
            selected,
            drag_state: &mut state.drag_state,
            resize_drag: &mut state.resize_drag,
            rotate_drag: &mut state.rotate_drag,
            pivot_drag: &mut state.pivot_drag,
            active_snap_guides: &mut state.active_snap_guides,
            locked_entities: &state.locked_entities,
            snap_grid: state.snap_grid,
            smart_snap_enabled: state.smart_snap_enabled,
            smart_snap_threshold: state.smart_snap_threshold,
            show_rulers: state.show_rulers,
            show_anchor_guides: state.show_anchor_guides,
            show_overdraw_heatmap: state.show_overdraw_heatmap,
            sizing_mode_preview: state.sizing_mode_preview,
            pseudo_state_lock: state.pseudo_state_lock,
            dpi_scale_curve: state.dpi_scale_curve.clone(),
            active_breakpoint: state.active_breakpoint,
            show_safe_area_guides: state.show_safe_area_guides,
            mock_vm: &state.mock_vm,
            binding_editor: &state.binding_editor,
            debugger,
            action_bus,
            notifier,
        },
    )
}
