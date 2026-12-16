// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Joint2D Component Inspector Card
//!
//! Declarative inspector view for [`ae_plugin_api::Joint2D`] covering all 9 [`JointKind2D`]
//! constraint variants, target body linking, world-space anchor auto-configuration, break
//! thresholds, and live reaction force/torque/angle/speed telemetry.

use ae_plugin_api::{EntityGuid, Joint2D, JointKind2D, Name, RigidBody2D};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::common::draw_opt_f32_row;
use crate::ui::iris_bridge::icons::ICON_LOCAL;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section_with_bus;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
use crate::ui::physics_2d_types::Physics2DUiAction;
use crate::ui::types::EngineUiAction;

const JOINT_KIND_LABELS: [&str; 9] = [
    "Revolute",
    "Distance",
    "Spring",
    "Prismatic",
    "Fixed",
    "Wheel",
    "Target",
    "Friction",
    "Relative",
];

#[inline]
#[must_use]
const fn joint_kind_to_index(kind: &JointKind2D) -> usize {
    match kind {
        JointKind2D::Revolute { .. } => 0,
        JointKind2D::Distance { .. } => 1,
        JointKind2D::Spring { .. } => 2,
        JointKind2D::Prismatic { .. } => 3,
        JointKind2D::Fixed { .. } => 4,
        JointKind2D::Wheel { .. } => 5,
        JointKind2D::Target { .. } => 6,
        JointKind2D::Friction { .. } => 7,
        JointKind2D::Relative { .. } => 8,
    }
}

#[must_use]
fn default_joint_kind_for_index(idx: usize) -> JointKind2D {
    match idx {
        1 => JointKind2D::Distance {
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            min_distance: 0.0,
            max_distance: 2.0,
            is_rope: false,
            auto_configure_distance: true,
        },
        2 => JointKind2D::Spring {
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            rest_length: 1.0,
            frequency_hz: 4.0,
            damping_ratio: 0.5,
            auto_configure_distance: true,
        },
        3 => JointKind2D::Prismatic {
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            local_axis: [1.0, 0.0],
            enable_limits: false,
            lower_translation: -1.0,
            upper_translation: 1.0,
            enable_motor: false,
            motor_speed: 0.0,
            max_motor_force: 100.0,
        },
        4 => JointKind2D::Fixed {
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            reference_angle_rad: 0.0,
        },
        5 => JointKind2D::Wheel {
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            local_axis: [0.0, 1.0],
            frequency_hz: 6.0,
            damping_ratio: 0.7,
            min_travel: -0.35,
            max_travel: 0.35,
            enable_motor: false,
            motor_speed_rad_s: 0.0,
            max_motor_torque: 50.0,
        },
        6 => JointKind2D::Target {
            local_anchor: [0.0, 0.0],
            target: [0.0, 0.0],
            max_force: 500.0,
            frequency_hz: 5.0,
            damping_ratio: 0.7,
        },
        7 => JointKind2D::Friction {
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            max_force: 10.0,
            max_torque: 5.0,
        },
        8 => JointKind2D::Relative {
            linear_offset: [0.0, 0.0],
            angular_offset_rad: 0.0,
            correction_factor: 0.3,
            max_force: 200.0,
            max_torque: 100.0,
            auto_configure_offset: true,
        },
        _ => JointKind2D::default(),
    }
}

fn write_connected_body_label(
    b: &mut StackString<48>,
    world: &ae_ecs::World,
    connected_entity: Option<EntityGuid>,
) {
    match connected_entity {
        None => _ = std::fmt::Write::write_str(b, "World Anchor"),
        Some(guid) => match world
            .query::<(&EntityGuid, Option<&Name>)>()
            .iter()
            .find(|(g, _)| **g == guid)
        {
            Some((_, Some(name))) => _ = std::fmt::Write::write_str(b, &name.0),
            Some((_, None)) | None => {
                _ = std::fmt::Write::write_fmt(b, format_args!("GUID {:08X}", guid.0 as u32))
            }
        },
    }
}

fn draw_connected_body_candidates(
    pills: &mut UiScope<'_>,
    world: &ae_ecs::World,
    self_entity: ae_ecs::Entity,
    connected_entity: &mut Option<EntityGuid>,
) {
    for (cand_ent, guid, name_opt, _) in world
        .query::<(ae_ecs::Entity, &EntityGuid, Option<&Name>, &RigidBody2D)>()
        .iter()
        .filter(|(e, _, _, _)| *e != self_entity)
        .take(6)
    {
        pills.with_id(cand_ent.to_bits().get(), |ps| {
            ps.button(name_opt.map_or("Body2D", |n| n.0.as_str()))
                .on_click(|| *connected_entity = Some(*guid));
        });
    }
}

fn draw_connected_body_row(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    self_entity: ae_ecs::Entity,
    connected_entity: &mut Option<EntityGuid>,
) {
    scope.row_with().gap(4.0).show(|r| {
        r.label_styled_passive(
            "ConnBodyLbl",
            "Connected Body:",
            11.0,
            r.theme().text_muted,
            TextAlign::Left,
            Style::new().width(105.0).height(22.0),
        );
        r.text_colored_fmt(r.theme().text_primary, |b| {
            write_connected_body_label(b, world, *connected_entity)
        });
        if connected_entity.is_some() {
            r.button("World##j2d_clear")
                .on_click(|| *connected_entity = None);
        }
    });
    scope
        .row_with()
        .gap(4.0)
        .show(|pills| draw_connected_body_candidates(pills, world, self_entity, connected_entity));
}

fn draw_prismatic_limits(
    scope: &mut UiScope<'_>,
    enable_limits: &mut bool,
    lower_translation: &mut f32,
    upper_translation: &mut f32,
) {
    fields::prop_bool(scope, "Slider Limits", enable_limits);
    if !*enable_limits {
        return;
    }
    fields::prop_f32(
        scope,
        "Lower Limit",
        lower_translation,
        -10_000.0..=10_000.0,
        0.05,
    );
    fields::prop_f32(
        scope,
        "Upper Limit",
        upper_translation,
        -10_000.0..=10_000.0,
        0.05,
    );
}

fn draw_prismatic_motor(
    scope: &mut UiScope<'_>,
    enable_motor: &mut bool,
    motor_speed: &mut f32,
    max_motor_force: &mut f32,
) {
    fields::prop_bool(scope, "Linear Motor", enable_motor);
    if !*enable_motor {
        return;
    }
    fields::prop_f32(scope, "Motor Speed", motor_speed, -1_000.0..=1_000.0, 0.1);
    fields::prop_f32(scope, "Max Force", max_motor_force, 0.0..=1_000_000.0, 1.0);
}

fn draw_revolute_limits(
    scope: &mut UiScope<'_>,
    enable_limits: &mut bool,
    lower_angle_rad: &mut f32,
    upper_angle_rad: &mut f32,
) {
    fields::prop_bool(scope, "Angle Limits", enable_limits);
    if !*enable_limits {
        return;
    }
    fields::prop_f32(
        scope,
        "Lower (rad)",
        lower_angle_rad,
        -std::f32::consts::TAU..=std::f32::consts::TAU,
        0.02,
    );
    fields::prop_f32(
        scope,
        "Upper (rad)",
        upper_angle_rad,
        -std::f32::consts::TAU..=std::f32::consts::TAU,
        0.02,
    );
}

fn draw_motor_fields(
    scope: &mut UiScope<'_>,
    motor_label: &str,
    enable_motor: &mut bool,
    motor_speed_rad_s: &mut f32,
    max_motor_torque: &mut f32,
) {
    fields::prop_bool(scope, motor_label, enable_motor);
    if !*enable_motor {
        return;
    }
    fields::prop_f32(
        scope,
        "Speed (rad/s)",
        motor_speed_rad_s,
        -500.0..=500.0,
        0.1,
    );
    fields::prop_f32(
        scope,
        "Max Torque",
        max_motor_torque,
        0.0..=1_000_000.0,
        1.0,
    );
}

fn draw_joint_kind_fields(scope: &mut UiScope<'_>, kind: &mut JointKind2D) {
    match kind {
        JointKind2D::Revolute {
            local_anchor_a,
            local_anchor_b,
            reference_angle_rad,
            enable_limits,
            lower_angle_rad,
            upper_angle_rad,
            enable_motor,
            motor_speed_rad_s,
            max_motor_torque,
        } => {
            fields::prop_vec2_xy(scope, "Anchor A", local_anchor_a, 0.02);
            fields::prop_vec2_xy(scope, "Anchor B", local_anchor_b, 0.02);
            fields::prop_f32(
                scope,
                "Ref Angle (rad)",
                reference_angle_rad,
                -std::f32::consts::TAU..=std::f32::consts::TAU,
                0.02,
            );
            draw_revolute_limits(scope, enable_limits, lower_angle_rad, upper_angle_rad);
            draw_motor_fields(
                scope,
                "Motor",
                enable_motor,
                motor_speed_rad_s,
                max_motor_torque,
            );
        }
        JointKind2D::Distance {
            local_anchor_a,
            local_anchor_b,
            min_distance,
            max_distance,
            is_rope,
            auto_configure_distance,
        } => {
            fields::prop_vec2_xy(scope, "Anchor A", local_anchor_a, 0.02);
            fields::prop_vec2_xy(scope, "Anchor B", local_anchor_b, 0.02);
            fields::prop_f32(scope, "Min Distance", min_distance, 0.0..=10_000.0, 0.02);
            fields::prop_f32(scope, "Max Distance", max_distance, 0.0..=10_000.0, 0.02);
            fields::prop_bool(scope, "Is Rope", is_rope);
            fields::prop_bool(scope, "Auto Distance", auto_configure_distance);
        }
        JointKind2D::Spring {
            local_anchor_a,
            local_anchor_b,
            rest_length,
            frequency_hz,
            damping_ratio,
            auto_configure_distance,
        } => {
            fields::prop_vec2_xy(scope, "Anchor A", local_anchor_a, 0.02);
            fields::prop_vec2_xy(scope, "Anchor B", local_anchor_b, 0.02);
            fields::prop_f32(scope, "Rest Length", rest_length, 0.0..=10_000.0, 0.02);
            fields::prop_f32(scope, "Frequency (Hz)", frequency_hz, 0.01..=120.0, 0.1);
            fields::prop_f32(scope, "Damping Ratio", damping_ratio, 0.0..=10.0, 0.02);
            fields::prop_bool(scope, "Auto Distance", auto_configure_distance);
        }
        JointKind2D::Prismatic {
            local_anchor_a,
            local_anchor_b,
            local_axis,
            enable_limits,
            lower_translation,
            upper_translation,
            enable_motor,
            motor_speed,
            max_motor_force,
        } => {
            fields::prop_vec2_xy(scope, "Anchor A", local_anchor_a, 0.02);
            fields::prop_vec2_xy(scope, "Anchor B", local_anchor_b, 0.02);
            fields::prop_vec2_xy(scope, "Local Axis", local_axis, 0.02);
            draw_prismatic_limits(scope, enable_limits, lower_translation, upper_translation);
            draw_prismatic_motor(scope, enable_motor, motor_speed, max_motor_force);
        }
        JointKind2D::Fixed {
            local_anchor_a,
            local_anchor_b,
            reference_angle_rad,
        } => {
            fields::prop_vec2_xy(scope, "Anchor A", local_anchor_a, 0.02);
            fields::prop_vec2_xy(scope, "Anchor B", local_anchor_b, 0.02);
            fields::prop_f32(
                scope,
                "Ref Angle (rad)",
                reference_angle_rad,
                -std::f32::consts::TAU..=std::f32::consts::TAU,
                0.02,
            );
        }
        JointKind2D::Wheel {
            local_anchor_a,
            local_anchor_b,
            local_axis,
            frequency_hz,
            damping_ratio,
            min_travel,
            max_travel,
            enable_motor,
            motor_speed_rad_s,
            max_motor_torque,
        } => {
            fields::prop_vec2_xy(scope, "Anchor A", local_anchor_a, 0.02);
            fields::prop_vec2_xy(scope, "Anchor B", local_anchor_b, 0.02);
            fields::prop_vec2_xy(scope, "Suspension Axis", local_axis, 0.02);
            fields::prop_f32(scope, "Susp Freq (Hz)", frequency_hz, 0.01..=120.0, 0.1);
            fields::prop_f32(scope, "Susp Damping", damping_ratio, 0.0..=10.0, 0.02);
            fields::prop_f32(scope, "Min Travel", min_travel, -100.0..=100.0, 0.02);
            fields::prop_f32(scope, "Max Travel", max_travel, -100.0..=100.0, 0.02);
            draw_motor_fields(
                scope,
                "Wheel Motor",
                enable_motor,
                motor_speed_rad_s,
                max_motor_torque,
            );
        }
        JointKind2D::Target {
            local_anchor,
            target,
            max_force,
            frequency_hz,
            damping_ratio,
        } => {
            fields::prop_vec2_xy(scope, "Local Anchor", local_anchor, 0.02);
            fields::prop_vec2_xy(scope, "World Target", target, 0.05);
            fields::prop_f32(scope, "Max Force", max_force, 0.0..=1_000_000.0, 1.0);
            fields::prop_f32(scope, "Frequency (Hz)", frequency_hz, 0.01..=120.0, 0.1);
            fields::prop_f32(scope, "Damping Ratio", damping_ratio, 0.0..=10.0, 0.02);
        }
        JointKind2D::Friction {
            local_anchor_a,
            local_anchor_b,
            max_force,
            max_torque,
        } => {
            fields::prop_vec2_xy(scope, "Anchor A", local_anchor_a, 0.02);
            fields::prop_vec2_xy(scope, "Anchor B", local_anchor_b, 0.02);
            fields::prop_f32(scope, "Max Force", max_force, 0.0..=1_000_000.0, 0.5);
            fields::prop_f32(scope, "Max Torque", max_torque, 0.0..=1_000_000.0, 0.5);
        }
        JointKind2D::Relative {
            linear_offset,
            angular_offset_rad,
            correction_factor,
            max_force,
            max_torque,
            auto_configure_offset,
        } => {
            fields::prop_vec2_xy(scope, "Linear Offset", linear_offset, 0.02);
            fields::prop_f32(
                scope,
                "Angular Off",
                angular_offset_rad,
                -std::f32::consts::TAU..=std::f32::consts::TAU,
                0.02,
            );
            fields::prop_f32(scope, "Correction", correction_factor, 0.0..=1.0, 0.02);
            fields::prop_f32(scope, "Max Force", max_force, 0.0..=1_000_000.0, 1.0);
            fields::prop_f32(scope, "Max Torque", max_torque, 0.0..=1_000_000.0, 1.0);
            fields::prop_bool(scope, "Auto Offset", auto_configure_offset);
        }
    }
}

fn write_joint_reaction_summary(b: &mut StackString<64>, joint: &Joint2D) {
    _ = std::fmt::Write::write_fmt(
        b,
        format_args!(
            "Force: ({:.1}, {:.1}) N · Torque: {:.2} N·m",
            joint.reaction_force[0], joint.reaction_force[1], joint.reaction_torque
        ),
    );
}

fn write_joint_kinematic_summary(b: &mut StackString<64>, joint: &Joint2D) {
    _ = std::fmt::Write::write_fmt(
        b,
        format_args!(
            "Angle: {:.1}° · Speed: {:.2} · Travel: {:.3}",
            joint.current_angle_rad.to_degrees(),
            joint.joint_speed,
            joint.current_translation
        ),
    );
}

fn draw_joint_break_and_telemetry(sec: &mut UiScope<'_>, joint: &mut Joint2D) {
    draw_opt_f32_row(
        sec,
        "Limit Force:",
        "Break Force (N):",
        &mut joint.break_force,
        500.0,
        0.01..=1_000_000.0,
        5.0,
    );
    draw_opt_f32_row(
        sec,
        "Limit Torque:",
        "Break Torque:",
        &mut joint.break_torque,
        250.0,
        0.01..=1_000_000.0,
        5.0,
    );
    if joint.broken {
        sec.status_badge("BROKEN", Color::rgba(0.95, 0.30, 0.30, 1.0));
    }
    sec.text_colored_fmt(sec.theme().text_muted, |b| {
        write_joint_reaction_summary(b, joint)
    });
    sec.text_colored_fmt(sec.theme().text_muted, |b| {
        write_joint_kinematic_summary(b, joint)
    });
}

fn draw_joint_kind_selector(card: &mut UiScope<'_>, kind: &mut JointKind2D) {
    card.edit_snapshot(
        &joint_kind_to_index(kind),
        |s, idx| fields::prop_combobox(s, "Joint Kind", *idx, &JOINT_KIND_LABELS, idx, |next| next),
        |_, idx| *kind = default_joint_kind_for_index(idx),
    );
}

fn draw_joint_2d_body(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    bus: &mut ActionBus<EngineUiAction>,
    joint: &mut Joint2D,
) {
    draw_joint_kind_selector(card, &mut joint.kind);
    draw_connected_body_row(card, world, entity, &mut joint.connected_entity);
    fields::prop_bool(
        card,
        "Auto Anchor",
        &mut joint.auto_configure_connected_anchor,
    );
    fields::prop_action_button(card, "Auto Configure Anchors##j2d_auto", || {
        bus.emit(EngineUiAction::Physics2D(
            Physics2DUiAction::AutoConfigureJointAnchor2D(entity),
        ));
    });
    fields::prop_bool(card, "Collide Connected", &mut joint.collide_connected);
    draw_joint_kind_fields(card, &mut joint.kind);
    fields::sub_foldout(
        card,
        "j2d_break",
        "Break Limits & Live Reaction",
        false,
        |s| {
            draw_joint_break_and_telemetry(s, joint);
        },
    );
}

/// Renders the declarative [`Joint2D`] inspector card if present on `entity`.
pub fn draw_joint_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section_with_bus::<Joint2D>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "Joint2DCard",
            "Joint2D",
            "Joint2D",
            "⛓",
            Color::rgba(0.68, 0.52, 0.96, 1.0),
        )
        .atlas_icon(ICON_LOCAL),
        action_bus,
        |card, bus, joint| draw_joint_2d_body(card, world, entity, bus, joint),
    );
}
