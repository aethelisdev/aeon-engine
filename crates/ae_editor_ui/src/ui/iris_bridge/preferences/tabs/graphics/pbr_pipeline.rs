// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # PBR Pipeline Presets, Feature Switches & Screen-Space Lighting Settings
//!
//! Renders declarative [`UiScope`] preference cards controlling global [`PbrRenderConfig`]
//! presets (`UltraPhotoreal`, `BalancedPbr`, `StylizedLightweight`, `MobileFast`), quality tiers,
//! Split-Sum IBL, optional BSDF lobes, GTAO, Hi-Z SSR, and volumetric god rays.

use super::types::{IBL_RESOLUTION_OPTIONS, PBR_QUALITY_TIER_OPTIONS, RENDER_PRESET_OPTIONS};
use crate::ui::iris_bridge::preferences::tabs::PREF_COMBO_LAYOUT;
use ae_renderer::graphics_settings::{GraphicsSettings, PbrRenderConfig};
use irisui::prelude::*;
use irisui::widgets::declarative::scope::{ComboBoxMapConfig, PropertySliderOptions};

const PRESET_LABELS: [&str; 5] = [
    "Balanced PBR (Default)",
    "Ultra Photoreal",
    "Stylized Lightweight",
    "Mobile Fast",
    "Custom",
];
const TIER_LABELS: [&str; 5] = [
    "Ultra (Full Pipeline)",
    "High (Standard PBR)",
    "Medium (Core + AA)",
    "Low (Lightweight)",
    "Stylized (Direct)",
];
const IBL_RES_LABELS: [&str; 3] = ["64 px (Mobile)", "128 px (Balanced)", "256 px (High)"];
const GTAO_STEP_LABELS: [&str; 4] = ["4 Steps", "8 Steps", "12 Steps", "16 Steps"];
const GTAO_STEP_VALUES: [u32; 4] = [4, 8, 12, 16];
const SSR_STEP_LABELS: [&str; 4] = ["24 Steps", "48 Steps", "64 Steps", "96 Steps"];
const SSR_STEP_VALUES: [u32; 4] = [24, 48, 64, 96];
const VOL_STEP_LABELS: [&str; 4] = ["16 Steps", "24 Steps", "32 Steps", "48 Steps"];
const VOL_STEP_VALUES: [u32; 4] = [16, 24, 32, 48];

#[inline]
fn active_preset_index(cfg: &PbrRenderConfig) -> usize {
    RENDER_PRESET_OPTIONS
        .iter()
        .position(|&preset| *cfg == PbrRenderConfig::from_preset(preset))
        .unwrap_or(4)
}

#[inline]
fn discrete_step_index(val: u32, choices: &[u32; 4]) -> usize {
    choices
        .iter()
        .enumerate()
        .min_by_key(|&(_, &c)| val.abs_diff(c))
        .map_or(1, |(i, _)| i)
}

/// Builds the PBR Pipeline Preset, Quality Tier, IBL, and Surface Feature toggle card.
pub fn build_pbr_pipeline_card(scope: &mut UiScope<'_>, graphics: &mut GraphicsSettings) {
    scope.collapsing_section(
        "graphics_pbr",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PALETTE)),
        "PBR Pipeline, Presets & IBL",
        true,
        |body| {
            body.prop_combobox_mapped_styled_on_change(
                ComboBoxMapConfig::new(
                    "Render Preset",
                    active_preset_index(&graphics.pbr),
                    &PRESET_LABELS,
                )
                .with_layout(PREF_COMBO_LAYOUT),
                &mut graphics.pbr,
                |idx| {
                    RENDER_PRESET_OPTIONS
                        .get(idx)
                        .copied()
                        .map_or_else(PbrRenderConfig::default, PbrRenderConfig::from_preset)
                },
                |_updated| {},
            );

            body.prop_combobox_mapped_styled(
                "Quality Tier",
                PBR_QUALITY_TIER_OPTIONS
                    .iter()
                    .position(|&t| t == graphics.pbr.quality_tier)
                    .unwrap_or(1),
                &TIER_LABELS,
                PREF_COMBO_LAYOUT,
                &mut graphics.pbr.quality_tier,
                |idx| {
                    PBR_QUALITY_TIER_OPTIONS
                        .get(idx)
                        .copied()
                        .unwrap_or(PBR_QUALITY_TIER_OPTIONS[1])
                },
            );

            body.property_checkbox("Enable Split-Sum IBL", &mut graphics.pbr.ibl_enabled);
            body.when(graphics.pbr.ibl_enabled, |ibl_scope| {
                ibl_scope.property_slider_with_options(
                    "IBL Intensity",
                    &mut graphics.pbr.ibl_intensity,
                    PropertySliderOptions::new(0.0, 4.0, 0.05).with_format("{:.2}"),
                );
                ibl_scope.prop_combobox_mapped_styled(
                    "IBL Resolution",
                    IBL_RESOLUTION_OPTIONS
                        .iter()
                        .position(|&r| r == graphics.pbr.ibl_resolution)
                        .unwrap_or(1),
                    &IBL_RES_LABELS,
                    PREF_COMBO_LAYOUT,
                    &mut graphics.pbr.ibl_resolution,
                    |idx| {
                        IBL_RESOLUTION_OPTIONS
                            .get(idx)
                            .copied()
                            .unwrap_or(IBL_RESOLUTION_OPTIONS[1])
                    },
                );
            });

            body.property_checkbox("Normal Mapping", &mut graphics.pbr.normal_mapping_enabled);
            body.property_checkbox("Detail Maps (RNM)", &mut graphics.pbr.detail_maps_enabled);
            body.property_checkbox("Anisotropy GGX", &mut graphics.pbr.anisotropy_enabled);
            body.property_checkbox("Specular AA", &mut graphics.pbr.specular_aa_enabled);
            body.property_checkbox(
                "Multi-Scattering Energy",
                &mut graphics.pbr.multi_scattering_enabled,
            );
            body.property_checkbox(
                "Advanced Lobes (Coat / SSS / Cloth)",
                &mut graphics.pbr.advanced_lobes_enabled,
            );
        },
    );
}

/// Builds the screen-space GTAO, Hi-Z SSR, and volumetric fog tuning card.
pub fn build_screen_space_lighting_card(scope: &mut UiScope<'_>, graphics: &mut GraphicsSettings) {
    scope.collapsing_section(
        "graphics_ssgi",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_FOG)),
        "Screen-Space AO, SSR & Volumetrics",
        true,
        |body| {
            body.property_checkbox("Enable GTAO Contact AO", &mut graphics.pbr.gtao_enabled);
            body.when(graphics.pbr.gtao_enabled, |gtao| {
                gtao.property_slider_with_options(
                    "GTAO Radius",
                    &mut graphics.pbr.gtao_radius,
                    PropertySliderOptions::new(0.1, 8.0, 0.05).with_format("{:.2} m"),
                );
                gtao.property_slider_with_options(
                    "GTAO Intensity",
                    &mut graphics.pbr.gtao_intensity,
                    PropertySliderOptions::new(0.0, 2.0, 0.05).with_format("{:.2}"),
                );
                gtao.prop_combobox_mapped_styled(
                    "GTAO Steps",
                    discrete_step_index(graphics.pbr.gtao_steps, &GTAO_STEP_VALUES),
                    &GTAO_STEP_LABELS,
                    PREF_COMBO_LAYOUT,
                    &mut graphics.pbr.gtao_steps,
                    |idx| GTAO_STEP_VALUES.get(idx).copied().unwrap_or(8),
                );
            });

            body.property_checkbox(
                "Enable Hi-Z Screen-Space Reflections",
                &mut graphics.pbr.ssr_enabled,
            );
            body.when(graphics.pbr.ssr_enabled, |ssr| {
                ssr.property_slider_with_options(
                    "SSR Max Roughness",
                    &mut graphics.pbr.ssr_max_roughness,
                    PropertySliderOptions::new(0.05, 1.0, 0.02).with_format("{:.2}"),
                );
                ssr.property_slider_with_options(
                    "SSR Intensity",
                    &mut graphics.pbr.ssr_intensity,
                    PropertySliderOptions::new(0.0, 2.0, 0.05).with_format("{:.2}"),
                );
                ssr.prop_combobox_mapped_styled(
                    "SSR Ray Steps",
                    discrete_step_index(graphics.pbr.ssr_max_steps, &SSR_STEP_VALUES),
                    &SSR_STEP_LABELS,
                    PREF_COMBO_LAYOUT,
                    &mut graphics.pbr.ssr_max_steps,
                    |idx| SSR_STEP_VALUES.get(idx).copied().unwrap_or(48),
                );
            });

            body.property_checkbox(
                "Enable Volumetric Fog & God Rays",
                &mut graphics.pbr.volumetric_fog_enabled,
            );
            body.when(graphics.pbr.volumetric_fog_enabled, |vol| {
                vol.property_slider_with_options(
                    "Volumetric Density",
                    &mut graphics.pbr.volumetric_density,
                    PropertySliderOptions::new(0.0, 0.25, 0.002).with_format("{:.3}"),
                );
                vol.property_slider_with_options(
                    "Phase Anisotropy (g)",
                    &mut graphics.pbr.volumetric_anisotropy,
                    PropertySliderOptions::new(-0.85, 0.85, 0.02).with_format("{:.2}"),
                );
                vol.property_slider_with_options(
                    "God Rays Intensity",
                    &mut graphics.pbr.god_rays_intensity,
                    PropertySliderOptions::new(0.0, 4.0, 0.05).with_format("{:.2}"),
                );
                vol.prop_combobox_mapped_styled(
                    "Raymarch Steps",
                    discrete_step_index(graphics.pbr.volumetric_steps, &VOL_STEP_VALUES),
                    &VOL_STEP_LABELS,
                    PREF_COMBO_LAYOUT,
                    &mut graphics.pbr.volumetric_steps,
                    |idx| VOL_STEP_VALUES.get(idx).copied().unwrap_or(24),
                );
            });
        },
    );
}
