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
use crate::ui::iris_bridge::inspector::component_edit::edit_component_with_bus;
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
        r.text_colored_fmt(
            r.theme().text_primary,
            |b: &mut StackString<48>| match *connected_entity {
                Some(guid) => match world
                    .query::<(&EntityGuid, Option<&Name>)>()
                    .iter()
                    .find(|(g, _)| **g == guid)
                {
                    Some((_, Some(name))) => {
                        _ = std::fmt::Write::write_str(b, &name.0);
                    }
                    Some((_, None)) | None => {
                        _ = std::fmt::Write::write_fmt(
                            b,
                            format_args!("GUID {:08X}", guid.0 as u32),
                        );
                    }
                },
                None => {
                    _ = std::fmt::Write::write_str(b, "World Anchor");
                }
            },
        );
        r.when(connected_entity.is_some(), |cs| {
            cs.button("World##j2d_clear")
                .on_click(|| *connected_entity = None);
        });
    });

    scope.row_with().gap(4.0).show(|pills| {
        world
            .query::<(ae_ecs::Entity, &EntityGuid, Option<&Name>, &RigidBody2D)>()
            .iter()
            .filter(|(e, _, _, _)| *e != self_entity)
            .take(6)
            .for_each(|(cand_ent, guid, name_opt, _)| {
                pills.with_id(cand_ent.to_bits().get(), |ps| {
                    ps.button(name_opt.map_or("Body2D", |n| n.0.as_str()))
                        .on_click(|| *connected_entity = Some(*guid));
                });
            });
    });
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
            scope.prop_vec2_xy("Anchor A:", local_anchor_a, 0.02);
            scope.prop_vec2_xy("Anchor B:", local_anchor_b, 0.02);
            scope.prop_f32(
                "Ref Angle (rad):",
                reference_angle_rad,
                -std::f32::consts::TAU..=std::f32::consts::TAU,
                0.02,
            );
            scope.prop_bool("Angle Limits:", enable_limits);
            scope.when(*enable_limits, |ls| {
                ls.prop_f32(
                    "Lower (rad):",
                    lower_angle_rad,
                    -std::f32::consts::TAU..=std::f32::consts::TAU,
                    0.02,
                );
                ls.prop_f32(
                    "Upper (rad):",
                    upper_angle_rad,
                    -std::f32::consts::TAU..=std::f32::consts::TAU,
                    0.02,
                );
            });
            scope.prop_bool("Motor:", enable_motor);
            scope.when(*enable_motor, |ms| {
                ms.prop_f32("Speed (rad/s):", motor_speed_rad_s, -500.0..=500.0, 0.1);
                ms.prop_f32("Max Torque:", max_motor_torque, 0.0..=1_000_000.0, 1.0);
            });
        }
        JointKind2D::Distance {
            local_anchor_a,
            local_anchor_b,
            min_distance,
            max_distance,
            is_rope,
            auto_configure_distance,
        } => {
            scope.prop_vec2_xy("Anchor A:", local_anchor_a, 0.02);
            scope.prop_vec2_xy("Anchor B:", local_anchor_b, 0.02);
            scope.prop_f32("Min Distance:", min_distance, 0.0..=10_000.0, 0.02);
            scope.prop_f32("Max Distance:", max_distance, 0.0..=10_000.0, 0.02);
            scope.prop_bool("Is Rope:", is_rope);
            scope.prop_bool("Auto Distance:", auto_configure_distance);
        }
        JointKind2D::Spring {
            local_anchor_a,
            local_anchor_b,
            rest_length,
            frequency_hz,
            damping_ratio,
            auto_configure_distance,
        } => {
            scope.prop_vec2_xy("Anchor A:", local_anchor_a, 0.02);
            scope.prop_vec2_xy("Anchor B:", local_anchor_b, 0.02);
            scope.prop_f32("Rest Length:", rest_length, 0.0..=10_000.0, 0.02);
            scope.prop_f32("Frequency (Hz):", frequency_hz, 0.01..=120.0, 0.1);
            scope.prop_f32("Damping Ratio:", damping_ratio, 0.0..=10.0, 0.02);
            scope.prop_bool("Auto Distance:", auto_configure_distance);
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
            scope.prop_vec2_xy("Anchor A:", local_anchor_a, 0.02);
            scope.prop_vec2_xy("Anchor B:", local_anchor_b, 0.02);
            scope.prop_vec2_xy("Local Axis:", local_axis, 0.02);
            scope.prop_bool("Slider Limits:", enable_limits);
            scope.when(*enable_limits, |ls| {
                ls.prop_f32(
                    "Lower Limit:",
                    lower_translation,
                    -10_000.0..=10_000.0,
                    0.05,
                );
                ls.prop_f32(
                    "Upper Limit:",
                    upper_translation,
                    -10_000.0..=10_000.0,
                    0.05,
                );
            });
            scope.prop_bool("Linear Motor:", enable_motor);
            scope.when(*enable_motor, |ms| {
                ms.prop_f32("Motor Speed:", motor_speed, -1_000.0..=1_000.0, 0.1);
                ms.prop_f32("Max Force:", max_motor_force, 0.0..=1_000_000.0, 1.0);
            });
        }
        JointKind2D::Fixed {
            local_anchor_a,
            local_anchor_b,
            reference_angle_rad,
        } => {
            scope.prop_vec2_xy("Anchor A:", local_anchor_a, 0.02);
            scope.prop_vec2_xy("Anchor B:", local_anchor_b, 0.02);
            scope.prop_f32(
                "Ref Angle (rad):",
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
            scope.prop_vec2_xy("Anchor A:", local_anchor_a, 0.02);
            scope.prop_vec2_xy("Anchor B:", local_anchor_b, 0.02);
            scope.prop_vec2_xy("Suspension Axis:", local_axis, 0.02);
            scope.prop_f32("Susp Freq (Hz):", frequency_hz, 0.01..=120.0, 0.1);
            scope.prop_f32("Susp Damping:", damping_ratio, 0.0..=10.0, 0.02);
            scope.prop_f32("Min Travel:", min_travel, -100.0..=100.0, 0.02);
            scope.prop_f32("Max Travel:", max_travel, -100.0..=100.0, 0.02);
            scope.prop_bool("Wheel Motor:", enable_motor);
            scope.when(*enable_motor, |ms| {
                ms.prop_f32("Speed (rad/s):", motor_speed_rad_s, -500.0..=500.0, 0.1);
                ms.prop_f32("Max Torque:", max_motor_torque, 0.0..=1_000_000.0, 1.0);
            });
        }
        JointKind2D::Target {
            local_anchor,
            target,
            max_force,
            frequency_hz,
            damping_ratio,
        } => {
            scope.prop_vec2_xy("Local Anchor:", local_anchor, 0.02);
            scope.prop_vec2_xy("World Target:", target, 0.05);
            scope.prop_f32("Max Force:", max_force, 0.0..=1_000_000.0, 1.0);
            scope.prop_f32("Frequency (Hz):", frequency_hz, 0.01..=120.0, 0.1);
            scope.prop_f32("Damping Ratio:", damping_ratio, 0.0..=10.0, 0.02);
        }
        JointKind2D::Friction {
            local_anchor_a,
            local_anchor_b,
            max_force,
            max_torque,
        } => {
            scope.prop_vec2_xy("Anchor A:", local_anchor_a, 0.02);
            scope.prop_vec2_xy("Anchor B:", local_anchor_b, 0.02);
            scope.prop_f32("Max Force:", max_force, 0.0..=1_000_000.0, 0.5);
            scope.prop_f32("Max Torque:", max_torque, 0.0..=1_000_000.0, 0.5);
        }
        JointKind2D::Relative {
            linear_offset,
            angular_offset_rad,
            correction_factor,
            max_force,
            max_torque,
            auto_configure_offset,
        } => {
            scope.prop_vec2_xy("Linear Offset:", linear_offset, 0.02);
            scope.prop_f32(
                "Angular Off:",
                angular_offset_rad,
                -std::f32::consts::TAU..=std::f32::consts::TAU,
                0.02,
            );
            scope.prop_f32("Correction:", correction_factor, 0.0..=1.0, 0.02);
            scope.prop_f32("Max Force:", max_force, 0.0..=1_000_000.0, 1.0);
            scope.prop_f32("Max Torque:", max_torque, 0.0..=1_000_000.0, 1.0);
            scope.prop_bool("Auto Offset:", auto_configure_offset);
        }
    }
}

/// Renders the declarative [`Joint2D`] inspector card if present on `entity`.
pub fn draw_joint_2d_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_with_bus::<Joint2D>(
        scope,
        world,
        entity,
        "Joint2D",
        action_bus,
        |s, bus, joint| {
            s.card_panel("Joint2DCard", |card| {
                card.card_header_desc(
                    CardHeaderDescriptor::new("Joint2D")
                        .icon("⛓")
                        .atlas_icon(ICON_LOCAL)
                        .color(Color::rgba(0.68, 0.52, 0.96, 1.0))
                        .action("×", UiScope::action_tag("Joint2D")),
                );
                card.prop_combobox_select(
                    "Joint Kind:",
                    joint_kind_to_index(&joint.kind),
                    &JOINT_KIND_LABELS,
                    |next_idx| joint.kind = default_joint_kind_for_index(next_idx),
                );
                draw_connected_body_row(card, world, entity, &mut joint.connected_entity);
                card.row_with().gap(6.0).show(|r| {
                    r.prop_bool("Auto Anchor:", &mut joint.auto_configure_connected_anchor);
                    r.button("Auto Configure Anchors##j2d_auto").on_click(|| {
                        bus.emit(EngineUiAction::Physics2D(
                            Physics2DUiAction::AutoConfigureJointAnchor2D(entity),
                        ));
                    });
                });
                card.prop_bool("Collide Connected:", &mut joint.collide_connected);
                draw_joint_kind_fields(card, &mut joint.kind);

                card.collapsing_section(
                    "j2d_break",
                    "Break Limits & Live Reaction",
                    false,
                    |sec| {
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
                        sec.when(joint.broken, |bs| {
                            bs.status_badge("BROKEN", Color::rgba(0.95, 0.30, 0.30, 1.0));
                        });
                        sec.text_colored_fmt(sec.theme().text_muted, |b: &mut StackString<64>| {
                            _ = std::fmt::Write::write_fmt(
                                b,
                                format_args!(
                                    "Force: ({:.1}, {:.1}) N · Torque: {:.2} N·m",
                                    joint.reaction_force[0],
                                    joint.reaction_force[1],
                                    joint.reaction_torque
                                ),
                            );
                        });
                        sec.text_colored_fmt(sec.theme().text_muted, |b: &mut StackString<64>| {
                            _ = std::fmt::Write::write_fmt(
                                b,
                                format_args!(
                                    "Angle: {:.1}° · Speed: {:.2} · Travel: {:.3}",
                                    joint.current_angle_rad.to_degrees(),
                                    joint.joint_speed,
                                    joint.current_translation
                                ),
                            );
                        });
                    },
                );
            });
        },
    );
}
