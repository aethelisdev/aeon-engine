// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Resize, Group Bounding Box, Rotation & Pivot Handles
//!
//! Renders interactive perimeter resize handles ([`UiResizeHandle`]), a top rotation knob, a
//! directly draggable pivot crosshair handle, and a multi-selection group bounding-box gizmo with
//! magnetic smart snapping and atomic Undo/Redo commits.

use super::view::{
    MultiDragArgs, commit_active_drag, emit_multi_drag_update, serialize_ui_diff_pair,
    sibling_rects_excluding,
};
use crate::ui::iris_bridge::ui_designer::types::UiDragState;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiElement, UiRect, UiRenderTransform};
use ae_uidesign::{
    SnapGuideLine, UiPivotDragState, UiResizeDragState, UiResizeHandle, UiRotateDragState,
    apply_group_resize_delta, apply_resize_handle_delta, compute_group_bounds,
    compute_resize_smart_snap, compute_resized_rect, rotate_deg_delta, set_pivot_keep_rect,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::collections::BTreeSet;

const HANDLE_HALF_PX: f32 = 4.0;
const ROTATE_STEM_PX: f32 = 26.0;
const GROUP_MOVE_OFFSET_PX: f32 = 16.0;
const MIN_RESIZE_PX: [f32; 2] = [12.0, 12.0];
pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_GROUP_MOVE_HANDLE, UI_DESIGNER_TAG_PIVOT_HANDLE, UI_DESIGNER_TAG_ROTATE_HANDLE,
    make_resize_handle_tag,
};

/// Borrowed state needed to emit and commit transform-handle manipulations.
pub(super) struct TransformHandleCtx<'a> {
    pub world: &'a ae_ecs::World,
    pub active_canvas: Option<ae_ecs::Entity>,
    pub selected: &'a [ae_ecs::Entity],
    pub locked_entities: &'a BTreeSet<ae_ecs::Entity>,
    pub drag_state: &'a mut Option<UiDragState>,
    pub resize_drag: &'a mut Option<UiResizeDragState>,
    pub rotate_drag: &'a mut Option<UiRotateDragState>,
    pub pivot_drag: &'a mut Option<UiPivotDragState>,
    pub active_snap_guides: &'a mut Vec<SnapGuideLine>,
    pub snap_grid: Option<f32>,
    pub smart_snap_enabled: bool,
    pub smart_snap_threshold: f32,
    pub action_bus: &'a mut ActionBus<EngineUiAction>,
    pub notifier: &'a mut DeferredNotifier<PanelId>,
}

fn serialize_transform_diff(
    ent: ae_ecs::Entity,
    old_xf: UiRenderTransform,
    new_xf: UiRenderTransform,
) -> Option<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)> {
    (new_xf != old_xf).then(|| {
        (
            ent,
            "UiRenderTransform",
            postcard::to_stdvec(&old_xf).unwrap_or_default(),
            postcard::to_stdvec(&new_xf).unwrap_or_default(),
        )
    })
}

fn emit_single_diff_batch(
    bus: &mut ActionBus<EngineUiAction>,
    diff: (ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>),
) {
    bus.emit(EngineUiAction::CommitComponentModifyBatch(vec![diff]));
}

struct ResizeSnapArgs<'a> {
    world: &'a ae_ecs::World,
    snap_grid: Option<f32>,
    smart_snap_enabled: bool,
    smart_snap_threshold: f32,
    active_snap_guides: &'a mut Vec<SnapGuideLine>,
}

fn snapped_resize_delta(
    drag: &UiResizeDragState,
    handle: UiResizeHandle,
    total_delta: Point,
    snap: ResizeSnapArgs<'_>,
) -> [f32; 2] {
    snap.active_snap_guides.clear();
    if !snap.smart_snap_enabled {
        return [total_delta.x, total_delta.y];
    }
    apply_resize_snap(
        compute_resize_smart_snap(
            compute_resized_rect(
                drag.initial_group_rect,
                handle,
                [total_delta.x, total_delta.y],
                MIN_RESIZE_PX,
            ),
            handle,
            drag.parent_rect,
            &sibling_rects_excluding(
                snap.world,
                &drag.initial_elements,
                Size::new(drag.parent_rect.width(), drag.parent_rect.height()),
            ),
            snap.smart_snap_threshold,
            snap.snap_grid,
        ),
        total_delta,
        snap.active_snap_guides,
    )
}

fn apply_resize_snap(
    snap: ae_uidesign::SnapResult,
    total_delta: Point,
    active_snap_guides: &mut Vec<SnapGuideLine>,
) -> [f32; 2] {
    *active_snap_guides = snap.guides;
    [total_delta.x + snap.delta[0], total_delta.y + snap.delta[1]]
}

fn emit_resize_updates(
    drag: &UiResizeDragState,
    handle: UiResizeHandle,
    delta: [f32; 2],
    bus: &mut ActionBus<EngineUiAction>,
) {
    if drag.initial_elements.len() == 1 {
        drag.initial_elements.iter().for_each(|(ent, init)| {
            bus.emit(EngineUiAction::modify_component(
                *ent,
                "UiElement",
                &apply_resize_handle_delta(init, handle, delta, drag.parent_rect, MIN_RESIZE_PX),
            ))
        });
        return;
    }
    apply_group_resize_delta(
        drag.initial_group_rect,
        &drag.initial_elements,
        handle,
        delta,
        drag.parent_rect,
        MIN_RESIZE_PX,
    )
    .into_iter()
    .for_each(|(ent, next)| bus.emit(EngineUiAction::modify_component(ent, "UiElement", &next)));
}

fn apply_active_resize_drag(
    drag: &UiResizeDragState,
    handle: UiResizeHandle,
    total_delta: Point,
    ctx_world: &ae_ecs::World,
    ctx_snap: (Option<f32>, bool, f32),
    ctx_guides: &mut Vec<SnapGuideLine>,
    ctx_bus: &mut ActionBus<EngineUiAction>,
) {
    emit_resize_updates(
        drag,
        handle,
        snapped_resize_delta(
            drag,
            handle,
            total_delta,
            ResizeSnapArgs {
                world: ctx_world,
                snap_grid: ctx_snap.0,
                smart_snap_enabled: ctx_snap.1,
                smart_snap_threshold: ctx_snap.2,
                active_snap_guides: ctx_guides,
            },
        ),
        ctx_bus,
    );
}

fn handle_resize_drag(
    handle: UiResizeHandle,
    group_rect: UiRect,
    items: &[(ae_ecs::Entity, UiElement)],
    parent_rect: UiRect,
    total_delta: Point,
    ctx: &mut TransformHandleCtx<'_>,
) {
    if ctx
        .resize_drag
        .as_ref()
        .is_none_or(|d| !d.matches(handle, items))
    {
        *ctx.resize_drag = Some(UiResizeDragState {
            handle,
            initial_group_rect: group_rect,
            initial_elements: items.to_vec(),
            parent_rect,
        });
    }
    ctx.resize_drag.as_ref().into_iter().for_each(|drag| {
        apply_active_resize_drag(
            drag,
            handle,
            total_delta,
            ctx.world,
            (
                ctx.snap_grid,
                ctx.smart_snap_enabled,
                ctx.smart_snap_threshold,
            ),
            ctx.active_snap_guides,
            ctx.action_bus,
        )
    });
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

fn collect_resize_diff_batch(
    world: &ae_ecs::World,
    drag: UiResizeDragState,
) -> Vec<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)> {
    drag.initial_elements
        .into_iter()
        .filter_map(|(ent, old_el)| {
            world
                .get_copied::<UiElement>(ent)
                .ok()
                .and_then(|new_el| serialize_ui_diff_pair(ent, old_el, new_el))
        })
        .collect()
}

fn commit_resize_drag(ctx: &mut TransformHandleCtx<'_>) {
    ctx.active_snap_guides.clear();
    ctx.resize_drag
        .take()
        .into_iter()
        .inspect(|_| ctx.notifier.tag_redraw(PanelId::UiDesigner))
        .filter_map(|drag| {
            Some(collect_resize_diff_batch(ctx.world, drag)).filter(|b| !b.is_empty())
        })
        .for_each(|batch| {
            ctx.action_bus
                .emit(EngineUiAction::CommitComponentModifyBatch(batch))
        });
}

fn rotated_transform(
    init: UiRenderTransform,
    center: [f32; 2],
    start_angle_deg: f32,
    knob_base: [f32; 2],
    total_delta: Point,
    snap_deg: Option<f32>,
) -> UiRenderTransform {
    UiRenderTransform {
        rotation_deg: rotate_deg_delta(
            init.rotation_deg,
            ((knob_base[1] + total_delta.y) - center[1])
                .atan2((knob_base[0] + total_delta.x) - center[0])
                .to_degrees()
                - start_angle_deg,
            snap_deg,
        ),
        ..init
    }
}

fn handle_rotate_drag(
    ent: ae_ecs::Entity,
    rect: UiRect,
    total_delta: Point,
    shift_snap: bool,
    ctx: &mut TransformHandleCtx<'_>,
) {
    if ctx.rotate_drag.is_none_or(|d| d.entity != ent) {
        *ctx.rotate_drag = Some(UiRotateDragState {
            entity: ent,
            initial_transform: ctx
                .world
                .get_copied::<UiRenderTransform>(ent)
                .unwrap_or_default(),
            center: [
                0.5 * (rect.min_x + rect.max_x),
                0.5 * (rect.min_y + rect.max_y),
            ],
            start_angle_deg: -90.0,
        });
    }
    ctx.rotate_drag.iter().for_each(|drag| {
        ctx.action_bus.emit(EngineUiAction::modify_component(
            drag.entity,
            "UiRenderTransform",
            &rotated_transform(
                drag.initial_transform,
                drag.center,
                drag.start_angle_deg,
                [0.5 * (rect.min_x + rect.max_x), rect.min_y - ROTATE_STEM_PX],
                total_delta,
                shift_snap.then_some(15.0),
            ),
        ));
    });
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

fn commit_rotate_drag(ctx: &mut TransformHandleCtx<'_>) {
    ctx.rotate_drag.take().into_iter().for_each(|drag| {
        ctx.world
            .get_copied::<UiRenderTransform>(drag.entity)
            .ok()
            .and_then(|new_xf| {
                serialize_transform_diff(drag.entity, drag.initial_transform, new_xf)
            })
            .into_iter()
            .for_each(|diff| emit_single_diff_batch(ctx.action_bus, diff));
        ctx.notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_one_resize_handle(
    pz: &mut PanZoomScope<'_, '_>,
    group_rect: UiRect,
    items: &[(ae_ecs::Entity, UiElement)],
    parent_rect: UiRect,
    handle: UiResizeHandle,
    pos: [f32; 2],
    ctx: &mut TransformHandleCtx<'_>,
) {
    pz.draw_filled_rect_virtual(
        [
            pos[0] - HANDLE_HALF_PX,
            pos[1] - HANDLE_HALF_PX,
            pos[0] + HANDLE_HALF_PX,
            pos[1] + HANDLE_HALF_PX,
        ],
        Color::rgba(0.96, 0.98, 1.0, 0.96),
        Some(Color::rgba(0.16, 0.56, 0.98, 0.98)),
        1.25,
        1.0,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        "UiResizeHandle",
        make_resize_handle_tag(handle),
        [
            pos[0] - HANDLE_HALF_PX - 1.0,
            pos[1] - HANDLE_HALF_PX - 1.0,
            pos[0] + HANDLE_HALF_PX + 1.0,
            pos[1] + HANDLE_HALF_PX + 1.0,
        ],
        ctx.resize_drag
            .as_ref()
            .is_some_and(|d| d.matches(handle, items)),
    ))
    .on_drag_total_virtual(|d| handle_resize_drag(handle, group_rect, items, parent_rect, d, ctx))
    .on_drag_end(|| commit_resize_drag(ctx));
}

fn emit_rotate_handle(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    rect: UiRect,
    shift_snap: bool,
    ctx: &mut TransformHandleCtx<'_>,
) {
    pz.draw_line_virtual(
        [0.5 * (rect.min_x + rect.max_x), rect.min_y],
        [0.5 * (rect.min_x + rect.max_x), rect.min_y - ROTATE_STEM_PX],
        Color::rgba(0.28, 0.72, 1.0, 0.95),
        1.25,
    );
    pz.draw_filled_rect_virtual(
        [
            0.5 * (rect.min_x + rect.max_x) - HANDLE_HALF_PX,
            rect.min_y - ROTATE_STEM_PX - HANDLE_HALF_PX,
            0.5 * (rect.min_x + rect.max_x) + HANDLE_HALF_PX,
            rect.min_y - ROTATE_STEM_PX + HANDLE_HALF_PX,
        ],
        Color::rgba(0.28, 0.72, 1.0, 0.98),
        Some(Color::rgba(1.0, 1.0, 1.0, 0.92)),
        1.0,
        HANDLE_HALF_PX,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        "UiRotateHandle",
        UI_DESIGNER_TAG_ROTATE_HANDLE,
        [
            0.5 * (rect.min_x + rect.max_x) - HANDLE_HALF_PX - 2.0,
            rect.min_y - ROTATE_STEM_PX - HANDLE_HALF_PX - 2.0,
            0.5 * (rect.min_x + rect.max_x) + HANDLE_HALF_PX + 2.0,
            rect.min_y - ROTATE_STEM_PX + HANDLE_HALF_PX + 2.0,
        ],
        ctx.rotate_drag.is_some_and(|d| d.entity == ent),
    ))
    .on_drag_total_virtual(|d| handle_rotate_drag(ent, rect, d, shift_snap, ctx))
    .on_drag_end(|| commit_rotate_drag(ctx));
}

fn commit_pivot_drag(ctx: &mut TransformHandleCtx<'_>) {
    ctx.pivot_drag.take().into_iter().for_each(|drag| {
        ctx.world
            .get_copied::<UiElement>(drag.entity)
            .ok()
            .and_then(|new_el| serialize_ui_diff_pair(drag.entity, drag.initial_element, new_el))
            .into_iter()
            .for_each(|diff| emit_single_diff_batch(ctx.action_bus, diff));
        ctx.notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn snap_pivot_axis(val: f32, shift_snap: bool) -> f32 {
    if shift_snap {
        (val.clamp(0.0, 1.0) * 2.0).round() * 0.5
    } else {
        val.clamp(0.0, 1.0)
    }
}

fn updated_pivot_element(
    drag: &UiPivotDragState,
    total_delta: Point,
    shift_snap: bool,
) -> UiElement {
    set_pivot_keep_rect(
        &drag.initial_element,
        [
            snap_pivot_axis(
                drag.initial_element.pivot[0] + total_delta.x / drag.visual_rect.width().max(1.0),
                shift_snap,
            ),
            snap_pivot_axis(
                drag.initial_element.pivot[1] + total_delta.y / drag.visual_rect.height().max(1.0),
                shift_snap,
            ),
        ],
        drag.parent_rect,
    )
}

fn handle_pivot_drag(
    ent: ae_ecs::Entity,
    elem: UiElement,
    parent_rect: UiRect,
    visual_rect: UiRect,
    total_delta: Point,
    shift_snap: bool,
    ctx: &mut TransformHandleCtx<'_>,
) {
    if ctx.pivot_drag.is_none_or(|d| d.entity != ent) {
        *ctx.pivot_drag = Some(UiPivotDragState {
            entity: ent,
            initial_element: elem,
            parent_rect,
            visual_rect,
        });
    }
    ctx.pivot_drag.iter().for_each(|drag| {
        ctx.action_bus.emit(EngineUiAction::modify_component(
            drag.entity,
            "UiElement",
            &updated_pivot_element(drag, total_delta, shift_snap),
        ));
    });
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

fn pivot_screen_pos(elem: UiElement, rect: UiRect) -> [f32; 2] {
    [
        rect.min_x + rect.width() * elem.pivot[0].clamp(0.0, 1.0),
        rect.min_y + rect.height() * elem.pivot[1].clamp(0.0, 1.0),
    ]
}

fn emit_pivot_handle(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: UiElement,
    parent_rect: UiRect,
    rect: UiRect,
    shift_snap: bool,
    ctx: &mut TransformHandleCtx<'_>,
) {
    pz.draw_filled_rect_virtual(
        [
            pivot_screen_pos(elem, rect)[0] - HANDLE_HALF_PX,
            pivot_screen_pos(elem, rect)[1] - HANDLE_HALF_PX,
            pivot_screen_pos(elem, rect)[0] + HANDLE_HALF_PX,
            pivot_screen_pos(elem, rect)[1] + HANDLE_HALF_PX,
        ],
        Color::rgba(1.0, 0.78, 0.20, 0.96),
        Some(Color::rgba(0.10, 0.12, 0.16, 0.96)),
        1.25,
        HANDLE_HALF_PX,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        "UiPivotHandle",
        UI_DESIGNER_TAG_PIVOT_HANDLE,
        [
            pivot_screen_pos(elem, rect)[0] - HANDLE_HALF_PX - 2.0,
            pivot_screen_pos(elem, rect)[1] - HANDLE_HALF_PX - 2.0,
            pivot_screen_pos(elem, rect)[0] + HANDLE_HALF_PX + 2.0,
            pivot_screen_pos(elem, rect)[1] + HANDLE_HALF_PX + 2.0,
        ],
        ctx.pivot_drag.is_some_and(|d| d.entity == ent),
    ))
    .on_drag_total_virtual(|d| handle_pivot_drag(ent, elem, parent_rect, rect, d, shift_snap, ctx))
    .on_drag_end(|| commit_pivot_drag(ctx));
}

fn ensure_group_drag_started(
    primary: ae_ecs::Entity,
    elem: UiElement,
    parent_rect: UiRect,
    ctx: &mut TransformHandleCtx<'_>,
) {
    if ctx.drag_state.as_ref().is_none_or(|d| d.entity != primary) {
        *ctx.drag_state = ae_uidesign::capture_drag_start(
            ctx.world,
            primary,
            ctx.selected,
            ctx.locked_entities,
            elem.anchor_preset()
                .compute_origin(parent_rect.width(), parent_rect.height()),
        );
    }
}

fn handle_group_move_drag(
    items: &[(ae_ecs::Entity, UiElement)],
    parent_rect: UiRect,
    total_delta: Point,
    ctx: &mut TransformHandleCtx<'_>,
) {
    items
        .first()
        .copied()
        .into_iter()
        .for_each(|(p, el)| ensure_group_drag_started(p, el, parent_rect, ctx));
    emit_multi_drag_update(&mut MultiDragArgs {
        total_delta,
        virtual_size: Size::new(parent_rect.width(), parent_rect.height()),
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

fn emit_group_move_handle(
    pz: &mut PanZoomScope<'_, '_>,
    group_rect: UiRect,
    items: &[(ae_ecs::Entity, UiElement)],
    parent_rect: UiRect,
    ctx: &mut TransformHandleCtx<'_>,
) {
    pz.draw_filled_rect_virtual(
        [
            0.5 * (group_rect.min_x + group_rect.max_x) - 18.0,
            group_rect.min_y - GROUP_MOVE_OFFSET_PX - 6.0,
            0.5 * (group_rect.min_x + group_rect.max_x) + 18.0,
            group_rect.min_y - GROUP_MOVE_OFFSET_PX + 6.0,
        ],
        Color::rgba(0.16, 0.56, 0.98, 0.92),
        Some(Color::rgba(0.95, 0.98, 1.0, 0.92)),
        1.0,
        3.0,
    );
    pz.draggable_box(PanZoomBoxSpec::new(
        "UiGroupMoveHandle",
        UI_DESIGNER_TAG_GROUP_MOVE_HANDLE,
        [
            0.5 * (group_rect.min_x + group_rect.max_x) - 20.0,
            group_rect.min_y - GROUP_MOVE_OFFSET_PX - 8.0,
            0.5 * (group_rect.min_x + group_rect.max_x) + 20.0,
            group_rect.min_y - GROUP_MOVE_OFFSET_PX + 8.0,
        ],
        ctx.drag_state.is_some(),
    ))
    .on_drag_total_virtual(|d| handle_group_move_drag(items, parent_rect, d, ctx))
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

fn emit_handles_for_element(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: UiElement,
    parent_rect: UiRect,
    ctx: &mut TransformHandleCtx<'_>,
) {
    for (handle, pos) in UiResizeHandle::positions(elem.compute_rect_in_parent(parent_rect)) {
        emit_one_resize_handle(
            pz,
            elem.compute_rect_in_parent(parent_rect),
            &[(ent, elem)],
            parent_rect,
            handle,
            pos,
            ctx,
        );
    }
    emit_rotate_handle(
        pz,
        ent,
        elem.compute_rect_in_parent(parent_rect),
        pz.modifiers().shift,
        ctx,
    );
    emit_pivot_handle(
        pz,
        ent,
        elem,
        parent_rect,
        elem.compute_rect_in_parent(parent_rect),
        pz.modifiers().shift,
        ctx,
    );
}

fn emit_group_handles(
    pz: &mut PanZoomScope<'_, '_>,
    group_rect: UiRect,
    items: &[(ae_ecs::Entity, UiElement)],
    parent_rect: UiRect,
    ctx: &mut TransformHandleCtx<'_>,
) {
    pz.draw_filled_rect_virtual(
        [
            group_rect.min_x,
            group_rect.min_y,
            group_rect.max_x,
            group_rect.max_y,
        ],
        Color::rgba(0.16, 0.56, 0.98, 0.05),
        Some(Color::rgba(0.28, 0.72, 1.0, 0.92)),
        1.5,
        0.0,
    );
    emit_group_move_handle(pz, group_rect, items, parent_rect, ctx);
    for (handle, pos) in UiResizeHandle::positions(group_rect) {
        emit_one_resize_handle(pz, group_rect, items, parent_rect, handle, pos, ctx);
    }
    items.first().copied().into_iter().for_each(|(ent, elem)| {
        emit_rotate_handle(pz, ent, group_rect, pz.modifiers().shift, ctx);
        emit_pivot_handle(
            pz,
            ent,
            elem,
            parent_rect,
            group_rect,
            pz.modifiers().shift,
            ctx,
        );
    });
}

fn unlocked_selected_elements(
    world: &ae_ecs::World,
    active_canvas: Option<ae_ecs::Entity>,
    selected: &[ae_ecs::Entity],
    locked: &BTreeSet<ae_ecs::Entity>,
) -> Vec<(ae_ecs::Entity, UiElement)> {
    selected
        .iter()
        .copied()
        .filter(|ent| {
            !locked.contains(ent)
                && ae_uidesign::should_draw_in_designer_canvas(world, *ent, active_canvas)
        })
        .filter_map(|ent| world.get_copied::<UiElement>(ent).ok().map(|el| (ent, el)))
        .collect()
}

fn emit_single_element_handles(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: UiElement,
    parent_rect: UiRect,
    ctx: &mut TransformHandleCtx<'_>,
) {
    emit_handles_for_element(
        pz,
        ent,
        elem,
        ae_ui::UiLayoutResolver::resolve_parent_rect(
            ctx.world,
            ent,
            parent_rect.width(),
            parent_rect.height(),
        ),
        ctx,
    );
}

fn dispatch_selection_handles(
    pz: &mut PanZoomScope<'_, '_>,
    items: &[(ae_ecs::Entity, UiElement)],
    parent_rect: UiRect,
    ctx: &mut TransformHandleCtx<'_>,
) {
    if items.len() == 1 {
        items
            .first()
            .copied()
            .into_iter()
            .for_each(|(ent, elem)| emit_single_element_handles(pz, ent, elem, parent_rect, ctx));
        return;
    }
    compute_group_bounds(items, parent_rect)
        .into_iter()
        .for_each(|rect| emit_group_handles(pz, rect, items, parent_rect, ctx));
}

/// Emits transform handles for single unlocked selections (8-point resize, rotation, direct pivot)
/// or multi-selection group bounding-box gizmos (move grip + 8-point proportional resize).
pub(super) fn emit_selection_transform_handles(
    pz: &mut PanZoomScope<'_, '_>,
    virtual_size: Size,
    ctx: &mut TransformHandleCtx<'_>,
) {
    dispatch_selection_handles(
        pz,
        &unlocked_selected_elements(
            ctx.world,
            ctx.active_canvas,
            ctx.selected,
            ctx.locked_entities,
        ),
        UiRect::new(0.0, 0.0, virtual_size.width, virtual_size.height),
        ctx,
    );
}
