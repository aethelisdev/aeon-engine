// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Viewport Clear & Display Settings Card Builder
//!
//! Exposes the 2D-active background clear color (`GraphicsSettings::environment_color`)
//! used by [`RenderState::render_2d_frame`] inside Preferences when running in 2D editor mode.

use ae_renderer::graphics_settings::GraphicsSettings;
use irisui::prelude::*;
use irisui::widgets::declarative::scope::PropertySliderOptions;

const DEFAULT_2D_CLEAR_RGB: [f32; 3] = [0.12, 0.35, 0.65];

/// Builds the 2D viewport clear background configuration card declaratively using [`UiScope`].
///
/// Mutates `graphics.environment_color` (`[0.0, 1.0]` sRGB channels), which directly feeds
/// the 2D viewport clear pass without touching hidden 3D skybox, shadow, or PBR settings.
pub fn build_viewport_2d_card(scope: &mut UiScope<'_>, graphics: &mut GraphicsSettings) {
    scope.collapsing_section(
        "graphics_2d_viewport",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PALETTE)),
        "2D Viewport Background",
        true,
        |body| {
            body.property_slider_with_options(
                "Background Red",
                &mut graphics.environment_color[0],
                PropertySliderOptions::new(0.0, 1.0, 0.01).with_format("{:.2}"),
            );
            body.property_slider_with_options(
                "Background Green",
                &mut graphics.environment_color[1],
                PropertySliderOptions::new(0.0, 1.0, 0.01).with_format("{:.2}"),
            );
            body.property_slider_with_options(
                "Background Blue",
                &mut graphics.environment_color[2],
                PropertySliderOptions::new(0.0, 1.0, 0.01)
                    .with_format("{:.2}")
                    .with_subtitle(
                        "sRGB clear color applied behind the 2D viewport grid and sprites",
                    ),
            );
            body.button("Reset Default Background").on_click(|| {
                graphics.environment_color = DEFAULT_2D_CLEAR_RGB;
            });
        },
    );
}
