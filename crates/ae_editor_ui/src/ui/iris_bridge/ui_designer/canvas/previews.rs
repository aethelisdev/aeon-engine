// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Visual preview overlays for the UI Designer canvas:
//! - Live `UiStyleEngine` pseudo-state preview (`:hover`/`:pressed`/`:focused`/`:disabled`)
//! - Live multi-child Taffy `Hug`/`Fill` reflow simulation (`solve_sizing_reflow_preview`)
//! - Active piecewise-linear DPI curve readout (`dpi_scale_curve`)

use super::super::panes::audit::shared_text_measurer;
use ae_plugin_api::{UiElement, UiRect};
use ae_ui::reactive::style::{UiStyleSheetAsset, UiThemeAsset};
use ae_uidesign::{
    PrototypePreviewNode, UiDpiScaleCurve, UiFlowPrototypeState, UiPseudoStateLock, UiSizingMode,
    UiSizingReflowPreview, resolve_active_prototype_preview, resolve_locked_pseudo_style,
    solve_sizing_reflow_preview,
};
use irisui::prelude::*;

/// Borrowed non-destructive preview inputs passed from `canvas.rs` with zero per-frame cloning.
pub(super) struct CanvasPreviewCtx<'a> {
    pub world: &'a ae_ecs::World,
    pub selected: &'a [ae_ecs::Entity],
    pub sizing_mode_preview: UiSizingMode,
    pub pseudo_state_lock: UiPseudoStateLock,
    pub dpi_scale_curve: &'a UiDpiScaleCurve,
    pub theme: &'a UiThemeAsset,
    pub stylesheet: &'a UiStyleSheetAsset,
    pub template_catalog: &'a ae_uidesign::UiTemplateCatalogState,
    pub flow_prototype: &'a UiFlowPrototypeState,
}

fn rect_to_bounds(rect: UiRect) -> [f32; 4] {
    [rect.min_x, rect.min_y, rect.max_x, rect.max_y]
}

fn element_bounds(elem: UiElement, virtual_size: Size) -> [f32; 4] {
    rect_to_bounds(elem.compute_rect(virtual_size.width, virtual_size.height))
}

fn fallback_pseudo_tint(lock: UiPseudoStateLock) -> Option<(Color, Color)> {
    match lock {
        UiPseudoStateLock::None => None,
        UiPseudoStateLock::Hover => Some((
            Color::rgba(0.28, 0.72, 1.0, 0.14),
            Color::rgba(0.28, 0.72, 1.0, 0.90),
        )),
        UiPseudoStateLock::Pressed => Some((
            Color::rgba(0.18, 0.45, 0.95, 0.24),
            Color::rgba(0.95, 0.72, 0.22, 0.95),
        )),
        UiPseudoStateLock::Focused => Some((
            Color::rgba(0.25, 0.92, 0.65, 0.10),
            Color::rgba(0.25, 0.92, 0.65, 0.95),
        )),
        UiPseudoStateLock::Disabled => Some((
            Color::rgba(0.08, 0.09, 0.12, 0.45),
            Color::rgba(0.55, 0.58, 0.64, 0.70),
        )),
    }
}

fn to_iris_color(rgba: [f32; 4]) -> Color {
    Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn draw_resolved_pseudo_style(
    pz: &mut PanZoomScope<'_, '_>,
    bounds: [f32; 4],
    ent: ae_ecs::Entity,
    ctx: &CanvasPreviewCtx<'_>,
) {
    match resolve_locked_pseudo_style(
        ctx.world,
        ent,
        ctx.theme,
        ctx.stylesheet,
        ctx.pseudo_state_lock,
    ) {
        Some(style) => pz.draw_filled_rect_virtual(
            bounds,
            style
                .background_color
                .map_or(Color::rgba(0.0, 0.0, 0.0, 0.0), to_iris_color),
            style.border_color.map(to_iris_color),
            style.border_width.unwrap_or(1.5),
            style.corner_radius.unwrap_or(2.0),
        ),
        None => draw_fallback_pseudo_tint(pz, bounds, ctx.pseudo_state_lock),
    }
}

fn draw_fallback_pseudo_tint(
    pz: &mut PanZoomScope<'_, '_>,
    bounds: [f32; 4],
    lock: UiPseudoStateLock,
) {
    fallback_pseudo_tint(lock)
        .into_iter()
        .for_each(|(fill, border)| {
            pz.draw_filled_rect_virtual(bounds, fill, Some(border), 1.5, 2.0)
        });
}

fn draw_reflow_rect(pz: &mut PanZoomScope<'_, '_>, rect: UiRect, is_selected: bool) {
    pz.draw_filled_rect_virtual(
        rect_to_bounds(rect),
        if is_selected {
            Color::rgba(0.95, 0.72, 0.20, 0.08)
        } else {
            Color::rgba(0.32, 0.78, 0.96, 0.05)
        },
        Some(if is_selected {
            Color::rgba(0.95, 0.72, 0.20, 0.90)
        } else {
            Color::rgba(0.32, 0.78, 0.96, 0.55)
        }),
        1.25,
        2.0,
    );
}

fn draw_reflow_preview(
    pz: &mut PanZoomScope<'_, '_>,
    selected: ae_ecs::Entity,
    preview: UiSizingReflowPreview,
) {
    preview
        .solved_rects
        .into_iter()
        .for_each(|(ent, rect)| draw_reflow_rect(pz, rect, ent == selected));
}

fn emit_selected_preview(
    pz: &mut PanZoomScope<'_, '_>,
    ent: ae_ecs::Entity,
    elem: UiElement,
    ctx: &CanvasPreviewCtx<'_>,
) {
    if !matches!(ctx.sizing_mode_preview, UiSizingMode::Fixed(_)) {
        solve_sizing_reflow_preview(
            ctx.world,
            ent,
            ctx.sizing_mode_preview,
            UiRect::new(
                0.0,
                0.0,
                pz.transform().virtual_size.width,
                pz.transform().virtual_size.height,
            ),
            shared_text_measurer(),
        )
        .into_iter()
        .for_each(|preview| draw_reflow_preview(pz, ent, preview));
    }
    draw_resolved_pseudo_style(
        pz,
        element_bounds(elem, pz.transform().virtual_size),
        ent,
        ctx,
    );
}

fn dpi_readout_text(scale: f32) -> StackString<32> {
    StackString::<32>::from_args(format_args!("DPI {scale:.2}x"))
}

fn maybe_draw_dpi_readout(pz: &mut PanZoomScope<'_, '_>, scale: f32) {
    if (scale - 1.0).abs() > 0.01 {
        pz.draw_text_virtual(
            Point::new(10.0, 14.0),
            dpi_readout_text(scale).as_str(),
            11.0,
            Color::rgba(0.64, 0.80, 0.98, 0.95),
            TextAlign::Left,
        );
    }
}

/// Renders live non-destructive sizing reflow, pseudo-state cascade, and DPI curve previews.
pub(super) fn emit_productivity_preview_overlays(
    pz: &mut PanZoomScope<'_, '_>,
    ctx: &CanvasPreviewCtx<'_>,
) {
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
        .for_each(|(ent, elem)| emit_selected_preview(pz, ent, elem, ctx));
    maybe_draw_dpi_readout(
        pz,
        ctx.dpi_scale_curve
            .evaluate(pz.transform().virtual_size.width),
    );
    maybe_draw_template_variant_preview(pz, ctx.template_catalog);
    maybe_draw_prototype_screen_preview(pz, ctx.flow_prototype, ctx.template_catalog);
}

fn draw_prototype_node(pz: &mut PanZoomScope<'_, '_>, node: &PrototypePreviewNode) {
    pz.draw_filled_rect_virtual(
        node.bounds,
        node.fill
            .map_or(Color::rgba(0.10, 0.16, 0.24, 0.82), to_iris_color),
        Some(Color::rgba(0.42, 0.84, 0.98, 0.85)),
        1.25,
        3.0,
    );
    pz.draw_text_virtual(
        Point::new(node.bounds[0] + 6.0, node.bounds[1] + 5.0),
        node.label.as_str(),
        10.0,
        Color::rgba(0.92, 0.96, 1.0, 0.95),
        TextAlign::Left,
    );
}

fn draw_prototype_banner(
    pz: &mut PanZoomScope<'_, '_>,
    screen_id: &str,
    tpl_guid: Option<ae_plugin_api::AssetGuid>,
    node_count: usize,
) {
    pz.draw_filled_rect_virtual(
        [
            0.0,
            0.0,
            pz.transform().virtual_size.width,
            pz.transform().virtual_size.height,
        ],
        Color::rgba(0.04, 0.06, 0.10, 0.28),
        Some(Color::rgba(0.32, 0.82, 0.98, 0.85)),
        2.0,
        0.0,
    );
    pz.draw_filled_rect_virtual(
        [24.0, 54.0, 380.0, 76.0],
        Color::rgba(0.06, 0.10, 0.16, 0.92),
        Some(Color::rgba(0.32, 0.82, 0.98, 0.75)),
        1.0,
        4.0,
    );
    pz.draw_text_virtual(
        Point::new(32.0, 60.0),
        StackString::<128>::from_args(format_args!(
            "PROTO: {screen_id} | nodes={node_count} | asset={}",
            tpl_guid.map_or(0, |g| g.0)
        ))
        .as_str(),
        10.5,
        Color::rgba(0.56, 0.90, 1.0, 0.96),
        TextAlign::Left,
    );
}

fn maybe_draw_prototype_screen_preview(
    pz: &mut PanZoomScope<'_, '_>,
    flow_proto: &UiFlowPrototypeState,
    catalog: &ae_uidesign::UiTemplateCatalogState,
) {
    resolve_active_prototype_preview(
        flow_proto,
        catalog,
        pz.transform().virtual_size.width,
        pz.transform().virtual_size.height,
    )
    .into_iter()
    .for_each(|(screen_id, tpl_guid, nodes)| {
        draw_prototype_banner(pz, &screen_id, tpl_guid, nodes.len());
        nodes.iter().for_each(|n| draw_prototype_node(pz, n));
    });
}

fn format_variant_summary(entry: &ae_uidesign::UiTemplateCatalogEntry) -> StackString<128> {
    entry.resolve_preview().map_or_else(
        |err| StackString::<128>::from_args(format_args!("TPL ERR: {err}")),
        |resolved| {
            StackString::<128>::from_args(format_args!(
                "TPL {} | {} axes | {} props | {} nodes",
                entry.asset.name,
                resolved.resolved_axes.len(),
                resolved.resolved_exposed_props.len(),
                resolved.nodes.len(),
            ))
        },
    )
}

fn draw_resolved_variant_badge(
    pz: &mut PanZoomScope<'_, '_>,
    entry: &ae_uidesign::UiTemplateCatalogEntry,
) {
    pz.draw_filled_rect_virtual(
        [24.0, 26.0, 320.0, 48.0],
        Color::rgba(0.06, 0.08, 0.12, 0.86),
        Some(Color::rgba(0.28, 0.62, 0.50, 0.55)),
        1.0,
        4.0,
    );
    pz.draw_text_virtual(
        Point::new(32.0, 32.0),
        format_variant_summary(entry).as_str(),
        10.5,
        Color::rgba(0.62, 0.90, 0.78, 0.95),
        TextAlign::Left,
    );
}

fn maybe_draw_template_variant_preview(
    pz: &mut PanZoomScope<'_, '_>,
    catalog: &ae_uidesign::UiTemplateCatalogState,
) {
    catalog
        .selected()
        .into_iter()
        .for_each(|entry| draw_resolved_variant_badge(pz, entry));
}
