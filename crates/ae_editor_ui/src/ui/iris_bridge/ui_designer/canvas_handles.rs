// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer 8-Point Resize, Rotation & Pivot Handles
//!
//! Renders interactive perimeter resize handles ([`UiResizeHandle`]), a top rotation knob, and a
//! visual-rect-preserving pivot handle around the primary unlocked selected element, committing
//! atomic Undo/Redo diffs via [`EngineUiAction::CommitComponentModifyBatch`] on drag release.
//!
//! Architectural boundary note: `ae_gizmos::Gizmo2D` / `Gizmo2DRenderer` operates in world-space
//! camera meters for the scene viewport, whereas UI Designer handles operate directly in virtual
//! logical canvas pixels inside [`PanZoomViewport`] without a scene camera projection.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::canvas::serialize_ui_diff_pair;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiElement, UiRect, UiRenderTransform};
use ae_uidesign::{
    UiPivotDragState, UiResizeDragState, UiResizeHandle, UiRotateDragState,
    apply_resize_handle_delta, rotate_deg_delta, set_pivot_keep_rect,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::collections::BTreeSet;

const HANDLE_HALF_PX: f32 = 4.0;
const ROTATE_STEM_PX: f32 = 26.0;
const MIN_RESIZE_PX: [f32; 2] = [12.0, 12.0];
const UI_DESIGNER_TAG_RESIZE_BASE: UiTag = UiTag::from_str("ui_designer.resize_handle");
/// Semantic tag identifying the selected element's rotation handle knob.
pub const UI_DESIGNER_TAG_ROTATE_HANDLE: u64 = UiTag::from_str("ui_designer.rotate_handle").raw();
/// Semantic tag identifying the selected element's draggable pivot crosshair handle.
pub const UI_DESIGNER_TAG_PIVOT_HANDLE: u64 = UiTag::from_str("ui_designer.pivot_handle").raw();

/// Builds the stable semantic tag identifying one of the eight perimeter resize handles.
#[inline]
#[must_use]
pub const fn make_resize_handle_tag(handle: UiResizeHandle) -> u64 {
    UI_DESIGNER_TAG_RESIZE_BASE.indexed(handle as u64).raw()
}

/// Borrowed state needed to emit and commit transform-handle manipulations.
pub(super) struct TransformHandleCtx<'a> {
    pub world: &'a ae_ecs::World,
    pub selected: &'a [ae_ecs::Entity],
    pub locked_entities: &'a BTreeSet<ae_ecs::Entity>,
    pub resize_drag: &'a mut Option<UiResizeDragState>,
    pub rotate_drag: &'a mut Option<UiRotateDragState>,
    pub pivot_drag: &'a mut Option<UiPivotDragState>,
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

fn handle_resize_drag(
    ent: ae_ecs::Entity,
    handle: UiResizeHandle,
    elem: UiElement,
    parent_rect: UiRect,
    total_delta: Point,
    ctx: &mut TransformHandleCtx<'_>,
) {
    if ctx
        .resize_drag
        .is_none_or(|d| d.entity != ent || d.handle != handle)
    {
        *ctx.resize_drag = Some(UiResizeDragState {
            entity: ent,
            handle,
            initial_element: elem,
            parent_rect,
        });
    }
    ctx.resize_drag.iter().for_each(|drag| {
        ctx.action_bus.emit(EngineUiAction::modify_component(
            drag.entity,
            "UiElement",
            &apply_resize_handle_delta(
                &drag.initial_element,
                handle,
                [total_delta.x, total_delta.y],
                drag.parent_rect,
                MIN_RESIZE_PX,
            ),
        ));
    });
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

fn emit_single_diff_batch(
    bus: &mut ActionBus<EngineUiAction>,
    diff: (ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>),
) {
    bus.emit(EngineUiAction::CommitComponentModifyBatch(vec![diff]));
}

fn commit_resize_drag(ctx: &mut TransformHandleCtx<'_>) {
    ctx.resize_drag.take().into_iter().for_each(|drag| {
        ctx.world
            .get_copied::<UiElement>(drag.entity)
            .ok()
            .and_then(|new_el| serialize_ui_diff_pair(drag.entity, drag.initial_element, new_el))
            .into_iter()
            .for_each(|diff| emit_single_diff_batch(ctx.action_bus, diff));
        ctx.notifier.tag_redraw(PanelId::UiDesigner);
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
    ent: ae_ecs::Entity,
    elem: UiElement,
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
            .is_some_and(|d| d.entity == ent && d.handle == handle),
    ))
    .on_drag_total_virtual(|d| handle_resize_drag(ent, handle, elem, parent_rect, d, ctx))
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
    if ctx.pivot_drag.is_none() && !pz.modifiers().alt {
        return;
    }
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

fn emit_handles_for_element(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: UiElement,
    parent_rect: UiRect,
    ctx: &mut TransformHandleCtx<'_>,
) {
    for (handle, pos) in UiResizeHandle::positions(elem.compute_rect_in_parent(parent_rect)) {
        emit_one_resize_handle(pz, ent, elem, parent_rect, handle, pos, ctx);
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

/// Emits 8-point perimeter resize handles and a top rotation handle when exactly one unlocked
/// entity with a [`UiElement`] is selected.
pub(super) fn emit_selection_transform_handles(
    pz: &mut PanZoomScope<'_, '_>,
    virtual_size: Size,
    ctx: &mut TransformHandleCtx<'_>,
) {
    if ctx.selected.len() != 1 {
        return;
    }
    ctx.selected
        .first()
        .copied()
        .filter(|ent| !ctx.locked_entities.contains(ent))
        .and_then(|ent| {
            ctx.world
                .get_copied::<UiElement>(ent)
                .ok()
                .map(|el| (ent, el))
        })
        .into_iter()
        .for_each(|(ent, elem)| {
            emit_handles_for_element(
                pz,
                ent,
                elem,
                UiRect::new(0.0, 0.0, virtual_size.width, virtual_size.height),
                ctx,
            );
        });
}
