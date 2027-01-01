// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Virtual Canvas (`PanZoomViewport`-Backed)
//!
//! Delegates letterbox aspect-fitting, zoom/pan navigation, coordinate transforms, grid drawing,
//! multi-selection drag boxes, lock guards, atomic Undo/Redo commits, and anchor pin guides cleanly
//! to [`irisui::prelude::UiScope::pan_zoom_viewport`].

use super::super::panes::{draw_hit_test_overlay, draw_safe_area_guides};
use super::super::types::{
    UI_DESIGNER_TAG_CANVAS_BOARD, UI_DESIGNER_TAG_LETTERBOX, UiDesignerState, UiDragState,
    encode_element_tag,
};
use super::guides::{
    draw_alt_measure_arrows, draw_canvas_rulers, draw_overdraw_heatmap_overlay,
    draw_smart_snap_guides,
};
use super::handles::{TransformHandleCtx, emit_selection_transform_handles};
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
use std::collections::{BTreeMap, BTreeSet};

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
    outliner_search: &'a str,
    snap_grid: Option<f32>,
    smart_snap_enabled: bool,
    smart_snap_threshold: f32,
    show_rulers: bool,
    show_anchor_guides: bool,
    show_overdraw_heatmap: bool,
    sizing_mode_preview: ae_uidesign::UiSizingMode,
    pseudo_state_lock: ae_uidesign::UiPseudoStateLock,
    dpi_scale_curve: &'a ae_uidesign::UiDpiScaleCurve,
    preview_theme: &'a ae_ui::reactive::style::UiThemeAsset,
    preview_stylesheet: &'a ae_ui::reactive::style::UiStyleSheetAsset,
    active_breakpoint: Option<ae_uidesign::UiBreakpointPreset>,
    show_safe_area_guides: bool,
    mock_vm: &'a MockViewModelPreview,
    binding_editor: &'a UiBindingEditorState,
    template_catalog: &'a ae_uidesign::UiTemplateCatalogState,
    show_audit_pane: bool,
    flow_prototype: &'a ae_uidesign::UiFlowPrototypeState,
    image_texture_ids: &'a BTreeMap<u64, u64>,
    debugger: &'a ae_ui::UiDebuggerState,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    notifier: &'a mut DeferredNotifier<PanelId>,
}

pub(super) fn sibling_rects_excluding(
    world: &ae_ecs::World,
    excluded: &[(ae_ecs::Entity, UiElement)],
    virtual_size: Size,
) -> Vec<UiRect> {
    world
        .query::<(ae_ecs::Entity, &UiElement)>()
        .iter()
        .filter(|(ent, elem)| elem.visible && !excluded.iter().any(|(d, _)| d == ent))
        .map(|(ent, elem)| {
            UiLayoutResolver::resolve_element_rect(
                world,
                ent,
                elem,
                virtual_size.width,
                virtual_size.height,
            )
        })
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

pub(super) struct MultiDragArgs<'a> {
    pub total_delta: Point,
    pub virtual_size: Size,
    pub drag_state: &'a mut Option<UiDragState>,
    pub active_snap_guides: &'a mut Vec<SnapGuideLine>,
    pub world: &'a ae_ecs::World,
    pub snap_grid: Option<f32>,
    pub smart_snap_enabled: bool,
    pub smart_snap_threshold: f32,
    pub action_bus: &'a mut ActionBus<EngineUiAction>,
    pub notifier: &'a mut DeferredNotifier<PanelId>,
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

fn shift_rect(rect: UiRect, delta: Point) -> UiRect {
    UiRect::new(
        rect.min_x + delta.x,
        rect.min_y + delta.y,
        rect.max_x + delta.x,
        rect.max_y + delta.y,
    )
}

fn compute_drag_snap(
    drag: &UiDragState,
    total_delta: Point,
    virtual_size: Size,
    world: &ae_ecs::World,
    smart_snap_threshold: f32,
    snap_grid: Option<f32>,
) -> Option<ae_uidesign::SnapResult> {
    ae_uidesign::compute_group_bounds(
        &drag.initial_elements,
        UiRect::new(0.0, 0.0, virtual_size.width, virtual_size.height),
    )
    .map(|union| {
        compute_smart_snap(
            shift_rect(union, total_delta),
            UiRect::new(0.0, 0.0, virtual_size.width, virtual_size.height),
            &sibling_rects_excluding(world, &drag.initial_elements, virtual_size),
            smart_snap_threshold,
            snap_grid,
        )
    })
}

fn emit_all_drag_deltas(
    drag_state: &Option<UiDragState>,
    bus: &mut ActionBus<EngineUiAction>,
    delta: [f32; 2],
) {
    drag_state
        .iter()
        .flat_map(|drag| drag.initial_elements.iter())
        .for_each(|(ent, init_elem)| emit_snapped_pair(bus, *ent, init_elem, delta));
}

fn apply_drag_snap_result(snap: ae_uidesign::SnapResult, args: &mut MultiDragArgs<'_>) {
    *args.active_snap_guides = snap.guides;
    emit_all_drag_deltas(
        args.drag_state,
        args.action_bus,
        [
            args.total_delta.x + snap.delta[0],
            args.total_delta.y + snap.delta[1],
        ],
    );
}

fn emit_smart_snapped_drag(args: &mut MultiDragArgs<'_>) {
    args.drag_state
        .as_ref()
        .and_then(|drag| {
            compute_drag_snap(
                drag,
                args.total_delta,
                args.virtual_size,
                args.world,
                args.smart_snap_threshold,
                args.snap_grid,
            )
        })
        .into_iter()
        .for_each(|snap| apply_drag_snap_result(snap, args));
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

pub(super) fn emit_multi_drag_update(args: &mut MultiDragArgs<'_>) {
    if args.drag_state.is_none() {
        return;
    }
    if args.smart_snap_enabled {
        emit_smart_snapped_drag(args);
    } else {
        args.active_snap_guides.clear();
        args.drag_state
            .iter()
            .flat_map(|drag| drag.initial_elements.iter())
            .for_each(|(e, init)| {
                emit_grid_drag_pair(args.action_bus, *e, init, args.total_delta, args.snap_grid)
            });
    }
    args.notifier.tag_redraw(PanelId::UiDesigner);
}

pub(in crate::ui::iris_bridge::ui_designer) fn serialize_ui_diff_pair(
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

pub(super) fn commit_active_drag(
    drag_state: &mut Option<UiDragState>,
    active_snap_guides: &mut Vec<SnapGuideLine>,
    world: &ae_ecs::World,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    active_snap_guides.clear();
    drag_state
        .take()
        .into_iter()
        .inspect(|_| notifier.tag_redraw(PanelId::UiDesigner))
        .filter_map(|drag| Some(collect_drag_batch(world, drag)).filter(|b| !b.is_empty()))
        .for_each(|batch| {
            action_bus.emit(EngineUiAction::CommitComponentModifyBatch(batch));
        });
}

fn build_element_box_spec(
    world: &ae_ecs::World,
    elem: &UiElement,
    ent: ae_ecs::Entity,
    virtual_size: Size,
    is_selected: bool,
    show_anchor_guides: bool,
) -> PanZoomBoxSpec {
    build_element_box_spec_for_rect(
        elem,
        ent,
        UiLayoutResolver::resolve_element_rect(
            world,
            ent,
            elem,
            virtual_size.width,
            virtual_size.height,
        ),
        UiLayoutResolver::resolve_parent_rect(world, ent, virtual_size.width, virtual_size.height),
        is_selected,
        show_anchor_guides,
    )
}

fn anchor_origin_point(elem: &UiElement, parent_rect: UiRect) -> Point {
    Point::new(
        parent_rect.min_x
            + elem
                .anchor_preset()
                .compute_origin(parent_rect.width(), parent_rect.height())[0],
        parent_rect.min_y
            + elem
                .anchor_preset()
                .compute_origin(parent_rect.width(), parent_rect.height())[1],
    )
}

fn build_element_box_spec_for_rect(
    elem: &UiElement,
    ent: ae_ecs::Entity,
    rect: UiRect,
    parent_rect: UiRect,
    is_selected: bool,
    show_anchor_guides: bool,
) -> PanZoomBoxSpec {
    PanZoomBoxSpec::new(
        "UiCanvasElement",
        encode_element_tag(ent),
        [rect.min_x, rect.min_y, rect.max_x, rect.max_y],
        is_selected,
    )
    .with_anchor_guide(
        is_selected && show_anchor_guides,
        anchor_origin_point(elem, parent_rect),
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

fn eval_binding_preview(
    b: &ae_uidesign::UiBinding,
    mock_vm: &MockViewModelPreview,
    fallback: &str,
) -> String {
    mock_vm.resolve_binding_text(
        &b.view_model,
        &b.source_path.to_string(),
        &b.converters,
        fallback,
    )
}

fn resolve_mock_bound_text(
    entity: ae_ecs::Entity,
    fallback: &str,
    mock_vm: &MockViewModelPreview,
    bindings: &UiBindingEditorState,
) -> String {
    bindings
        .bindings
        .iter()
        .find(|b| b.enabled && binding_targets_entity(&b.target, entity))
        .map_or_else(
            || mock_vm.resolve_text(fallback, fallback).to_string(),
            |b| eval_binding_preview(b, mock_vm, fallback),
        )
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
    image_texture_ids: &BTreeMap<u64, u64>,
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
        UiDrawCommand::Image {
            rect,
            sprite_id,
            tint,
            ..
        } => match (
            sprite_id,
            sprite_id.and_then(|id| image_texture_ids.get(&id).copied()),
        ) {
            (_, Some(tex_id)) => pz.draw_external_texture_rect_virtual(
                [rect.min_x, rect.min_y, rect.max_x, rect.max_y],
                irisui::core::ExternalTextureId(tex_id),
                Color::rgba(tint[0], tint[1], tint[2], tint[3]),
            ),
            (None, None) => pz.draw_image_rect_virtual(
                [rect.min_x, rect.min_y, rect.max_x, rect.max_y],
                Color::rgba(tint[0], tint[1], tint[2], tint[3]),
            ),
            (Some(_), None) => {}
        },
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
            UiLayoutResolver::resolve_element_rect(
                ctx.world,
                ent,
                elem,
                pz.transform().virtual_size.width,
                pz.transform().virtual_size.height,
            ),
            text.alignment,
        ),
        resolve_mock_bound_text(ent, text.text.as_str(), ctx.mock_vm, ctx.binding_editor).as_str(),
        text.font_size,
        Color::rgba(text.color[0], text.color[1], text.color[2], text.color[3]),
        map_text_align(text.alignment),
    );
}

fn emit_standalone_mock_texts(
    pz: &mut PanZoomScope<'_, '_>,
    active_canvas: Option<ae_ecs::Entity>,
    ctx: &DragEmitCtx<'_>,
) {
    for (ent, elem, text) in ctx
        .world
        .query::<(ae_ecs::Entity, &UiElement, &UiText)>()
        .iter()
    {
        if ae_uidesign::should_draw_in_designer_canvas(ctx.world, ent, active_canvas) {
            emit_single_mock_text(pz, ent, elem, text, ctx);
        }
    }
}

fn handle_element_click(
    ent: ae_ecs::Entity,
    ctrl_held: bool,
    shift_held: bool,
    ctx: &mut DragEmitCtx<'_>,
) {
    *ctx.drag_state = None;
    ctx.active_snap_guides.clear();
    ctx.action_bus.emit(if shift_held {
        EngineUiAction::SelectEntityRange {
            ordered: ae_uidesign::collect_ui_outliner_rows_filtered(
                ctx.world,
                ctx.outliner_search,
                ctx.locked_entities,
            )
            .into_iter()
            .map(|r| r.entity)
            .collect(),
            target: ent,
        }
    } else if ctrl_held {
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
    emit_multi_drag_update(&mut MultiDragArgs {
        total_delta,
        virtual_size,
        drag_state: ctx.drag_state,
        active_snap_guides: ctx.active_snap_guides,
        world: ctx.world,
        snap_grid: ctx.snap_grid,
        smart_snap_enabled: ctx.smart_snap_enabled,
        smart_snap_threshold: ctx.smart_snap_threshold,
        action_bus: ctx.action_bus,
        notifier: ctx.notifier,
    });
}

fn emit_single_element_box(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: &UiElement,
    ctrl_held: bool,
    shift_held: bool,
    ctx: &mut DragEmitCtx<'_>,
) {
    pz.draggable_box(build_element_box_spec(
        ctx.world,
        elem,
        ent,
        pz.transform().virtual_size,
        ctx.selected.contains(&ent),
        ctx.show_anchor_guides,
    ))
    .on_click(|| handle_element_click(ent, ctrl_held, shift_held, ctx))
    .on_drag_total_virtual(|d| handle_element_drag(ent, elem, d, pz.transform().virtual_size, ctx))
    .on_drag_end(|| {
        commit_active_drag(
            ctx.drag_state,
            ctx.active_snap_guides,
            ctx.world,
            ctx.action_bus,
            ctx.notifier,
        )
    });
}

fn emit_canvas_draw_commands(
    pz: &mut PanZoomScope<'_, '_>,
    active_canvas: Option<ae_ecs::Entity>,
    ctx: &DragEmitCtx<'_>,
) {
    if ctx.mock_vm.enabled {
        for cmd in UiLayoutResolver::resolve_draw_commands_filtered(
            ctx.world,
            pz.transform().virtual_size.width,
            pz.transform().virtual_size.height,
            pz.pointer_virtual_pos().map(|p| [p.x, p.y]),
            false,
            |ent| ae_uidesign::should_draw_in_designer_canvas(ctx.world, ent, active_canvas),
        )
        .iter()
        {
            emit_draw_command_with_mock(pz, cmd, ctx.mock_vm, ctx.image_texture_ids);
        }
        emit_standalone_mock_texts(pz, active_canvas, ctx);
        return;
    }
    for cmd in UiLayoutResolver::resolve_draw_commands_filtered(
        ctx.world,
        pz.transform().virtual_size.width,
        pz.transform().virtual_size.height,
        pz.pointer_virtual_pos().map(|p| [p.x, p.y]),
        true,
        |ent| ae_uidesign::should_draw_in_designer_canvas(ctx.world, ent, active_canvas),
    )
    .iter()
    {
        emit_draw_command_with_mock(pz, cmd, ctx.mock_vm, ctx.image_texture_ids);
    }
}

fn emit_canvas_body(pz: &mut PanZoomScope<'_, '_>, ctx: &mut DragEmitCtx<'_>) {
    emit_canvas_draw_commands(
        pz,
        ae_uidesign::default_designer_canvas(ctx.world, ctx.selected),
        ctx,
    );
    emit_canvas_elements(
        pz,
        pz.modifiers().ctrl,
        pz.modifiers().shift,
        ae_uidesign::default_designer_canvas(ctx.world, ctx.selected),
        ctx,
    );
    emit_selection_transform_handles(
        pz,
        pz.transform().virtual_size,
        &mut TransformHandleCtx {
            world: ctx.world,
            active_canvas: ae_uidesign::default_designer_canvas(ctx.world, ctx.selected),
            selected: ctx.selected,
            locked_entities: ctx.locked_entities,
            drag_state: ctx.drag_state,
            resize_drag: ctx.resize_drag,
            rotate_drag: ctx.rotate_drag,
            pivot_drag: ctx.pivot_drag,
            active_snap_guides: ctx.active_snap_guides,
            snap_grid: ctx.snap_grid,
            smart_snap_enabled: ctx.smart_snap_enabled,
            smart_snap_threshold: ctx.smart_snap_threshold,
            action_bus: ctx.action_bus,
            notifier: ctx.notifier,
        },
    );
    super::previews::emit_productivity_preview_overlays(
        pz,
        &super::previews::CanvasPreviewCtx {
            world: ctx.world,
            selected: ctx.selected,
            sizing_mode_preview: ctx.sizing_mode_preview,
            pseudo_state_lock: ctx.pseudo_state_lock,
            dpi_scale_curve: ctx.dpi_scale_curve,
            theme: ctx.preview_theme,
            stylesheet: ctx.preview_stylesheet,
            template_catalog: ctx.template_catalog,
            show_template_badge: ctx.show_audit_pane,
            flow_prototype: ctx.flow_prototype,
        },
    );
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
    ctrl_held: bool,
    shift_held: bool,
    active_canvas: Option<ae_ecs::Entity>,
    ctx: &mut DragEmitCtx<'_>,
) {
    for (ent, elem) in ae_uidesign::collect_designer_canvas_elements(ctx.world, active_canvas) {
        emit_single_element_box(pz, ent, &elem, ctrl_held, shift_held, ctx);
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
            outliner_search: &state.outliner_search,
            snap_grid: state.snap_grid,
            smart_snap_enabled: state.smart_snap_enabled,
            smart_snap_threshold: state.smart_snap_threshold,
            show_rulers: state.show_rulers,
            show_anchor_guides: state.show_anchor_guides,
            show_overdraw_heatmap: state.show_overdraw_heatmap,
            sizing_mode_preview: state.sizing_mode_preview,
            pseudo_state_lock: state.pseudo_state_lock,
            dpi_scale_curve: &state.dpi_scale_curve,
            preview_theme: &state.theme_loc_editor.theme,
            preview_stylesheet: &state.theme_loc_editor.stylesheet,
            active_breakpoint: state.active_breakpoint,
            show_safe_area_guides: state.show_safe_area_guides,
            mock_vm: &state.mock_vm,
            binding_editor: &state.binding_editor,
            template_catalog: &state.template_catalog,
            show_audit_pane: state.show_audit_pane,
            flow_prototype: &state.flow_prototype,
            image_texture_ids: &state.image_texture_ids,
            debugger,
            action_bus,
            notifier,
        },
    )
}
