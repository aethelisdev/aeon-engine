// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Performance Stats & Telemetry Panel Orchestrator
//!
//! Assembles the root panel container, scrollable telemetry viewport, and
//! individual telemetry cards purely using [`UiScope`] and percentage-flex cards.

use super::cpu_breakdown::{build_cpu_breakdown_content, update_cpu_breakdown_texts};
use super::gpu_breakdown::{build_gpu_breakdown_content_for_mode, update_gpu_breakdown_texts};
use super::graph::{build_frame_pacing_content, refresh_live_oscilloscope};
use super::metrics::{
    build_scene_geometry_content, build_vram_breakdown_content, update_scene_geometry_texts,
    update_vram_texts,
};
use super::overlays::{ViewportOverlaySettings, build_viewport_overlays_content};
use super::script_breakdown::{
    build_script_budget_content, script_budget_structural_digest, update_script_budget_texts,
};
use super::types::{STATS_TAG_VIEWPORT, StatsPanelState};
use crate::ui::panel_layout::PanelId;
use crate::ui::panel_registry::EditorPanelContext;
use crate::ui::types::{EditorTelemetrySnapshot, EngineUiAction};
use ae_scripting::ScriptBudgetSnapshot;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

impl StatsPanelState {
    /// Draws the Performance Stats & Telemetry profiler panel directly inside the active dock leaf.
    pub(crate) fn draw_panel(&mut self, scope: &mut UiScope<'_>, ctx: &mut EditorPanelContext<'_>) {
        build_stats_panel(
            scope,
            ctx.data.telemetry,
            ctx.data.scripting.budget,
            (ctx.data.gpu_adapter_name, ctx.data.gpu_backend),
            ctx.data.world.len() as usize,
            ViewportOverlaySettings {
                wireframe_enabled: ctx.data.editor_state.wireframe_enabled,
                grid_enabled: ctx.data.editor_state.grid_enabled,
                show_all_colliders: ctx.data.editor_state.show_all_colliders,
                is_2d_mode: ctx.data.is_2d_mode,
            },
            ctx.action_bus,
        );
        self.frame_ring_buffer = Some(ctx.data.telemetry.frame_pacing);
        self.last_script_digest = script_budget_structural_digest(ctx.data.scripting.budget);
    }

    /// Performs in-place oscilloscope waveform and CPU/GPU/script/geometry/VRAM telemetry refreshes on scheduled ticks.
    pub(crate) fn refresh_panel(
        &mut self,
        scope: &mut UiScope<'_>,
        ctx: &mut EditorPanelContext<'_>,
    ) {
        if script_budget_structural_digest(ctx.data.scripting.budget) != self.last_script_digest {
            self.last_script_digest = script_budget_structural_digest(ctx.data.scripting.budget);
            ctx.notifier.tag_redraw(PanelId::Stats);
        }
        if refresh_live_oscilloscope(
            scope,
            &ctx.data.telemetry.frame_pacing,
            &ctx.data.telemetry.frame_pacing_stats,
        ) | update_cpu_breakdown_texts(scope, &ctx.data.telemetry.cpu_timings)
            | update_script_budget_texts(scope, ctx.data.scripting.budget)
            | update_gpu_breakdown_texts(
                scope,
                &ctx.data.telemetry.pass_recording_timings,
                &ctx.data.telemetry.gpu_timings,
            )
            | update_scene_geometry_texts(
                scope,
                &ctx.data.telemetry.draw_call_stats,
                ctx.data.telemetry.render_triangles,
                ctx.data.telemetry.render_vertices,
                ctx.data.world.len() as usize,
            )
            | update_vram_texts(scope, &ctx.data.telemetry.vram_stats)
        {
            self.frame_ring_buffer = Some(ctx.data.telemetry.frame_pacing);
        }
    }
}

/// Builds the complete Performance Stats & Telemetry panel tree purely using [`UiScope`].
pub fn build_stats_panel(
    scope: &mut UiScope<'_>,
    telemetry: &EditorTelemetrySnapshot,
    script_budget: &ScriptBudgetSnapshot,
    (gpu_adapter_name, gpu_backend): (&str, &str),
    active_entities_count: usize,
    overlays: ViewportOverlaySettings,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.scroll_area("StatsViewport", STATS_TAG_VIEWPORT, None, |vp_scope| {
        vp_scope.telemetry_card(
            crate::ui::iris_bridge::icons::ICON_STATS,
            "Frame Pacing & Stutter Analyzer",
            |card_scope| {
                build_frame_pacing_content(
                    card_scope,
                    &telemetry.frame_pacing,
                    &telemetry.frame_pacing_stats,
                );
            },
        );
        vp_scope.telemetry_card(
            crate::ui::iris_bridge::icons::ICON_CLOCK,
            "CPU Thread & Synchronization",
            |card_scope| {
                build_cpu_breakdown_content(card_scope, &telemetry.cpu_timings);
            },
        );
        vp_scope.telemetry_card(
            crate::ui::iris_bridge::icons::ICON_SCRIPT,
            "Scripting Budget (Per-File)",
            |card_scope| {
                build_script_budget_content(card_scope, script_budget);
            },
        );
        vp_scope.telemetry_card(
            crate::ui::iris_bridge::icons::ICON_LIGHTNING,
            "GPU Render Passes",
            |card_scope| {
                build_gpu_breakdown_content_for_mode(
                    card_scope,
                    &telemetry.pass_recording_timings,
                    &telemetry.gpu_timings,
                    gpu_adapter_name,
                    gpu_backend,
                    overlays.is_2d_mode,
                );
            },
        );
        if !overlays.is_2d_mode {
            vp_scope.telemetry_card(
                crate::ui::iris_bridge::icons::ICON_SET_SQUARE,
                "Scene & Geometry Metrics",
                |card_scope| {
                    build_scene_geometry_content(
                        card_scope,
                        &telemetry.draw_call_stats,
                        telemetry.render_triangles,
                        telemetry.render_vertices,
                        active_entities_count,
                    );
                },
            );
        }
        vp_scope.telemetry_card(
            crate::ui::iris_bridge::icons::ICON_SAVE,
            "Video RAM & Memory Allocations",
            |card_scope| {
                build_vram_breakdown_content(card_scope, &telemetry.vram_stats);
            },
        );
        vp_scope.telemetry_card(
            crate::ui::iris_bridge::icons::ICON_SLIDERS,
            "Viewport Overlays",
            |card_scope| {
                build_viewport_overlays_content(card_scope, overlays, action_bus);
            },
        );
    });
}
