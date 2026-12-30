// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 32×32 Layer Names & Symmetric Collision Matrix Section
//!
//! Composes existing [`UiScope`] containers, styles, theme colors, and `StackString` formatters
//! directly inside `ae_editor_ui` to edit all 32 layer names and the triangular symmetric
//! [`Physics2DSettings::layer_matrix`] bitmask without modifying `crates/irisui/`.

use ae_plugin_api::{PHYSICS_2D_LAYER_COUNT, Physics2DSettings};
use irisui::prelude::*;

const LAYER_INDEX_LABELS: [&str; PHYSICS_2D_LAYER_COUNT] = [
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11", "12", "13", "14", "15", "16",
    "17", "18", "19", "20", "21", "22", "23", "24", "25", "26", "27", "28", "29", "30", "31",
];

fn matrix_cell_style(collides: bool, theme: Theme) -> Style {
    Style::new()
        .width(14.0)
        .height(14.0)
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .border(1.0, theme.card_border)
        .border_radius(2.0)
        .background(if collides {
            theme.accent
        } else {
            theme.card_bg
        })
}

fn write_row_layer_name(b: &mut StackString<24>, idx: usize, name: &str) {
    _ = std::fmt::Write::write_fmt(b, format_args!("{idx}: {name}"));
}

fn draw_layer_names_accordion(sec: &mut UiScope<'_>, cfg: &mut Physics2DSettings) {
    for (idx, (&label, layer_name)) in LAYER_INDEX_LABELS
        .iter()
        .zip(cfg.layer_names.iter_mut())
        .take(PHYSICS_2D_LAYER_COUNT)
        .enumerate()
    {
        sec.with_id(idx, |ls| ls.prop_text(label, layer_name));
    }
}

fn draw_matrix_header_row(mtx: &mut UiScope<'_>) {
    mtx.row_with().gap(2.0).show(|hdr| {
        hdr.empty_box_passive_named("P2DMtxSpacer", Style::new().width(108.0).height(16.0));
        for &col_lbl in &LAYER_INDEX_LABELS {
            hdr.label_styled_passive(
                "P2DMtxColHdr",
                col_lbl,
                9.0,
                hdr.theme().text_muted,
                TextAlign::Center,
                Style::new().width(14.0).height(16.0),
            );
        }
    });
}

fn draw_matrix_row_label(row: &mut UiScope<'_>, r_idx: usize, name: &str) {
    row.container_named(
        "P2DMtxRowLblBox",
        Style::new().width(108.0).height(14.0),
        |lbl| {
            lbl.text_colored_fmt(lbl.theme().text_muted, |b| {
                write_row_layer_name(b, r_idx, name)
            });
        },
    );
}

fn draw_matrix_cell_mark(inner: &mut UiScope<'_>, collides: bool) {
    if !collides {
        return;
    }
    inner.label_styled_passive(
        "P2DMtxMark",
        "×",
        9.0,
        Color::WHITE,
        TextAlign::Center,
        Style::new(),
    );
}

fn draw_matrix_cell(
    row: &mut UiScope<'_>,
    cfg: &mut Physics2DSettings,
    r_idx: usize,
    c_idx: usize,
) {
    row.container_tagged_resp(
        "P2DMtxCell",
        matrix_cell_style(cfg.layers_collide(r_idx as u8, c_idx as u8), row.theme()),
        WidgetRole::Button,
        row.tag_for("P2DMtxCell") ^ ((r_idx as u64) << 8 | c_idx as u64),
        |inner| draw_matrix_cell_mark(inner, cfg.layers_collide(r_idx as u8, c_idx as u8)),
    )
    .on_click(|| {
        cfg.set_layers_collide(
            r_idx as u8,
            c_idx as u8,
            !cfg.layers_collide(r_idx as u8, c_idx as u8),
        );
    });
}

fn draw_matrix_row(mtx: &mut UiScope<'_>, cfg: &mut Physics2DSettings, r_idx: usize) {
    mtx.row_with().gap(2.0).show(|row| {
        draw_matrix_row_label(row, r_idx, &cfg.layer_names[r_idx]);
        for c_idx in 0..=r_idx {
            draw_matrix_cell(row, cfg, r_idx, c_idx);
        }
    });
}

fn draw_matrix_grid(mtx: &mut UiScope<'_>, cfg: &mut Physics2DSettings) {
    draw_matrix_header_row(mtx);
    for r_idx in 0..PHYSICS_2D_LAYER_COUNT {
        draw_matrix_row(mtx, cfg, r_idx);
    }
}

fn draw_layer_matrix_body(card: &mut UiScope<'_>, cfg: &mut Physics2DSettings) {
    card.collapsing_section(
        "p2d_layer_names",
        None,
        "Layer Names (0..31)",
        false,
        |sec| {
            draw_layer_names_accordion(sec, cfg);
        },
    );
    card.row_with().gap(6.0).show(|bar| {
        bar.button("Enable All Pairs##p2d_mtx_all")
            .on_click(|| cfg.layer_matrix = [u32::MAX; PHYSICS_2D_LAYER_COUNT]);
        bar.button("Disable All Pairs##p2d_mtx_none")
            .on_click(|| cfg.layer_matrix = [0u32; PHYSICS_2D_LAYER_COUNT]);
    });
    card.column_with()
        .gap(2.0)
        .show(|mtx| draw_matrix_grid(mtx, cfg));
}

/// Renders layer name editors (`0..31`) and the interactive 32×32 symmetric collision matrix.
pub fn draw_physics_2d_layer_matrix_section(scope: &mut UiScope<'_>, cfg: &mut Physics2DSettings) {
    scope.titled_surface_card("Layer Names & Collision Matrix (32×32)", |card| {
        draw_layer_matrix_body(card, cfg)
    });
}
