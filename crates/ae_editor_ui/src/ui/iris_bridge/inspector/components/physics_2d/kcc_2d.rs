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
use crate::ui::iris_bridge::icons::ICON_RUNNER;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;

fn write_kcc_live_summary(b: &mut StackString<80>, kcc: &CharacterController2D) {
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
}

fn draw_kcc_step_section(sec: &mut UiScope<'_>, kcc: &mut CharacterController2D) {
    fields::prop_f32(
        sec,
        "Autostep Height",
        &mut kcc.autostep_max_height,
        0.0..=5.0,
        0.01,
    );
    fields::prop_f32(
        sec,
        "Autostep Width",
        &mut kcc.autostep_min_width,
        0.0..=5.0,
        0.01,
    );
    fields::prop_bool(sec, "Autostep Dynamic", &mut kcc.autostep_include_dynamic);
    fields::prop_bool(sec, "Push Dynamic", &mut kcc.push_dynamic_bodies);
    if kcc.push_dynamic_bodies {
        fields::prop_f32(sec, "Push Mass", &mut kcc.push_mass, 0.1..=100_000.0, 0.5);
    }
    fields::prop_f32(
        sec,
        "Normal Nudge",
        &mut kcc.normal_nudge_factor,
        0.0..=0.1,
        0.0001,
    );
    draw_layer_mask_row(sec, "Ground Mask", &mut kcc.ground_layer_mask);
}

fn draw_kcc_live_pills(r: &mut UiScope<'_>, kcc: &CharacterController2D) {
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
    if kcc.ceiling_blocked {
        r.status_badge("Ceiling Hit", Color::rgba(0.95, 0.58, 0.25, 1.0));
    }
}

fn draw_kcc_live_section(sec: &mut UiScope<'_>, kcc: &CharacterController2D) {
    sec.row_with()
        .gap(6.0)
        .show(|r| draw_kcc_live_pills(r, kcc));
    sec.text_colored_fmt(sec.theme().text_muted, |b| write_kcc_live_summary(b, kcc));
}

fn draw_kcc_2d_body(card: &mut UiScope<'_>, kcc: &mut CharacterController2D) {
    fields::prop_f32(
        card,
        "Half Height",
        &mut kcc.half_height,
        0.01..=100.0,
        0.02,
    );
    fields::prop_f32(card, "Radius", &mut kcc.radius, 0.01..=100.0, 0.02);
    fields::prop_f32(
        card,
        "Max Climb Slope",
        &mut kcc.max_slope_climb_deg,
        0.0..=89.0,
        0.5,
    );
    fields::prop_f32(
        card,
        "Min Slide Slope",
        &mut kcc.min_slope_slide_deg,
        0.0..=90.0,
        0.5,
    );
    fields::prop_f32(
        card,
        "Snap To Ground",
        &mut kcc.snap_to_ground,
        0.0..=10.0,
        0.01,
    );
    fields::prop_f32(
        card,
        "Corner Correct",
        &mut kcc.corner_correction_distance,
        0.0..=2.0,
        0.01,
    );
    fields::prop_f32(card, "Skin Width", &mut kcc.skin_width, 0.001..=0.5, 0.002);
    fields::sub_foldout(card, "kcc2d_step", "Autostep & Dynamic Push", false, |s| {
        draw_kcc_step_section(s, kcc)
    });
    fields::sub_foldout(card, "kcc2d_live", "Runtime KCC Telemetry", true, |s| {
        draw_kcc_live_section(s, kcc)
    });
}

/// Renders the declarative [`CharacterController2D`] inspector card if present on `entity`.
pub fn draw_character_controller_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<CharacterController2D>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "CharacterController2DCard",
            "CharacterController2D",
            "CharacterController2D",
            "🏃",
            Color::rgba(0.95, 0.55, 0.32, 1.0),
        )
        .atlas_icon(ICON_RUNNER),
        action_bus,
        draw_kcc_2d_body,
    );
}
