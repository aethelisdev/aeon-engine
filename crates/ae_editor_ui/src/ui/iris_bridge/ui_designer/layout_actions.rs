// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Layout Action Strip (`Anchors↔Corners`, `Align`, `Distribute`)
//!
//! Pure declarative control strip emitting atomic [`EngineUiAction::CommitComponentModifyBatch`]
//! mutations directly from `ae_uidesign` helpers with zero `let`, zero `if let`, and `<= 16`-space
//! nesting depth.

use super::canvas::serialize_ui_diff_pair;
use super::types::UiDesignerState;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiElement, UiRect};
use ae_uidesign::{
    UiAlignOp, UiDistributeOp, anchors_to_corners, compute_align_updates,
    compute_distribute_updates, corners_to_anchors, set_pivot_keep_rect,
};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const STRIP_HEIGHT: f32 = 28.0;

struct LayoutActionCtx<'a> {
    world: &'a ae_ecs::World,
    selected: &'a [ae_ecs::Entity],
    parent_rect: UiRect,
    action_bus: &'a mut ActionBus<EngineUiAction>,
    notifier: &'a mut DeferredNotifier<PanelId>,
}

fn collect_selected_elements(
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
) -> Vec<(ae_ecs::Entity, UiElement)> {
    selected
        .iter()
        .copied()
        .filter_map(|ent| world.get_copied::<UiElement>(ent).ok().map(|el| (ent, el)))
        .collect()
}

fn map_element_pair_diff(
    world: &ae_ecs::World,
    ent: ae_ecs::Entity,
    new_el: UiElement,
) -> Option<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)> {
    world
        .get_copied::<UiElement>(ent)
        .ok()
        .and_then(|old_el| serialize_ui_diff_pair(ent, old_el, new_el))
}

fn emit_non_empty_batch(
    batch: Vec<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if batch.is_empty() {
        return;
    }
    action_bus.emit(EngineUiAction::CommitComponentModifyBatch(batch));
    notifier.tag_redraw(PanelId::UiDesigner);
}

fn emit_batch_updates(
    world: &ae_ecs::World,
    updates: Vec<(ae_ecs::Entity, UiElement)>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    emit_non_empty_batch(
        updates
            .into_iter()
            .filter_map(|(ent, new_el)| map_element_pair_diff(world, ent, new_el))
            .collect(),
        action_bus,
        notifier,
    );
}

fn convert_one_anchor(
    ent: ae_ecs::Entity,
    old_el: UiElement,
    parent: UiRect,
    to_anchors: bool,
) -> Option<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)> {
    serialize_ui_diff_pair(
        ent,
        old_el,
        if to_anchors {
            corners_to_anchors(&old_el, parent)
        } else {
            anchors_to_corners(&old_el, parent)
        },
    )
}

fn emit_anchor_conversion(to_anchors: bool, ctx: &mut LayoutActionCtx<'_>) {
    emit_non_empty_batch(
        collect_selected_elements(ctx.world, ctx.selected)
            .into_iter()
            .filter_map(|(e, old)| convert_one_anchor(e, old, ctx.parent_rect, to_anchors))
            .collect(),
        ctx.action_bus,
        ctx.notifier,
    );
}

fn emit_align(op: UiAlignOp, ctx: &mut LayoutActionCtx<'_>) {
    emit_batch_updates(
        ctx.world,
        compute_align_updates(
            &collect_selected_elements(ctx.world, ctx.selected),
            op,
            ctx.parent_rect,
        ),
        ctx.action_bus,
        ctx.notifier,
    );
}

fn emit_distribute(op: UiDistributeOp, ctx: &mut LayoutActionCtx<'_>) {
    emit_batch_updates(
        ctx.world,
        compute_distribute_updates(
            &collect_selected_elements(ctx.world, ctx.selected),
            op,
            ctx.parent_rect,
        ),
        ctx.action_bus,
        ctx.notifier,
    );
}

#[must_use]
fn strip_style() -> Style {
    Style::new()
        .height(STRIP_HEIGHT)
        .flex_shrink(0.0)
        .flex_row()
        .align_items(AlignItems::Center)
        .gap(4.0)
        .padding_insets(Insets::new(2.0, 8.0, 2.0, 8.0))
        .background(Color::rgba(0.068, 0.075, 0.095, 0.96))
        .border(1.0, Color::rgba(0.16, 0.19, 0.25, 0.80))
}

fn layout_btn(tb: &mut UiScope<'_>, label: &str, tag: u64, tip: &str, on_tap: impl FnOnce()) {
    tb.add(ToolbarButton::new(label).tag(tag).tooltip(tip))
        .on_click(on_tap);
}

fn pivot_diff_one(
    ent: ae_ecs::Entity,
    old: UiElement,
    new_pivot: [f32; 2],
    parent: UiRect,
) -> Option<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)> {
    serialize_ui_diff_pair(ent, old, set_pivot_keep_rect(&old, new_pivot, parent))
}

fn emit_pivot_keep_rect(new_pivot: [f32; 2], ctx: &mut LayoutActionCtx<'_>) {
    emit_non_empty_batch(
        collect_selected_elements(ctx.world, ctx.selected)
            .into_iter()
            .filter_map(|(e, old)| pivot_diff_one(e, old, new_pivot, ctx.parent_rect))
            .collect(),
        ctx.action_bus,
        ctx.notifier,
    );
}

fn emit_strip_controls(tb: &mut UiScope<'_>, ctx: &mut LayoutActionCtx<'_>) {
    layout_btn(
        tb,
        "→Corners",
        super::tags::UI_DESIGNER_TAG_ANCHORS_TO_CORNERS,
        "Convert anchors to corner offsets without moving bounds",
        || emit_anchor_conversion(false, ctx),
    );
    layout_btn(
        tb,
        "→Anchors",
        super::tags::UI_DESIGNER_TAG_CORNERS_TO_ANCHORS,
        "Convert corner offsets to normalized anchors without moving bounds",
        || emit_anchor_conversion(true, ctx),
    );
    tb.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    emit_pivot_buttons(tb, ctx);
    tb.vertical_divider(16.0, Color::rgba(0.22, 0.25, 0.32, 0.70));
    emit_align_buttons(tb, ctx);
}

fn emit_pivot_buttons(tb: &mut UiScope<'_>, ctx: &mut LayoutActionCtx<'_>) {
    layout_btn(
        tb,
        "P:TL",
        super::tags::UI_DESIGNER_TAG_PIVOT_TL,
        "Set pivot to top-left keeping visual rect",
        || emit_pivot_keep_rect([0.0, 0.0], ctx),
    );
    layout_btn(
        tb,
        "P:C",
        super::tags::UI_DESIGNER_TAG_PIVOT_CENTER,
        "Set pivot to center keeping visual rect",
        || emit_pivot_keep_rect([0.5, 0.5], ctx),
    );
    layout_btn(
        tb,
        "P:BR",
        super::tags::UI_DESIGNER_TAG_PIVOT_BR,
        "Set pivot to bottom-right keeping visual rect",
        || emit_pivot_keep_rect([1.0, 1.0], ctx),
    );
}

fn emit_align_buttons(tb: &mut UiScope<'_>, ctx: &mut LayoutActionCtx<'_>) {
    layout_btn(
        tb,
        "Left",
        super::tags::UI_DESIGNER_TAG_ALIGN_LEFT,
        "Align left edges",
        || emit_align(UiAlignOp::Left, ctx),
    );
    layout_btn(
        tb,
        "Ctr H",
        super::tags::UI_DESIGNER_TAG_ALIGN_CENTER_H,
        "Align horizontal centers",
        || emit_align(UiAlignOp::CenterH, ctx),
    );
    layout_btn(
        tb,
        "Right",
        super::tags::UI_DESIGNER_TAG_ALIGN_RIGHT,
        "Align right edges",
        || emit_align(UiAlignOp::Right, ctx),
    );
    layout_btn(
        tb,
        "Top",
        super::tags::UI_DESIGNER_TAG_ALIGN_TOP,
        "Align top edges",
        || emit_align(UiAlignOp::Top, ctx),
    );
    layout_btn(
        tb,
        "Ctr V",
        super::tags::UI_DESIGNER_TAG_ALIGN_CENTER_V,
        "Align vertical centers",
        || emit_align(UiAlignOp::CenterV, ctx),
    );
    layout_btn(
        tb,
        "Bot",
        super::tags::UI_DESIGNER_TAG_ALIGN_BOTTOM,
        "Align bottom edges",
        || emit_align(UiAlignOp::Bottom, ctx),
    );
    layout_btn(
        tb,
        "Dist H",
        super::tags::UI_DESIGNER_TAG_DIST_HORIZONTAL,
        "Distribute horizontally (3+ selected)",
        || emit_distribute(UiDistributeOp::Horizontal, ctx),
    );
    layout_btn(
        tb,
        "Dist V",
        super::tags::UI_DESIGNER_TAG_DIST_VERTICAL,
        "Distribute vertically (3+ selected)",
        || emit_distribute(UiDistributeOp::Vertical, ctx),
    );
}

fn parent_rect_for_state(state: &UiDesignerState) -> UiRect {
    UiRect::new(
        0.0,
        0.0,
        state.canvas_resolution()[0],
        state.canvas_resolution()[1],
    )
}

/// Emits the compact `Anchors↔Corners` & `Align/Distribute` action strip when any element is selected.
pub fn build_layout_action_strip(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    state: &UiDesignerState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if selected.is_empty() {
        return;
    }
    scope.container_named("UiDesignerLayoutStrip", strip_style(), |tb| {
        emit_strip_controls(
            tb,
            &mut LayoutActionCtx {
                world,
                selected,
                parent_rect: parent_rect_for_state(state),
                action_bus,
                notifier,
            },
        );
    });
}
