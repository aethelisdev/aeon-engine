// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Effector2D Component Inspector Card
//!
//! Declarative inspector view for all 5 [`ae_plugin_api::EffectorKind2D`] modes
//! (`AreaForce`, `PointGravity`, `Buoyancy`, `PlatformOneWay`, `SurfaceConveyor`).

use ae_plugin_api::{Effector2D, EffectorKind2D, PointForceMode2D};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::common::draw_layer_mask_row;
use crate::ui::iris_bridge::icons::ICON_WORLD;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::types::EngineUiAction;

const EFFECTOR_KIND_LABELS: [&str; 5] = [
    "AreaForce",
    "PointGravity",
    "Buoyancy",
    "PlatformOneWay",
    "SurfaceConveyor",
];

const POINT_FORCE_MODE_LABELS: [&str; 3] = ["Constant", "InverseLinear", "InverseSquare"];

#[inline]
#[must_use]
const fn effector_kind_to_index(kind: &EffectorKind2D) -> usize {
    match kind {
        EffectorKind2D::AreaForce { .. } => 0,
        EffectorKind2D::PointGravity { .. } => 1,
        EffectorKind2D::Buoyancy { .. } => 2,
        EffectorKind2D::PlatformOneWay { .. } => 3,
        EffectorKind2D::SurfaceConveyor { .. } => 4,
    }
}

#[must_use]
const fn default_effector_kind_for_index(idx: usize) -> EffectorKind2D {
    match idx {
        0 => EffectorKind2D::AreaForce {
            direction: [0.0, 1.0],
            magnitude: 20.0,
            force_angle_global: false,
            linear_drag: 1.0,
            angular_drag: 0.2,
        },
        1 => EffectorKind2D::PointGravity {
            force_mode: PointForceMode2D::InverseLinear,
            distance_scale: 1.0,
            force_magnitude: -25.0,
            linear_drag: 0.5,
            angular_drag: 0.1,
        },
        2 => EffectorKind2D::Buoyancy {
            surface_level_y: 0.0,
            density: 1.5,
            linear_drag: 2.0,
            angular_drag: 1.0,
            flow_angle_deg: 0.0,
            flow_magnitude: 0.0,
        },
        4 => EffectorKind2D::SurfaceConveyor {
            speed: 3.0,
            max_force: 100.0,
            surface_scale: 1.0,
        },
        _ => EffectorKind2D::PlatformOneWay {
            surface_arc_deg: 180.0,
            rotational_offset_deg: 0.0,
            allow_drop_through: true,
            penetration_skin: 0.02,
            use_side_friction: false,
            use_side_bounce: false,
            use_one_way_grouping: false,
        },
    }
}

#[inline]
#[must_use]
const fn point_force_mode_to_index(mode: PointForceMode2D) -> usize {
    match mode {
        PointForceMode2D::Constant => 0,
        PointForceMode2D::InverseLinear => 1,
        PointForceMode2D::InverseSquare => 2,
    }
}

#[inline]
#[must_use]
const fn index_to_point_force_mode(idx: usize) -> PointForceMode2D {
    match idx {
        1 => PointForceMode2D::InverseLinear,
        2 => PointForceMode2D::InverseSquare,
        _ => PointForceMode2D::Constant,
    }
}

fn draw_effector_kind_fields(scope: &mut UiScope<'_>, kind: &mut EffectorKind2D) {
    match kind {
        EffectorKind2D::AreaForce {
            direction,
            magnitude,
            force_angle_global,
            linear_drag,
            angular_drag,
        } => {
            fields::prop_vec2_xy(scope, "Direction", direction, 0.02);
            fields::prop_f32(scope, "Magnitude", magnitude, -100_000.0..=100_000.0, 0.25);
            fields::prop_bool(scope, "Global Angle", force_angle_global);
            fields::prop_f32(scope, "Linear Drag", linear_drag, 0.0..=1000.0, 0.05);
            fields::prop_f32(scope, "Angular Drag", angular_drag, 0.0..=1000.0, 0.05);
        }
        EffectorKind2D::PointGravity {
            force_mode,
            distance_scale,
            force_magnitude,
            linear_drag,
            angular_drag,
        } => {
            fields::prop_combobox(
                scope,
                "Force Mode",
                point_force_mode_to_index(*force_mode),
                &POINT_FORCE_MODE_LABELS,
                force_mode,
                index_to_point_force_mode,
            );
            fields::prop_f32(scope, "Distance Scale", distance_scale, 0.01..=1000.0, 0.05);
            fields::prop_f32(
                scope,
                "Force Magnitude",
                force_magnitude,
                -100_000.0..=100_000.0,
                0.5,
            );
            fields::prop_f32(scope, "Linear Drag", linear_drag, 0.0..=1000.0, 0.05);
            fields::prop_f32(scope, "Angular Drag", angular_drag, 0.0..=1000.0, 0.05);
        }
        EffectorKind2D::Buoyancy {
            surface_level_y,
            density,
            linear_drag,
            angular_drag,
            flow_angle_deg,
            flow_magnitude,
        } => {
            fields::prop_f32(
                scope,
                "Surface Level Y",
                surface_level_y,
                -10_000.0..=10_000.0,
                0.05,
            );
            fields::prop_f32(scope, "Fluid Density", density, 0.0..=1000.0, 0.05);
            fields::prop_f32(scope, "Linear Drag", linear_drag, 0.0..=1000.0, 0.05);
            fields::prop_f32(scope, "Angular Drag", angular_drag, 0.0..=1000.0, 0.05);
            fields::prop_f32(
                scope,
                "Flow Angle (deg)",
                flow_angle_deg,
                -180.0..=180.0,
                1.0,
            );
            fields::prop_f32(scope, "Flow Speed", flow_magnitude, -1000.0..=1000.0, 0.1);
        }
        EffectorKind2D::PlatformOneWay {
            surface_arc_deg,
            rotational_offset_deg,
            allow_drop_through,
            penetration_skin,
            use_side_friction,
            use_side_bounce,
            use_one_way_grouping,
        } => {
            fields::prop_f32(
                scope,
                "Surface Arc (deg)",
                surface_arc_deg,
                1.0..=360.0,
                1.0,
            );
            fields::prop_f32(
                scope,
                "Rot Offset (deg)",
                rotational_offset_deg,
                -180.0..=180.0,
                1.0,
            );
            fields::prop_bool(scope, "Allow Drop", allow_drop_through);
            fields::prop_f32(scope, "Skin Width", penetration_skin, 0.0..=1.0, 0.005);
            fields::prop_bool(scope, "Side Friction", use_side_friction);
            fields::prop_bool(scope, "Side Bounce", use_side_bounce);
            fields::prop_bool(scope, "One-Way Grouping", use_one_way_grouping);
        }
        EffectorKind2D::SurfaceConveyor {
            speed,
            max_force,
            surface_scale,
        } => {
            fields::prop_f32(scope, "Belt Speed", speed, -1000.0..=1000.0, 0.1);
            fields::prop_f32(scope, "Max Force", max_force, 0.0..=1_000_000.0, 1.0);
            fields::prop_f32(scope, "Surface Scale", surface_scale, 0.0..=100.0, 0.05);
        }
    }
}

fn draw_effector_mode_selector(card: &mut UiScope<'_>, kind: &mut EffectorKind2D) {
    card.edit_snapshot(
        &effector_kind_to_index(kind),
        |s, idx| {
            fields::prop_combobox(
                s,
                "Effector Mode",
                *idx,
                &EFFECTOR_KIND_LABELS,
                idx,
                |next| next,
            );
        },
        |_, idx| *kind = default_effector_kind_for_index(idx),
    );
}

fn draw_effector_2d_body(card: &mut UiScope<'_>, eff: &mut Effector2D) {
    fields::prop_bool(card, "Enabled", &mut eff.enabled);
    fields::prop_f32(card, "Force Scale", &mut eff.force_scale, 0.0..=100.0, 0.05);
    fields::prop_bool(card, "Use Collider Mask", &mut eff.use_collider_mask);
    if eff.use_collider_mask {
        draw_layer_mask_row(card, "Collider Mask", &mut eff.collider_mask);
    }
    draw_effector_mode_selector(card, &mut eff.kind);
    draw_effector_kind_fields(card, &mut eff.kind);
}

/// Renders the declarative [`Effector2D`] inspector card if present on `entity`.
pub fn draw_effector_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<Effector2D>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "Effector2DCard",
            "Effector2D",
            "Effector2D",
            "≋",
            Color::rgba(0.24, 0.85, 0.82, 1.0),
        )
        .atlas_icon(ICON_WORLD),
        action_bus,
        draw_effector_2d_body,
    );
}
