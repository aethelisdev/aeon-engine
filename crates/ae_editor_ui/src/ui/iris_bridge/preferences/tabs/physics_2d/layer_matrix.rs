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

/// Renders layer name editors (`0..31`) and the interactive 32×32 symmetric collision matrix.
pub fn draw_physics_2d_layer_matrix_section(scope: &mut UiScope<'_>, cfg: &mut Physics2DSettings) {
    scope.titled_surface_card("Layer Names & Collision Matrix (32×32)", |card| {
        card.collapsing_section("p2d_layer_names", "Layer Names (0..31)", false, |sec| {
            (0..PHYSICS_2D_LAYER_COUNT).for_each(|idx| {
                sec.with_id(idx, |ls| {
                    ls.prop_text(LAYER_INDEX_LABELS[idx], &mut cfg.layer_names[idx]);
                });
            });
        });

        card.row_with().gap(6.0).show(|bar| {
            bar.button("Enable All Pairs##p2d_mtx_all").on_click(|| {
                cfg.layer_matrix = [u32::MAX; PHYSICS_2D_LAYER_COUNT];
            });
            bar.button("Disable All Pairs##p2d_mtx_none").on_click(|| {
                cfg.layer_matrix = [0u32; PHYSICS_2D_LAYER_COUNT];
            });
        });

        card.column_with().gap(2.0).show(|mtx| {
            mtx.row_with().gap(2.0).show(|hdr| {
                hdr.empty_box_passive_named("P2DMtxSpacer", Style::new().width(108.0).height(16.0));
                (0..PHYSICS_2D_LAYER_COUNT).for_each(|c_idx| {
                    hdr.label_styled_passive(
                        "P2DMtxColHdr",
                        LAYER_INDEX_LABELS[c_idx],
                        9.0,
                        hdr.theme().text_muted,
                        TextAlign::Center,
                        Style::new().width(14.0).height(16.0),
                    );
                });
            });

            (0..PHYSICS_2D_LAYER_COUNT).for_each(|r_idx| {
                mtx.row_with().gap(2.0).show(|row| {
                    row.container_named(
                        "P2DMtxRowLblBox",
                        Style::new().width(108.0).height(14.0),
                        |lbl| {
                            lbl.text_colored_fmt(
                                lbl.theme().text_muted,
                                |b: &mut StackString<24>| {
                                    _ = std::fmt::Write::write_fmt(
                                        b,
                                        format_args!("{r_idx}: {}", cfg.layer_names[r_idx]),
                                    );
                                },
                            );
                        },
                    );
                    (0..=r_idx).for_each(|c_idx| {
                        row.container_tagged_resp(
                            "P2DMtxCell",
                            Style::new()
                                .width(14.0)
                                .height(14.0)
                                .align_items(AlignItems::Center)
                                .justify_content(JustifyContent::Center)
                                .border(1.0, row.theme().card_border)
                                .border_radius(2.0)
                                .background(if cfg.layers_collide(r_idx as u8, c_idx as u8) {
                                    row.theme().accent
                                } else {
                                    row.theme().card_bg
                                }),
                            WidgetRole::Button,
                            row.tag_for("P2DMtxCell") ^ ((r_idx as u64) << 8 | c_idx as u64),
                            |inner| {
                                inner.when(cfg.layers_collide(r_idx as u8, c_idx as u8), |ok| {
                                    ok.label_styled_passive(
                                        "P2DMtxMark",
                                        "×",
                                        9.0,
                                        Color::WHITE,
                                        TextAlign::Center,
                                        Style::new(),
                                    );
                                });
                            },
                        )
                        .on_click(|| {
                            cfg.set_layers_collide(
                                r_idx as u8,
                                c_idx as u8,
                                !cfg.layers_collide(r_idx as u8, c_idx as u8),
                            );
                        });
                    });
                });
            });
        });
    });
}
