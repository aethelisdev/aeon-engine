// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Visual 9-Slice Border Editor Pane
//!
//! Displays a zoomed texture preview for the selected [`UiImage`] with 4 draggable border lines
//! (`Left`, `Top`, `Right`, `Bottom`) clamping inside texture bounds and committing atomic
//! [`EngineUiAction::commit_component_modify`] Undo/Redo diffs on drag release.
//!
//! Strictly pure declarative: zero `let`, zero `if let`, zero `while let`, and `<= 16`-space nesting.

use super::types::UiDesignerState;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiImage, UiRect, UiSliceMode};
use ae_uidesign::{
    NineSliceDragState, NineSliceEdge, apply_nine_slice_edge_drag, clamp_nine_slice_border,
    nine_slice_line_positions,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const NINE_SLICE_EDITOR_WIDTH: f32 = 220.0;
const NINE_SLICE_TAG_PANEL: u64 = UiTag::from_str("ui_designer.nine_slice.panel").raw();
const NINE_SLICE_TAG_LETTERBOX: u64 = UiTag::from_str("ui_designer.nine_slice.letterbox").raw();
const NINE_SLICE_TAG_BOARD: u64 = UiTag::from_str("ui_designer.nine_slice.board").raw();
const NINE_SLICE_TAG_EDGE_BASE: UiTag = UiTag::from_str("ui_designer.nine_slice.edge");
const NINE_SLICE_TAG_RESET: u64 = UiTag::from_str("ui_designer.nine_slice.reset").raw();
/// External texture slot reserved for the live 9-slice sprite preview image.
pub const NINE_SLICE_PREVIEW_TEXTURE_ID: u64 = 9_100;

/// Stable semantic tag identifying one of the four draggable 9-slice border handles.
#[inline]
#[must_use]
pub const fn make_nine_slice_edge_tag(edge: NineSliceEdge) -> u64 {
    NINE_SLICE_TAG_EDGE_BASE.indexed(edge as u64).raw()
}

struct NineSliceEmitCtx<'a> {
    entity: ae_ecs::Entity,
    current_image: UiImage,
    texture_size: [f32; 2],
    texture_id: Option<u64>,
    drag_state: &'a mut Option<NineSliceDragState>,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    notifier: &'a mut DeferredNotifier<PanelId>,
}

struct NineSliceViewRef<'a> {
    zoom: &'a mut f32,
    pan: &'a mut [f32; 2],
    texture_size: [f32; 2],
}

#[must_use]
fn panel_style() -> Style {
    Style::new()
        .width(NINE_SLICE_EDITOR_WIDTH)
        .flex_shrink(0.0)
        .flex_col()
        .gap(6.0)
        .padding_insets(Insets::new(8.0, 8.0, 8.0, 8.0))
        .background(Color::rgba(0.072, 0.078, 0.098, 0.98))
        .border(1.0, Color::rgba(0.18, 0.21, 0.28, 0.85))
}

fn edge_handle_box(edge: NineSliceEdge, start: [f32; 2], end: [f32; 2]) -> [f32; 4] {
    match edge {
        NineSliceEdge::Left | NineSliceEdge::Right => {
            [start[0] - 3.0, start[1], end[0] + 3.0, end[1]]
        }
        NineSliceEdge::Top | NineSliceEdge::Bottom => {
            [start[0], start[1] - 3.0, end[0], end[1] + 3.0]
        }
    }
}

fn edge_drag_delta(edge: NineSliceEdge, total_delta: Point) -> f32 {
    match edge {
        NineSliceEdge::Left | NineSliceEdge::Right => total_delta.x,
        NineSliceEdge::Top | NineSliceEdge::Bottom => total_delta.y,
    }
}

fn handle_edge_drag(edge: NineSliceEdge, total_delta: Point, ctx: &mut NineSliceEmitCtx<'_>) {
    if ctx
        .drag_state
        .is_none_or(|d| d.entity != ctx.entity || d.edge != edge)
    {
        *ctx.drag_state = Some(NineSliceDragState {
            entity: ctx.entity,
            edge,
            initial_image: ctx.current_image,
            texture_size: ctx.texture_size,
        });
    }
    ctx.drag_state.iter().for_each(|drag| {
        ctx.action_bus.emit(EngineUiAction::modify_component(
            drag.entity,
            "UiImage",
            &apply_nine_slice_edge_drag(
                &drag.initial_image,
                edge,
                edge_drag_delta(edge, total_delta),
                drag.texture_size,
            ),
        ));
    });
    ctx.notifier.tag_redraw(PanelId::UiDesigner);
}

fn commit_edge_drag(ctx: &mut NineSliceEmitCtx<'_>) {
    ctx.drag_state.take().into_iter().for_each(|drag| {
        ctx.action_bus.emit(EngineUiAction::commit_component_modify(
            drag.entity,
            "UiImage",
            &drag.initial_image,
            &ctx.current_image,
        ));
        ctx.notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_border_line(
    pz: &mut PanZoomScope<'_, '_>,
    edge: NineSliceEdge,
    start: [f32; 2],
    end: [f32; 2],
    ctx: &mut NineSliceEmitCtx<'_>,
) {
    pz.draw_line_virtual(start, end, Color::rgba(0.25, 0.90, 0.65, 0.95), 1.5);
    pz.draggable_box(PanZoomBoxSpec::new(
        "NineSliceEdgeHandle",
        make_nine_slice_edge_tag(edge),
        edge_handle_box(edge, start, end),
        ctx.drag_state
            .is_some_and(|d| d.entity == ctx.entity && d.edge == edge),
    ))
    .on_drag_total_virtual(|d| handle_edge_drag(edge, d, ctx))
    .on_drag_end(|| commit_edge_drag(ctx));
}

fn emit_preview_contents(pz: &mut PanZoomScope<'_, '_>, ctx: &mut NineSliceEmitCtx<'_>) {
    match ctx.texture_id {
        Some(tex_id) => pz.draw_external_texture_rect_virtual(
            [0.0, 0.0, ctx.texture_size[0], ctx.texture_size[1]],
            ExternalTextureId(tex_id),
            Color::WHITE,
        ),
        None => pz.draw_image_rect_virtual(
            [0.0, 0.0, ctx.texture_size[0], ctx.texture_size[1]],
            Color::rgba(0.26, 0.30, 0.38, 0.92),
        ),
    }
    for (edge, start, end) in nine_slice_line_positions(
        UiRect::new(0.0, 0.0, ctx.texture_size[0], ctx.texture_size[1]),
        ctx.current_image.slice_border,
        ctx.texture_size,
    ) {
        emit_border_line(pz, edge, start, end, ctx);
    }
}

fn emit_border_readout(panel: &mut UiScope<'_>, border: [f32; 4]) {
    panel.label_styled_passive(
        "NineSliceReadout",
        StackString::<48>::from_args(format_args!(
            "L:{:.0} T:{:.0} R:{:.0} B:{:.0}",
            border[0], border[1], border[2], border[3]
        ))
        .as_str(),
        11.0,
        Color::rgba(0.76, 0.82, 0.92, 0.95),
        TextAlign::Left,
        Style::new(),
    );
}

fn reset_image_borders(img: UiImage) -> UiImage {
    UiImage {
        slice_mode: UiSliceMode::NineSlice,
        slice_border: [0.0; 4],
        ..img
    }
}

fn emit_reset_button(
    panel: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    img: UiImage,
    ctx: &mut NineSliceEmitCtx<'_>,
) {
    panel
        .add(
            ToolbarButton::new("Reset Borders")
                .tag(NINE_SLICE_TAG_RESET)
                .tooltip("Reset all four 9-slice border thicknesses to 0px"),
        )
        .on_click(|| {
            ctx.action_bus.emit(EngineUiAction::commit_component_modify(
                entity,
                "UiImage",
                &img,
                &reset_image_borders(img),
            ));
            ctx.notifier.tag_redraw(PanelId::UiDesigner);
        });
}

fn render_editor_body(
    panel: &mut UiScope<'_>,
    view: NineSliceViewRef<'_>,
    mut ctx: NineSliceEmitCtx<'_>,
) {
    panel.label_styled_passive(
        "NineSliceTitle",
        "9-SLICE BORDERS",
        11.0,
        Color::rgba(0.68, 0.74, 0.86, 0.95),
        TextAlign::Left,
        Style::new(),
    );
    panel.pan_zoom_viewport(
        PanZoomSpec::new(
            NINE_SLICE_TAG_LETTERBOX,
            NINE_SLICE_TAG_BOARD,
            Size::new(view.texture_size[0], view.texture_size[1]),
            view.zoom,
            view.pan,
        )
        .with_names("NineSliceLetterbox", "NineSlicePreview"),
        |pz| emit_preview_contents(pz, &mut ctx),
    );
    emit_border_readout(
        panel,
        clamp_nine_slice_border(ctx.current_image.slice_border, view.texture_size),
    );
    emit_reset_button(panel, ctx.entity, ctx.current_image, &mut ctx);
}

fn emit_container_inner(
    panel: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    current_image: UiImage,
    state: &mut UiDesignerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    render_editor_body(
        panel,
        NineSliceViewRef {
            zoom: &mut state.nine_slice_zoom,
            pan: &mut state.nine_slice_pan,
            texture_size: state.nine_slice_texture_size,
        },
        NineSliceEmitCtx {
            entity,
            current_image,
            texture_size: state.nine_slice_texture_size,
            texture_id: state.nine_slice_texture_id,
            drag_state: &mut state.nine_slice_drag,
            action_bus,
            notifier,
        },
    );
}

fn render_nine_slice_container(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    current_image: UiImage,
    state: &mut UiDesignerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "UiDesignerNineSlicePanel",
        panel_style(),
        WidgetRole::Default,
        NINE_SLICE_TAG_PANEL,
        |panel| emit_container_inner(panel, entity, current_image, state, action_bus, notifier),
    );
}

/// Renders the visual 9-slice border editor side pane when the primary selected entity owns a
/// [`UiImage`] component.
pub fn build_nine_slice_editor_panel(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &mut UiDesignerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    selected
        .first()
        .copied()
        .and_then(|ent| world.get_copied::<UiImage>(ent).ok().map(|img| (ent, img)))
        .into_iter()
        .for_each(|(entity, img)| {
            render_nine_slice_container(scope, entity, img, state, action_bus, notifier);
        });
}
