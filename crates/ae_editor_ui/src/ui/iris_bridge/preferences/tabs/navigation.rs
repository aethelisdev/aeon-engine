// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Navigation Preferences Tab
//!
//! Renders hardware-accelerated configuration cards for viewport camera flight speeds,
//! Shift boost multipliers, zoom curves, and orbit navigation declaratively using [`UiScope`].

use crate::ui::iris_bridge::icons::{ICON_COMPASS, ICON_SEARCH};
use ae_editor::editor_state::EditorConfig;
use irisui::prelude::*;
use irisui::widgets::declarative::scope::PropertySliderOptions;

struct NavInfoCardSpec {
    card_name: &'static str,
    title_name: &'static str,
    primary_name: &'static str,
    desc_name: &'static str,
    icon: [f32; 4],
    title: &'static str,
    primary: &'static str,
    desc: &'static str,
    bottom_margin: f32,
}

fn draw_nav_info_card(body: &mut UiScope<'_>, spec: &NavInfoCardSpec) {
    body.container_named(
        spec.card_name,
        Style::new()
            .flex_col()
            .background(Color::rgba(0.09, 0.10, 0.14, 0.85))
            .border(1.0, Color::rgba(0.18, 0.20, 0.28, 0.90))
            .border_radius(6.0)
            .padding_insets(Insets::new(10.0, 14.0, 10.0, 14.0))
            .margin_insets(Insets::new(0.0, 0.0, spec.bottom_margin, 0.0)),
        |card| {
            card.container(
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .gap(6.0)
                    .margin_insets(Insets::new(0.0, 0.0, 4.0, 0.0)),
                |hdr| {
                    hdr.icon(spec.icon, Color::rgba(0.82, 0.86, 0.94, 1.0), 14.0);
                    hdr.label_styled_passive(
                        spec.title_name,
                        spec.title,
                        12.5,
                        Color::rgba(1.0, 1.0, 1.0, 1.0),
                        TextAlign::Left,
                        Style::new(),
                    );
                },
            );
            card.label_styled_passive(
                spec.primary_name,
                spec.primary,
                11.5,
                Color::rgba(0.0, 0.85, 1.0, 1.0),
                TextAlign::Left,
                Style::new().margin_insets(Insets::new(0.0, 0.0, 4.0, 0.0)),
            );
            card.label_styled_passive(
                spec.desc_name,
                spec.desc,
                11.0,
                Color::rgba(0.65, 0.68, 0.76, 1.0),
                TextAlign::Left,
                Style::new(),
            );
        },
    );
}

/// Builds the Navigation preferences tab content declaratively using [`UiScope`].
pub fn build_navigation_tab(scope: &mut UiScope<'_>, editor_config: &mut EditorConfig) {
    scope.section_heading(
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_COMPASS)),
        "Navigation",
        "Configure camera movement speeds, zoom curves, and 3D viewport flight controls.",
    );

    scope.collapsing_section(
        "nav_speeds",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_ROCKET)),
        "Camera Flight Speeds",
        true,
        |body| {
        body.property_slider_with_options(
            "Base Fly Speed",
            &mut editor_config.camera_base_speed,
            PropertySliderOptions::new(0.5, 30.0, 0.2)
                .with_format("{:.1} m/s")
                .with_subtitle(
                    "Linear translation speed when flying through the 3D viewport holding Right Mouse Button and WASD.",
                ),
        );

        body.property_slider_with_options(
            "Shift Boost Multiplier",
            &mut editor_config.camera_shift_multiplier,
            PropertySliderOptions::new(1.0, 10.0, 0.1)
                .with_format("{:.1}x")
                .with_subtitle(
                    "Speed multiplier applied to base camera translation when holding the Shift key.",
                ),
        );

        body.property_slider_with_options(
            "Scroll Zoom Speed",
            &mut editor_config.camera_scroll_speed,
            PropertySliderOptions::new(0.2, 5.0, 0.05)
                .with_format("{:.2}x")
                .with_subtitle(
                    "Exponential zoom sensitivity multiplier when rotating the mouse scroll wheel.",
                ),
        );
    });

    scope.collapsing_section(
        "nav_orbit",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_REFRESH)),
        "Orbit & Viewport Orientation",
        true,
        |body| {
            draw_nav_info_card(
                body,
                &NavInfoCardSpec {
                    card_name: "NavInfoCard",
                    title_name: "NavOrbitTitle",
                    primary_name: "NavOrbitPrimary",
                    desc_name: "NavOrbitDesc",
                    icon: ICON_COMPASS,
                    title: "Viewport Orbit Mode",
                    primary: "Turntable (Z-up aligned)",
                    desc: "Maintains stable orbital rotation without unconstrained roll deviation.",
                    bottom_margin: 10.0,
                },
            );
            draw_nav_info_card(
                body,
                &NavInfoCardSpec {
                    card_name: "NavZoomCard",
                    title_name: "NavZoomTitle",
                    primary_name: "NavZoomPrimary",
                    desc_name: "NavZoomDesc",
                    icon: ICON_SEARCH,
                    title: "Zoom Acceleration",
                    primary: "Smooth Exponential Distance Scaling",
                    desc: "Scales zoom step distance smoothly relative to focal target distance.",
                    bottom_margin: 0.0,
                },
            );
        },
    );
}
