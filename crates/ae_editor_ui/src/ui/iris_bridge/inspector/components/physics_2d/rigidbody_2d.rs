// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # RigidBody2D Component Inspector Card
//!
//! Declarative inspector view for [`ae_plugin_api::RigidBody2D`] exposing integration mode,
//! axis constraints, interpolation, damping, CCD, sleep thresholds, and optional mass overrides.

use ae_plugin_api::{InterpolationMode2D, RigidBody2D, RigidBodyType2D};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::common::{draw_opt_f32_row, draw_opt_vec2_row};
use crate::ui::iris_bridge::icons::ICON_GEAR;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;

const BODY_TYPE_LABELS: [&str; 4] = ["Dynamic", "Fixed", "KinematicVelocity", "KinematicPosition"];

const INTERPOLATION_LABELS: [&str; 3] = ["None", "Interpolate", "Extrapolate"];

#[inline]
#[must_use]
const fn body_type_to_index(bt: RigidBodyType2D) -> usize {
    match bt {
        RigidBodyType2D::Dynamic => 0,
        RigidBodyType2D::Fixed => 1,
        RigidBodyType2D::KinematicVelocity => 2,
        RigidBodyType2D::KinematicPosition => 3,
    }
}

#[inline]
#[must_use]
const fn index_to_body_type(idx: usize) -> RigidBodyType2D {
    match idx {
        1 => RigidBodyType2D::Fixed,
        2 => RigidBodyType2D::KinematicVelocity,
        3 => RigidBodyType2D::KinematicPosition,
        _ => RigidBodyType2D::Dynamic,
    }
}

#[inline]
#[must_use]
const fn interp_to_index(mode: InterpolationMode2D) -> usize {
    match mode {
        InterpolationMode2D::None => 0,
        InterpolationMode2D::Interpolate => 1,
        InterpolationMode2D::Extrapolate => 2,
    }
}

#[inline]
#[must_use]
const fn index_to_interp(idx: usize) -> InterpolationMode2D {
    match idx {
        1 => InterpolationMode2D::Interpolate,
        2 => InterpolationMode2D::Extrapolate,
        _ => InterpolationMode2D::None,
    }
}

fn draw_sleep_thresholds(sec: &mut UiScope<'_>, rb: &mut RigidBody2D) {
    if !rb.sleep_enabled {
        return;
    }
    fields::prop_f32(
        sec,
        "Sleep Linear Thr",
        &mut rb.sleep_linear_threshold,
        0.0..=100.0,
        0.01,
    );
    fields::prop_f32(
        sec,
        "Sleep Angular Thr",
        &mut rb.sleep_angular_threshold,
        0.0..=100.0,
        0.01,
    );
    fields::prop_f32(
        sec,
        "Sleep Delay (s)",
        &mut rb.sleep_time_until_sleep,
        0.0..=60.0,
        0.05,
    );
}

fn draw_constraints_and_sleep(sec: &mut UiScope<'_>, rb: &mut RigidBody2D) {
    fields::prop_bool_pair(
        sec,
        "Freeze Pos",
        "X",
        &mut rb.constraints.freeze_x,
        "Y",
        &mut rb.constraints.freeze_y,
    );
    fields::prop_bool(sec, "Freeze Rotation", &mut rb.constraints.freeze_rotation);
    sec.divider_themed();
    fields::prop_bool(sec, "Start Asleep", &mut rb.start_asleep);
    fields::prop_bool(sec, "Sleep Enabled", &mut rb.sleep_enabled);
    draw_sleep_thresholds(sec, rb);
}

fn draw_mass_overrides(sec: &mut UiScope<'_>, rb: &mut RigidBody2D) {
    draw_opt_f32_row(
        sec,
        "Override Mass",
        "Mass (kg)",
        &mut rb.mass_override,
        1.0,
        0.001..=1_000_000.0,
        0.1,
    );
    draw_opt_vec2_row(
        sec,
        "Override CoM",
        "Center of Mass",
        &mut rb.center_of_mass_override,
        [0.0, 0.0],
        0.05,
    );
    draw_opt_f32_row(
        sec,
        "Override Inertia",
        "Inertia",
        &mut rb.inertia_override,
        1.0,
        0.0001..=1_000_000.0,
        0.1,
    );
}

fn draw_rigidbody_2d_body(card: &mut UiScope<'_>, rb: &mut RigidBody2D) {
    fields::prop_combobox(
        card,
        "Body Type",
        body_type_to_index(rb.body_type),
        &BODY_TYPE_LABELS,
        &mut rb.body_type,
        index_to_body_type,
    );
    fields::prop_bool(card, "Simulated", &mut rb.simulated);
    fields::prop_combobox(
        card,
        "Interpolation",
        interp_to_index(rb.interpolation),
        &INTERPOLATION_LABELS,
        &mut rb.interpolation,
        index_to_interp,
    );
    fields::prop_f32(
        card,
        "Gravity Scale",
        &mut rb.gravity_scale,
        -100.0..=100.0,
        0.05,
    );
    fields::prop_f32(
        card,
        "Linear Drag",
        &mut rb.linear_damping,
        0.0..=1000.0,
        0.02,
    );
    fields::prop_f32(
        card,
        "Angular Drag",
        &mut rb.angular_damping,
        0.0..=1000.0,
        0.02,
    );
    fields::prop_bool(card, "Continuous (CCD)", &mut rb.ccd_enabled);
    fields::sub_foldout(
        card,
        "rb2d_constraints",
        "Constraints & Sleep",
        false,
        |s| draw_constraints_and_sleep(s, rb),
    );
    fields::sub_foldout(card, "rb2d_mass", "Mass Overrides", false, |s| {
        draw_mass_overrides(s, rb)
    });
}

/// Renders the declarative [`RigidBody2D`] inspector card if present on `entity`.
pub fn draw_rigidbody_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<RigidBody2D>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "RigidBody2DCard",
            "RigidBody2D",
            "RigidBody2D",
            "⚙",
            Color::rgba(0.22, 0.78, 0.96, 1.0),
        )
        .atlas_icon(ICON_GEAR),
        action_bus,
        draw_rigidbody_2d_body,
    );
}
