// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Post-Processing & Tonemapping Settings Card Builder
//!
//! Renders HDR-to-display tonemap curve, camera exposure, and multi-scale mip-chain bloom
//! controls declaratively using [`UiScope`].

use super::types::{BLOOM_BLEND_OPTIONS, TONEMAP_OPTIONS};
use crate::ui::iris_bridge::preferences::tabs::PREF_COMBO_LAYOUT;
use ae_renderer::graphics_settings::GraphicsSettings;
use irisui::prelude::*;
use irisui::widgets::declarative::scope::PropertySliderOptions;

const TONEMAP_LABELS: [&str; 4] = [
    "ACES Fitted",
    "AgX (Filmic)",
    "Neutral Exposure",
    "None (Linear)",
];
const BLOOM_BLEND_LABELS: [&str; 2] = ["Additive", "Energy Conserving"];

/// Builds the Post-Processing & Tonemapping card declaratively using [`UiScope`].
///
/// Exposes global camera exposure and tonemapping transfer curve independently of bloom toggle
/// state, plus soft-knee threshold, pyramid scatter, filter radius, clamp guard, and tint when
/// bloom is active.
pub fn build_post_processing_card(scope: &mut UiScope<'_>, graphics: &mut GraphicsSettings) {
    scope.collapsing_section(
        "graphics_pp",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SPARKLE)),
        "Post-Processing & Tonemapping",
        true,
        |body| {
            body.prop_combobox_mapped_styled(
                "Tonemap Curve",
                TONEMAP_OPTIONS
                    .iter()
                    .position(|&mode| mode == graphics.tonemap_mode)
                    .unwrap_or(0),
                &TONEMAP_LABELS,
                PREF_COMBO_LAYOUT,
                &mut graphics.tonemap_mode,
                |idx| {
                    TONEMAP_OPTIONS
                        .get(idx)
                        .copied()
                        .unwrap_or(TONEMAP_OPTIONS[0])
                },
            );

            body.property_slider_with_options(
                "Exposure",
                &mut graphics.exposure,
                PropertySliderOptions::new(0.05, 4.0, 0.05)
                    .with_format("{:.2}x")
                    .with_subtitle("Scene camera exposure multiplier applied before tonemapping"),
            );

            body.property_checkbox("Enable Auto-Exposure", &mut graphics.auto_exposure_enabled);
            body.when(graphics.auto_exposure_enabled, |ae_scope| {
                build_auto_exposure_rows(ae_scope, graphics);
            });

            body.property_checkbox("Enable Bloom", &mut graphics.bloom_enabled);

            body.when(graphics.bloom_enabled, |s| {
                build_bloom_tuning_rows(s, graphics);
            });
        },
    );
}

fn build_auto_exposure_rows(scope: &mut UiScope<'_>, graphics: &mut GraphicsSettings) {
    scope.property_slider_with_options(
        "Compensation (EV)",
        &mut graphics.auto_exposure_compensation_ev,
        PropertySliderOptions::new(-6.0, 6.0, 0.1)
            .with_format("{:.1} EV")
            .with_subtitle("Artistic EV bias layered on top of calibrated middle-gray luminance"),
    );
    scope.property_slider_with_options(
        "Min Luminance (EV)",
        &mut graphics.auto_exposure_min_ev,
        PropertySliderOptions::new(-12.0, 12.0, 0.25).with_format("{:.2} EV"),
    );
    scope.property_slider_with_options(
        "Max Luminance (EV)",
        &mut graphics.auto_exposure_max_ev,
        PropertySliderOptions::new(-4.0, 20.0, 0.25).with_format("{:.2} EV"),
    );
    scope.property_slider_with_options(
        "Histogram Low %",
        &mut graphics.auto_exposure_low_percent,
        PropertySliderOptions::new(0.0, 0.85, 0.02).with_format("{:.2}"),
    );
    scope.property_slider_with_options(
        "Histogram High %",
        &mut graphics.auto_exposure_high_percent,
        PropertySliderOptions::new(0.15, 1.0, 0.02).with_format("{:.2}"),
    );
    scope.property_slider_with_options(
        "Adapt Speed Up",
        &mut graphics.auto_exposure_speed_up,
        PropertySliderOptions::new(0.1, 20.0, 0.2)
            .with_format("{:.1} EV/s")
            .with_subtitle("Eye adaptation rate when stepping into bright sunlight"),
    );
    scope.property_slider_with_options(
        "Adapt Speed Down",
        &mut graphics.auto_exposure_speed_down,
        PropertySliderOptions::new(0.1, 20.0, 0.2)
            .with_format("{:.1} EV/s")
            .with_subtitle("Eye adaptation rate when entering dark interiors"),
    );
}

fn build_bloom_tuning_rows(scope: &mut UiScope<'_>, graphics: &mut GraphicsSettings) {
    scope.prop_combobox_mapped_styled(
        "Bloom Blend Mode",
        BLOOM_BLEND_OPTIONS
            .iter()
            .position(|&mode| mode == graphics.bloom_blend_mode)
            .unwrap_or(0),
        &BLOOM_BLEND_LABELS,
        PREF_COMBO_LAYOUT,
        &mut graphics.bloom_blend_mode,
        |idx| {
            BLOOM_BLEND_OPTIONS
                .get(idx)
                .copied()
                .unwrap_or(BLOOM_BLEND_OPTIONS[0])
        },
    );

    scope.property_slider_with_options(
        "Bloom Intensity",
        &mut graphics.bloom_intensity,
        PropertySliderOptions::new(0.0, 3.0, 0.02).with_format("{:.2}"),
    );
    scope.property_slider_with_options(
        "Threshold",
        &mut graphics.bloom_threshold,
        PropertySliderOptions::new(0.0, 5.0, 0.05)
            .with_format("{:.2}")
            .with_subtitle("Minimum luminance above which highlights feed the bloom pyramid"),
    );
    scope.property_slider_with_options(
        "Soft Knee",
        &mut graphics.bloom_knee,
        PropertySliderOptions::new(0.0, 1.0, 0.02)
            .with_format("{:.2}")
            .with_subtitle("Smoothness ratio around the extraction threshold"),
    );
    scope.property_slider_with_options(
        "Scatter (Spread)",
        &mut graphics.bloom_scatter,
        PropertySliderOptions::new(0.05, 1.0, 0.02)
            .with_format("{:.2}")
            .with_subtitle("Multi-mip progressive halo spread weight"),
    );
    scope.property_slider_with_options(
        "Filter Radius",
        &mut graphics.bloom_filter_radius,
        PropertySliderOptions::new(0.25, 3.0, 0.05)
            .with_format("{:.2} px")
            .with_subtitle("3x3 tent filter texel sampling radius"),
    );
    scope.property_slider_with_options(
        "HDR Clamp Max",
        &mut graphics.bloom_clamp_max,
        PropertySliderOptions::new(1.0, 256.0, 1.0)
            .with_format("{:.0}")
            .with_subtitle("Prefilter upper luminance guard against single-pixel fireflies"),
    );
    scope.property_slider_with_options(
        "Bloom Tint R",
        &mut graphics.bloom_tint[0],
        PropertySliderOptions::new(0.0, 2.0, 0.02).with_format("{:.2}"),
    );
    scope.property_slider_with_options(
        "Bloom Tint G",
        &mut graphics.bloom_tint[1],
        PropertySliderOptions::new(0.0, 2.0, 0.02).with_format("{:.2}"),
    );
    scope.property_slider_with_options(
        "Bloom Tint B",
        &mut graphics.bloom_tint[2],
        PropertySliderOptions::new(0.0, 2.0, 0.02).with_format("{:.2}"),
    );
}
