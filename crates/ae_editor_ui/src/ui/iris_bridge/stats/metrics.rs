// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Scene Geometry, Draw Call & Video RAM Metrics Declarative Builder
//!
//! Renders the geometry metrics card and VRAM allocation distribution card
//! purely using zero-`let`, zero-heap [`UiScope`] and [`StackString`] primitives.

use super::types::{
    STATS_TAG_GEO_BATCHED, STATS_TAG_GEO_COMPUTE, STATS_TAG_GEO_CULLED, STATS_TAG_GEO_DRAW_CALLS,
    STATS_TAG_GEO_ENTITIES, STATS_TAG_GEO_INSTANCED, STATS_TAG_GEO_INSTANCED_PCT,
    STATS_TAG_GEO_TRIS, STATS_TAG_GEO_VERTS, STATS_TAG_VRAM_MESHES, STATS_TAG_VRAM_TARGETS,
    STATS_TAG_VRAM_TEXTURES, STATS_TAG_VRAM_TOTAL, STATS_TAG_VRAM_UNIFORMS,
};
use ae_diagnostic::{DrawCallBreakdown, VramStats};
use irisui::prelude::*;
use std::fmt::Write;

#[inline]
fn instanced_percent(total_dc: u32, instanced: u32) -> u32 {
    if total_dc > 0 {
        ((instanced as f32 / total_dc as f32) * 100.0).round() as u32
    } else {
        100
    }
}

/// Builds the Scene & Geometry Metrics section inside the declarative stats card.
pub fn build_scene_geometry_content(
    scope: &mut UiScope<'_>,
    draw_call_stats: &DrawCallBreakdown,
    render_triangles: u64,
    render_vertices: u64,
    active_entities_count: usize,
) {
    scope.container(Style::new().flex_col().gap(4.0), |s| {
        s.container(
            Style::new()
                .flex_row()
                .align_items(AlignItems::Center)
                .height(16.0),
            |hr| {
                hr.text_colored("Draw Calls:", Color::rgba(0.86, 0.88, 0.92, 1.0));
                hr.text_colored_tagged_fmt::<16, _>(
                    Color::rgba(0.0, 0.82, 0.63, 1.0),
                    STATS_TAG_GEO_DRAW_CALLS,
                    |buf| {
                        buf.write_fmt(format_args!("{}", draw_call_stats.total_draw_calls))
                            .ok();
                    },
                );
                hr.spacer();
                hr.text_colored_tagged_fmt::<24, _>(
                    Color::rgba(0.55, 0.57, 0.63, 1.0),
                    STATS_TAG_GEO_INSTANCED_PCT,
                    |buf| {
                        buf.write_fmt(format_args!(
                            "{}% Instanced",
                            instanced_percent(
                                draw_call_stats.total_draw_calls,
                                draw_call_stats.instanced_draw_calls
                            )
                        ))
                        .ok();
                    },
                );
            },
        );

        [
            (
                "Batched Primitives",
                draw_call_stats.batched_draw_calls,
                Color::rgba(0.0, 0.75, 0.90, 1.0),
                STATS_TAG_GEO_BATCHED,
            ),
            (
                "Hardware Instanced",
                draw_call_stats.instanced_draw_calls,
                Color::rgba(0.39, 0.86, 0.39, 1.0),
                STATS_TAG_GEO_INSTANCED,
            ),
            (
                "Dispatched Compute",
                draw_call_stats.dispatched_compute,
                Color::rgba(0.94, 0.71, 0.20, 1.0),
                STATS_TAG_GEO_COMPUTE,
            ),
            (
                "Culled / Occluded",
                draw_call_stats.culled_meshes,
                Color::rgba(0.71, 0.55, 0.86, 1.0),
                STATS_TAG_GEO_CULLED,
            ),
        ]
        .iter()
        .for_each(|&(name, val, dot_col, tag)| {
            s.metric_dot_row_fmt::<16, _>(name, tag, dot_col, None, |buf| {
                buf.write_fmt(format_args!("{val}")).ok();
            });
        });

        s.metric_dot_row_fmt::<24, _>(
            "Triangles Rendered",
            STATS_TAG_GEO_TRIS,
            Color::rgba(0.78, 0.90, 1.0, 1.0),
            None,
            |buf| write_compact_count(buf, render_triangles),
        );
        s.metric_dot_row_fmt::<24, _>(
            "Vertices Rendered",
            STATS_TAG_GEO_VERTS,
            Color::rgba(0.78, 0.90, 1.0, 1.0),
            None,
            |buf| write_compact_count(buf, render_vertices),
        );
        s.metric_dot_row_fmt::<24, _>(
            "Scene Entities",
            STATS_TAG_GEO_ENTITIES,
            Color::rgba(0.47, 0.55, 0.71, 1.0),
            None,
            |buf| {
                buf.write_fmt(format_args!("{active_entities_count}")).ok();
            },
        );
    });
}

/// Builds the Video RAM & Memory Allocations section inside the declarative stats card.
pub fn build_vram_breakdown_content(scope: &mut UiScope<'_>, vram_stats: &VramStats) {
    build_vram_with_total(scope, vram_stats, vram_stats.total_vram_mb.max(0.001));
}

fn build_vram_with_total(
    scope: &mut UiScope<'_>,
    vram: &ae_diagnostic::VramStats,
    total_vram_mb: f32,
) {
    scope.container(Style::new().flex_col().gap(4.0), |s| {
        s.segmented_bar(&[
            (
                vram.texture_vram_mb / total_vram_mb,
                Color::rgba(0.0, 0.82, 0.63, 1.0),
            ),
            (
                vram.mesh_index_vram_mb / total_vram_mb,
                Color::rgba(0.0, 0.75, 0.90, 1.0),
            ),
            (
                vram.dynamic_uniform_vram_mb / total_vram_mb,
                Color::rgba(0.94, 0.71, 0.20, 1.0),
            ),
            (
                vram.render_targets_vram_mb / total_vram_mb,
                Color::rgba(0.63, 0.39, 0.86, 1.0),
            ),
        ]);

        [
            (
                "Texture Assets",
                vram.texture_vram_mb,
                Color::rgba(0.0, 0.82, 0.63, 1.0),
                STATS_TAG_VRAM_TEXTURES,
            ),
            (
                "Mesh & Index Buffers",
                vram.mesh_index_vram_mb,
                Color::rgba(0.0, 0.75, 0.90, 1.0),
                STATS_TAG_VRAM_MESHES,
            ),
            (
                "Dynamic Uniform Buffers",
                vram.dynamic_uniform_vram_mb,
                Color::rgba(0.94, 0.71, 0.20, 1.0),
                STATS_TAG_VRAM_UNIFORMS,
            ),
            (
                "Render Targets & MSAA",
                vram.render_targets_vram_mb,
                Color::rgba(0.63, 0.39, 0.86, 1.0),
                STATS_TAG_VRAM_TARGETS,
            ),
        ]
        .iter()
        .for_each(|&(name, mb, col, tag)| {
            s.metric_dot_row_fmt::<24, _>(name, tag, col, None, |buf| {
                buf.write_fmt(format_args!("{mb:.1} MB")).ok();
            });
        });

        s.container(
            Style::new()
                .flex_row()
                .align_items(AlignItems::Center)
                .height(18.0)
                .margin_insets(Insets::new(2.0, 0.0, 0.0, 0.0)),
            |r| {
                r.text_colored("Total VRAM Allocated:", Color::rgba(0.86, 0.88, 0.92, 1.0));
                r.spacer();
                r.text_colored_tagged_fmt::<24, _>(
                    Color::rgba(0.78, 0.90, 1.0, 1.0),
                    STATS_TAG_VRAM_TOTAL,
                    |buf| {
                        buf.write_fmt(format_args!("{total_vram_mb:.1} MB")).ok();
                    },
                );
            },
        );
    });
}

/// Updates Scene & Geometry Metrics labels in-place without tree reconstruction.
pub fn update_scene_geometry_texts(
    scope: &mut UiScope<'_>,
    draw_call_stats: &DrawCallBreakdown,
    render_triangles: u64,
    render_vertices: u64,
    active_entities_count: usize,
) -> bool {
    scope.update_live_text_fmt::<16, _>(STATS_TAG_GEO_DRAW_CALLS, |b| {
        b.write_fmt(format_args!("{}", draw_call_stats.total_draw_calls))
            .ok();
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GEO_INSTANCED_PCT, |b| {
        b.write_fmt(format_args!(
            "{}% Instanced",
            instanced_percent(
                draw_call_stats.total_draw_calls,
                draw_call_stats.instanced_draw_calls
            )
        ))
        .ok();
    }) | scope.update_live_text_fmt::<16, _>(STATS_TAG_GEO_BATCHED, |b| {
        b.write_fmt(format_args!("{}", draw_call_stats.batched_draw_calls))
            .ok();
    }) | scope.update_live_text_fmt::<16, _>(STATS_TAG_GEO_INSTANCED, |b| {
        b.write_fmt(format_args!("{}", draw_call_stats.instanced_draw_calls))
            .ok();
    }) | scope.update_live_text_fmt::<16, _>(STATS_TAG_GEO_COMPUTE, |b| {
        b.write_fmt(format_args!("{}", draw_call_stats.dispatched_compute))
            .ok();
    }) | scope.update_live_text_fmt::<16, _>(STATS_TAG_GEO_CULLED, |b| {
        b.write_fmt(format_args!("{}", draw_call_stats.culled_meshes))
            .ok();
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GEO_TRIS, |b| {
        write_compact_count(b, render_triangles);
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GEO_VERTS, |b| {
        write_compact_count(b, render_vertices);
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_GEO_ENTITIES, |b| {
        b.write_fmt(format_args!("{active_entities_count}")).ok();
    })
}

/// Updates VRAM allocation labels in-place without tree reconstruction.
pub fn update_vram_texts(scope: &mut UiScope<'_>, vram: &VramStats) -> bool {
    scope.update_live_text_fmt::<24, _>(STATS_TAG_VRAM_TEXTURES, |b| {
        b.write_fmt(format_args!("{:.1} MB", vram.texture_vram_mb))
            .ok();
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_VRAM_MESHES, |b| {
        b.write_fmt(format_args!("{:.1} MB", vram.mesh_index_vram_mb))
            .ok();
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_VRAM_UNIFORMS, |b| {
        b.write_fmt(format_args!("{:.1} MB", vram.dynamic_uniform_vram_mb))
            .ok();
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_VRAM_TARGETS, |b| {
        b.write_fmt(format_args!("{:.1} MB", vram.render_targets_vram_mb))
            .ok();
    }) | scope.update_live_text_fmt::<24, _>(STATS_TAG_VRAM_TOTAL, |b| {
        b.write_fmt(format_args!("{:.1} MB", vram.total_vram_mb))
            .ok();
    })
}

#[inline]
fn write_compact_count<const N: usize>(buf: &mut StackString<N>, count: u64) {
    if count >= 1_000_000 {
        buf.write_fmt(format_args!("{:.2}M", count as f64 / 1_000_000.0))
            .ok();
    } else if count >= 1_000 {
        buf.write_fmt(format_args!("{:.1}K", count as f64 / 1_000.0))
            .ok();
    } else {
        buf.write_fmt(format_args!("{count}")).ok();
    }
}
