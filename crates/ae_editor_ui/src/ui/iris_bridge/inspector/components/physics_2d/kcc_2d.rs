// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # CharacterController2D Component Inspector Card
//!
//! Declarative inspector view for [`ae_plugin_api::CharacterController2D`] exposing
//! capsule dimensions, slope limits, autostep, dynamic body push, corner correction,
//! and live grounded / coyote-time / ceiling / ground-normal diagnostics.

use ae_plugin_api::CharacterController2D;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::common::draw_layer_mask_row;
use crate::ui::iris_bridge::icons::ICON_PLUS;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_with;
use crate::ui::types::EngineUiAction;

/// Renders the declarative [`CharacterController2D`] inspector card if present on `entity`.
pub fn draw_character_controller_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_with::<CharacterController2D>(
        scope,
        world,
        entity,
        "CharacterController2D",
        action_bus,
        |s, kcc| {
            s.card_panel("CharacterController2DCard", |card| {
                card.card_header_desc(
                    CardHeaderDescriptor::new("CharacterController2D")
                        .icon("🏃")
                        .atlas_icon(ICON_PLUS)
                        .color(Color::rgba(0.95, 0.55, 0.32, 1.0))
                        .action("×", UiScope::action_tag("CharacterController2D")),
                );
                card.prop_f32("Half Height:", &mut kcc.half_height, 0.01..=100.0, 0.02);
                card.prop_f32("Radius:", &mut kcc.radius, 0.01..=100.0, 0.02);
                card.prop_f32(
                    "Max Climb Slope:",
                    &mut kcc.max_slope_climb_deg,
                    0.0..=89.0,
                    0.5,
                );
                card.prop_f32(
                    "Min Slide Slope:",
                    &mut kcc.min_slope_slide_deg,
                    0.0..=90.0,
                    0.5,
                );
                card.prop_f32("Snap To Ground:", &mut kcc.snap_to_ground, 0.0..=10.0, 0.01);
                card.prop_f32(
                    "Corner Correct:",
                    &mut kcc.corner_correction_distance,
                    0.0..=2.0,
                    0.01,
                );
                card.prop_f32("Skin Width:", &mut kcc.skin_width, 0.001..=0.5, 0.002);

                card.collapsing_section("kcc2d_step", "Autostep & Dynamic Push", false, |sec| {
                    sec.prop_f32(
                        "Autostep Height:",
                        &mut kcc.autostep_max_height,
                        0.0..=5.0,
                        0.01,
                    );
                    sec.prop_f32(
                        "Autostep Width:",
                        &mut kcc.autostep_min_width,
                        0.0..=5.0,
                        0.01,
                    );
                    sec.prop_bool("Autostep Dynamic:", &mut kcc.autostep_include_dynamic);
                    sec.prop_bool("Push Dynamic Bodies:", &mut kcc.push_dynamic_bodies);
                    sec.when(kcc.push_dynamic_bodies, |ps| {
                        ps.prop_f32("Push Mass:", &mut kcc.push_mass, 0.1..=100_000.0, 0.5);
                    });
                    sec.prop_f32(
                        "Normal Nudge:",
                        &mut kcc.normal_nudge_factor,
                        0.0..=0.1,
                        0.0001,
                    );
                    draw_layer_mask_row(sec, "Ground Mask:", &mut kcc.ground_layer_mask);
                });

                card.collapsing_section("kcc2d_live", "Runtime KCC Telemetry", true, |sec| {
                    sec.row_with().gap(6.0).show(|r| {
                        r.status_badge(
                            if kcc.is_grounded {
                                "Grounded"
                            } else {
                                "Airborne"
                            },
                            if kcc.is_grounded {
                                Color::rgba(0.26, 0.85, 0.45, 1.0)
                            } else {
                                Color::rgba(0.45, 0.50, 0.58, 1.0)
                            },
                        );
                        r.when(kcc.ceiling_blocked, |cs| {
                            cs.status_badge("Ceiling Hit", Color::rgba(0.95, 0.58, 0.25, 1.0));
                        });
                    });
                    sec.text_colored_fmt(sec.theme().text_muted, |b: &mut StackString<80>| {
                        _ = std::fmt::Write::write_fmt(
                            b,
                            format_args!(
                                "Coyote: {:.3}s · DropTimer: {:.2}s · Normal: ({:.2}, {:.2})",
                                kcc.time_since_grounded,
                                kcc.drop_through_timer,
                                kcc.ground_normal[0],
                                kcc.ground_normal[1]
                            ),
                        );
                    });
                });
            });
        },
    );
}
