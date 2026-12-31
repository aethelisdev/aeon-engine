// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Rulers, Smart Snap Guides & `Alt` Measurement Overlays
//!
//! Draws zoom-adaptive graduated rulers (`compute_ruler_ticks`), magnetic smart snap lines
//! (`SnapGuideLine`), and `Alt`-held pixel distance arrows (`compute_alt_measure_arrows`)
//! directly onto `PanZoomScope`.

use ae_plugin_api::{UiElement, UiRect};
use ae_uidesign::{
    MeasureArrow, OverdrawHeatBucket, RulerTick, SnapAxis, SnapGuideLine,
    compute_alt_measure_arrows, compute_overdraw_heatmap, compute_ruler_ticks,
};
use irisui::prelude::*;

const RULER_THICKNESS_PX: f32 = 18.0;

fn draw_ruler_tick_x(pz: &mut PanZoomScope<'_, '_>, tick: RulerTick) {
    pz.draw_line_virtual(
        [tick.position_px, RULER_THICKNESS_PX],
        [tick.position_px, if tick.is_major { 4.0 } else { 11.0 }],
        Color::rgba(0.68, 0.74, 0.86, if tick.is_major { 0.90 } else { 0.45 }),
        1.0,
    );
    if tick.is_major {
        pz.draw_text_virtual(
            Point::new(tick.position_px + 2.0, 2.0),
            StackString::<16>::from_args(format_args!("{}", tick.label_value)).as_str(),
            9.0,
            Color::rgba(0.76, 0.82, 0.94, 0.88),
            TextAlign::Left,
        );
    }
}

fn draw_ruler_tick_y(pz: &mut PanZoomScope<'_, '_>, tick: RulerTick) {
    pz.draw_line_virtual(
        [RULER_THICKNESS_PX, tick.position_px],
        [if tick.is_major { 4.0 } else { 11.0 }, tick.position_px],
        Color::rgba(0.68, 0.74, 0.86, if tick.is_major { 0.90 } else { 0.45 }),
        1.0,
    );
    if tick.is_major {
        pz.draw_text_virtual(
            Point::new(2.0, tick.position_px + 2.0),
            StackString::<16>::from_args(format_args!("{}", tick.label_value)).as_str(),
            9.0,
            Color::rgba(0.76, 0.82, 0.94, 0.88),
            TextAlign::Left,
        );
    }
}

/// Renders horizontal and vertical graduated canvas rulers when `show_rulers` is enabled.
pub fn draw_canvas_rulers(
    pz: &mut PanZoomScope<'_, '_>,
    virtual_size: Size,
    zoom: f32,
    show_rulers: bool,
) {
    if !show_rulers {
        return;
    }
    pz.draw_filled_rect_virtual(
        [0.0, 0.0, virtual_size.width, RULER_THICKNESS_PX],
        Color::rgba(0.06, 0.07, 0.09, 0.88),
        Some(Color::rgba(0.24, 0.28, 0.36, 0.85)),
        1.0,
        0.0,
    );
    pz.draw_filled_rect_virtual(
        [0.0, 0.0, RULER_THICKNESS_PX, virtual_size.height],
        Color::rgba(0.06, 0.07, 0.09, 0.88),
        Some(Color::rgba(0.24, 0.28, 0.36, 0.85)),
        1.0,
        0.0,
    );
    for tick in compute_ruler_ticks(virtual_size.width, zoom) {
        draw_ruler_tick_x(pz, tick);
    }
    for tick in compute_ruler_ticks(virtual_size.height, zoom) {
        draw_ruler_tick_y(pz, tick);
    }
}

/// Renders active magnetic alignment guides produced by `compute_smart_snap` while dragging.
pub fn draw_smart_snap_guides(pz: &mut PanZoomScope<'_, '_>, guides: &[SnapGuideLine]) {
    for guide in guides {
        match guide.axis {
            SnapAxis::VerticalX => pz.draw_line_virtual(
                [guide.pos_px, guide.from_px],
                [guide.pos_px, guide.to_px],
                Color::rgba(0.98, 0.32, 0.72, 0.92),
                1.25,
            ),
            SnapAxis::HorizontalY => pz.draw_line_virtual(
                [guide.from_px, guide.pos_px],
                [guide.to_px, guide.pos_px],
                Color::rgba(0.98, 0.32, 0.72, 0.92),
                1.25,
            ),
        }
    }
}

fn draw_single_measure_arrow(pz: &mut PanZoomScope<'_, '_>, arrow: MeasureArrow) {
    pz.draw_line_virtual(
        arrow.start,
        arrow.end,
        Color::rgba(0.98, 0.38, 0.32, 0.95),
        1.25,
    );
    pz.draw_text_virtual(
        Point::new(
            0.5 * (arrow.start[0] + arrow.end[0]) + if arrow.vertical { 4.0 } else { -10.0 },
            0.5 * (arrow.start[1] + arrow.end[1]) + if arrow.vertical { -5.0 } else { -12.0 },
        ),
        StackString::<20>::from_args(format_args!("{:.0}px", arrow.distance_px)).as_str(),
        9.5,
        Color::rgba(1.0, 0.58, 0.50, 0.98),
        TextAlign::Left,
    );
}

fn rect_distance_sq(a: UiRect, b: UiRect) -> f32 {
    ((0.5 * (a.min_x + a.max_x)) - (0.5 * (b.min_x + b.max_x))).powi(2)
        + ((0.5 * (a.min_y + a.max_y)) - (0.5 * (b.min_y + b.max_y))).powi(2)
}

fn draw_arrows_for_target(pz: &mut PanZoomScope<'_, '_>, sel_rect: UiRect, target: UiRect) {
    for arrow in compute_alt_measure_arrows(sel_rect, target) {
        draw_single_measure_arrow(pz, arrow);
    }
}

fn nearest_sibling_rect(
    world: &ae_ecs::World,
    selected_ent: ae_ecs::Entity,
    sel_rect: UiRect,
    virtual_size: Size,
) -> Option<UiRect> {
    world
        .query::<(ae_ecs::Entity, &UiElement)>()
        .iter()
        .filter(|(ent, elem)| *ent != selected_ent && elem.visible)
        .map(|(ent, elem)| {
            ae_ui::UiLayoutResolver::resolve_element_rect(
                world,
                ent,
                elem,
                virtual_size.width,
                virtual_size.height,
            )
        })
        .min_by(|a, b| rect_distance_sq(*a, sel_rect).total_cmp(&rect_distance_sq(*b, sel_rect)))
}

fn draw_measure_for_selected(
    pz: &mut PanZoomScope<'_, '_>,
    world: &ae_ecs::World,
    ent: ae_ecs::Entity,
    elem: UiElement,
    virtual_size: Size,
) {
    draw_arrows_for_target(
        pz,
        ae_ui::UiLayoutResolver::resolve_element_rect(
            world,
            ent,
            &elem,
            virtual_size.width,
            virtual_size.height,
        ),
        ae_ui::UiLayoutResolver::resolve_parent_rect(
            world,
            ent,
            virtual_size.width,
            virtual_size.height,
        ),
    );
    draw_sibling_arrows(
        pz,
        world,
        ent,
        ae_ui::UiLayoutResolver::resolve_element_rect(
            world,
            ent,
            &elem,
            virtual_size.width,
            virtual_size.height,
        ),
        virtual_size,
    );
}

fn draw_sibling_arrows(
    pz: &mut PanZoomScope<'_, '_>,
    world: &ae_ecs::World,
    ent: ae_ecs::Entity,
    sel_rect: UiRect,
    virtual_size: Size,
) {
    nearest_sibling_rect(world, ent, sel_rect, virtual_size)
        .into_iter()
        .for_each(|sib| draw_arrows_for_target(pz, sel_rect, sib));
}

/// Renders pixel distance measurement arrows from the selected entity to parent bounds and the
/// nearest visible sibling while the `Alt` modifier key is held.
pub fn draw_alt_measure_arrows(
    pz: &mut PanZoomScope<'_, '_>,
    world: &ae_ecs::World,
    selected: &[ae_ecs::Entity],
    virtual_size: Size,
) {
    if !pz.modifiers().alt {
        return;
    }
    selected
        .first()
        .copied()
        .and_then(|ent| world.get_copied::<UiElement>(ent).ok().map(|el| (ent, el)))
        .into_iter()
        .for_each(|(ent, elem)| draw_measure_for_selected(pz, world, ent, elem, virtual_size));
}

fn draw_heatmap_cell(pz: &mut PanZoomScope<'_, '_>, cell: [f32; 4], depth: u16) {
    if depth == 0 {
        return;
    }
    draw_heatmap_rgba(pz, cell, OverdrawHeatBucket::from_depth(depth).color_rgba());
}

fn draw_heatmap_rgba(pz: &mut PanZoomScope<'_, '_>, cell: [f32; 4], rgba: [f32; 4]) {
    pz.draw_filled_rect_virtual(
        cell,
        Color::rgba(rgba[0], rgba[1], rgba[2], rgba[3]),
        None,
        0.0,
        0.0,
    );
}

fn emit_heatmap_row(
    pz: &mut PanZoomScope<'_, '_>,
    virtual_size: Size,
    map: &ae_uidesign::OverdrawHeatmap,
    row: usize,
) {
    for col in 0..map.cols {
        draw_heatmap_cell(
            pz,
            [
                (col as f32) * virtual_size.width / (map.cols as f32),
                (row as f32) * virtual_size.height / (map.rows as f32),
                ((col + 1) as f32) * virtual_size.width / (map.cols as f32),
                ((row + 1) as f32) * virtual_size.height / (map.rows as f32),
            ],
            map.counts[row * map.cols + col],
        );
    }
}

fn emit_heatmap_grid(
    pz: &mut PanZoomScope<'_, '_>,
    virtual_size: Size,
    map: &ae_uidesign::OverdrawHeatmap,
) {
    for row in 0..map.rows {
        emit_heatmap_row(pz, virtual_size, map, row);
    }
}

fn resolve_visible_element_rects(world: &ae_ecs::World, virtual_size: Size) -> Vec<UiRect> {
    world
        .query::<(ae_ecs::Entity, &UiElement)>()
        .iter()
        .filter(|(_, el)| el.visible)
        .map(|(ent, el)| {
            ae_ui::UiLayoutResolver::resolve_element_rect(
                world,
                ent,
                el,
                virtual_size.width,
                virtual_size.height,
            )
        })
        .collect()
}

/// Renders a coarse CPU overdraw depth heatmap over visible [`UiElement`] rectangles.
pub fn draw_overdraw_heatmap_overlay(
    pz: &mut PanZoomScope<'_, '_>,
    world: &ae_ecs::World,
    virtual_size: Size,
    enabled: bool,
) {
    if !enabled {
        return;
    }
    compute_overdraw_heatmap(
        [virtual_size.width, virtual_size.height],
        24,
        14,
        &resolve_visible_element_rects(world, virtual_size),
    )
    .into_iter()
    .for_each(|map| emit_heatmap_grid(pz, virtual_size, &map));
}
