// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Graphics Preferences Tab Panel Builder
//!
//! Orchestrates the rendering of Shadows, Performance, Anti-Aliasing, Post-Processing,
//! Environment & Sky, and Procedural Clouds preference cards declaratively using [`UiScope`].

use super::environment::build_environment_card;
use super::pbr_pipeline::{build_pbr_pipeline_card, build_screen_space_lighting_card};
use super::performance::{build_aa_card_for_mode, build_perf_card};
use super::post_processing::build_post_processing_card;
use super::shadows::build_shadows_card;
use super::viewport_2d::build_viewport_2d_card;
use ae_renderer::graphics_settings::GraphicsSettings;
use irisui::prelude::*;

/// Builds the complete 3D Graphics preferences tab content declaratively using [`UiScope`].
pub fn build_graphics_tab(scope: &mut UiScope<'_>, graphics: &mut GraphicsSettings) {
    build_graphics_tab_for_mode(scope, graphics, false);
}

/// Builds the Graphics preferences tab filtered for `is_2d_mode`:
/// exposes framerate pacing, overlay MSAA, and 2D viewport background clear color in 2D mode
/// while hiding 3D-only PBR, shadows, HDR post-processing, and atmospheric sky controls.
pub fn build_graphics_tab_for_mode(
    scope: &mut UiScope<'_>,
    graphics: &mut GraphicsSettings,
    is_2d_mode: bool,
) {
    scope.section_heading(
        Some(UiIcon::Atlas(if is_2d_mode {
            crate::ui::iris_bridge::icons::ICON_IMAGE
        } else {
            crate::ui::iris_bridge::icons::ICON_MATERIAL
        })),
        if is_2d_mode {
            "2D Graphics Settings"
        } else {
            "Graphics Settings"
        },
        if is_2d_mode {
            "Configure framerate limits, editor overlay anti-aliasing, and 2D viewport clear background."
        } else {
            "Configure PBR quality presets, IBL, GTAO/SSR/Volumetrics, shadows, tonemapping, and sky."
        },
    );

    if is_2d_mode {
        build_perf_card(scope, graphics);
        build_aa_card_for_mode(scope, graphics, true);
        build_viewport_2d_card(scope, graphics);
        return;
    }

    build_pbr_pipeline_card(scope, graphics);
    build_screen_space_lighting_card(scope, graphics);
    build_shadows_card(scope, graphics);
    build_perf_card(scope, graphics);
    build_aa_card_for_mode(scope, graphics, false);
    build_post_processing_card(scope, graphics);
    build_environment_card(scope, graphics);
}
