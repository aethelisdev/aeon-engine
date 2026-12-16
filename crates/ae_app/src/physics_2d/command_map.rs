// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bridges deferred [`Physics2DScriptCommand`] batches into authoritative ECS side effects and
//! `ae-2d-physics` [`PhysicsCommand2D`] entries in exact FIFO order.

use ae_2d::physics::{Physics2DWorld, PhysicsCommand2D, compute_collider_pose_for_entity};
use ae_ecs::Entity;
use ae_physics::glam::Vec2;
use ae_plugin_api::{Collider2D, Joint2D, JointKind2D, RigidBody2D};
use ae_scripting::{DynamicJointKind2D, DynamicJointScriptSpec2D, Physics2DScriptCommand};

/// Applies any mirrored ECS component mutation required by `cmd` and translates it into a
/// [`PhysicsCommand2D`] for `phys`, returning `None` for invalid targets or host-handled commands.
pub fn sync_ecs_and_map_command(
    world: &mut ae_ecs::World,
    phys: &Physics2DWorld,
    cmd: &Physics2DScriptCommand,
) -> Option<PhysicsCommand2D> {
    match *cmd {
        Physics2DScriptCommand::SetVelocity2D {
            entity_bits,
            linear,
            angular,
        } => Some(PhysicsCommand2D::SetVelocity {
            entity_bits,
            linear: Vec2::new(linear[0], linear[1]),
            angular,
        }),
        Physics2DScriptCommand::MovePosition2D {
            entity_bits,
            position,
        } => Some(PhysicsCommand2D::MovePosition {
            entity_bits,
            position: Vec2::new(position[0], position[1]),
        }),
        Physics2DScriptCommand::MoveRotation2D {
            entity_bits,
            angle_rad,
        } => Some(PhysicsCommand2D::MoveRotation {
            entity_bits,
            angle_rad,
        }),
        Physics2DScriptCommand::MovePose2D {
            entity_bits,
            position,
            angle_rad,
        } => Some(PhysicsCommand2D::MovePose {
            entity_bits,
            position: Vec2::new(position[0], position[1]),
            angle_rad,
        }),
        Physics2DScriptCommand::AddForce2D { entity_bits, force } => {
            Some(PhysicsCommand2D::AddForce {
                entity_bits,
                force: Vec2::new(force[0], force[1]),
            })
        }
        Physics2DScriptCommand::AddForceAtPoint2D {
            entity_bits,
            force,
            point,
        } => Some(PhysicsCommand2D::AddForceAtPoint {
            entity_bits,
            force: Vec2::new(force[0], force[1]),
            point: Vec2::new(point[0], point[1]),
        }),
        Physics2DScriptCommand::ApplyImpulse2D {
            entity_bits,
            impulse,
        } => Some(PhysicsCommand2D::ApplyImpulse {
            entity_bits,
            impulse: Vec2::new(impulse[0], impulse[1]),
        }),
        Physics2DScriptCommand::ApplyImpulseAtPoint2D {
            entity_bits,
            impulse,
            point,
        } => Some(PhysicsCommand2D::ApplyImpulseAtPoint {
            entity_bits,
            impulse: Vec2::new(impulse[0], impulse[1]),
            point: Vec2::new(point[0], point[1]),
        }),
        Physics2DScriptCommand::AddTorque2D {
            entity_bits,
            torque,
        } => Some(PhysicsCommand2D::AddTorque {
            entity_bits,
            torque,
        }),
        Physics2DScriptCommand::ApplyAngularImpulse2D {
            entity_bits,
            impulse,
        } => Some(PhysicsCommand2D::ApplyAngularImpulse {
            entity_bits,
            impulse,
        }),
        Physics2DScriptCommand::SetTargetJoint2D {
            entity_bits,
            slot_token,
            target,
        } => {
            if slot_token == 0
                && let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(joint) = world.get_mut::<Joint2D>(ent)
                && let JointKind2D::Target {
                    target: ref mut t, ..
                } = joint.kind
            {
                *t = target;
            }
            Some(PhysicsCommand2D::SetTargetJoint {
                entity_bits,
                slot_token,
                target: Vec2::new(target[0], target[1]),
            })
        }
        Physics2DScriptCommand::SetColliderEnabled2D {
            entity_bits,
            enabled,
        } => {
            if let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(col) = world.get_mut::<Collider2D>(ent)
            {
                col.enabled = enabled;
            }
            Some(PhysicsCommand2D::SetColliderEnabled {
                entity_bits,
                enabled,
            })
        }
        Physics2DScriptCommand::SetColliderSize2D { entity_bits, size } => {
            sync_collider_size_ecs(world, phys, entity_bits, size)
        }
        Physics2DScriptCommand::SetColliderOffset2D {
            entity_bits,
            offset,
        } => sync_collider_offset_ecs(world, phys, entity_bits, offset),
        Physics2DScriptCommand::SetGravityScale2D {
            entity_bits,
            gravity_scale,
        } => {
            if !gravity_scale.is_finite() {
                return None;
            }
            if let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(rb) = world.get_mut::<RigidBody2D>(ent)
            {
                rb.gravity_scale = gravity_scale;
            }
            Some(PhysicsCommand2D::SetGravityScale {
                entity_bits,
                gravity_scale,
            })
        }
        Physics2DScriptCommand::AttachDynamicJoint2D {
            owner_bits,
            target_bits,
            slot_token,
            spec,
        } => Some(PhysicsCommand2D::AttachDynamicJoint {
            owner_bits,
            slot_token,
            target_bits,
            auto_configure_connected_anchor: spec.auto_anchor,
            collide_connected: spec.collide_connected,
            break_force: spec.break_force,
            break_torque: spec.break_torque,
            kind: map_dynamic_joint_kind(spec),
        }),
        Physics2DScriptCommand::DetachDynamicJoint2D {
            owner_bits,
            slot_token,
        } => Some(PhysicsCommand2D::DetachDynamicJoint {
            owner_bits,
            slot_token,
        }),
        Physics2DScriptCommand::SetJointMotor2D {
            owner_bits,
            slot_token,
            enabled,
            speed,
            max_force_or_torque,
        } => Some(PhysicsCommand2D::SetJointMotor {
            entity_bits: owner_bits,
            slot_token,
            enable_motor: enabled,
            motor_speed: speed,
            max_force_or_torque,
        }),
        Physics2DScriptCommand::IgnoreCollision2D {
            entity_a_bits,
            entity_b_bits,
            ignore,
        } => Some(PhysicsCommand2D::IgnoreCollision {
            entity_a_bits,
            entity_b_bits,
            ignore,
        }),
        Physics2DScriptCommand::SetDropThrough2D {
            entity_bits,
            duration_secs,
        } => Some(PhysicsCommand2D::SetDropThrough {
            entity_bits,
            duration_secs,
        }),
        Physics2DScriptCommand::BreakJoint2D { entity_bits } => {
            if let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(joint) = world.get_mut::<Joint2D>(ent)
            {
                joint.broken = true;
            }
            Some(PhysicsCommand2D::BreakJoint { entity_bits })
        }
        Physics2DScriptCommand::Sleep2D { entity_bits } => {
            Some(PhysicsCommand2D::Sleep { entity_bits })
        }
        Physics2DScriptCommand::WakeUp2D { entity_bits } => {
            Some(PhysicsCommand2D::WakeUp { entity_bits })
        }
        Physics2DScriptCommand::SetSimulated2D {
            entity_bits,
            simulated,
        } => {
            if let Some(ent) = Entity::from_bits(entity_bits)
                && let Ok(rb) = world.get_mut::<RigidBody2D>(ent)
            {
                rb.simulated = simulated;
            }
            Some(PhysicsCommand2D::SetSimulated {
                entity_bits,
                simulated,
            })
        }
        Physics2DScriptCommand::MoveCharacter2D { .. }
        | Physics2DScriptCommand::StepManual2D { .. } => None,
    }
}

fn sync_collider_size_ecs(
    world: &mut ae_ecs::World,
    phys: &Physics2DWorld,
    entity_bits: u64,
    size: [f32; 2],
) -> Option<PhysicsCommand2D> {
    let ent = Entity::from_bits(entity_bits)?;
    let updated_shape = {
        let col = world.get_mut::<Collider2D>(ent).ok()?;
        if !col.shape.resize_planar(size) {
            return None;
        }
        col.shape.clone()
    };
    let col_copy = world.get_cloned::<Collider2D>(ent).ok()?;
    let world_scale =
        compute_collider_pose_for_entity(world, ent, &col_copy, &phys.ecs_sync.entity_to_body)
            .map_or(Vec2::ONE, |(_, scale, _)| scale);
    Some(PhysicsCommand2D::SetColliderShape {
        entity_bits,
        shape: updated_shape,
        world_scale,
    })
}

fn sync_collider_offset_ecs(
    world: &mut ae_ecs::World,
    phys: &Physics2DWorld,
    entity_bits: u64,
    offset: [f32; 2],
) -> Option<PhysicsCommand2D> {
    if !offset[0].is_finite() || !offset[1].is_finite() {
        return None;
    }
    let ent = Entity::from_bits(entity_bits)?;
    {
        let col = world.get_mut::<Collider2D>(ent).ok()?;
        col.offset = offset;
    }
    let col_copy = world.get_cloned::<Collider2D>(ent).ok()?;
    let (pose, _, has_parent_body) =
        compute_collider_pose_for_entity(world, ent, &col_copy, &phys.ecs_sync.entity_to_body)?;
    Some(PhysicsCommand2D::SetColliderPose {
        entity_bits,
        pose,
        has_parent_body,
    })
}

fn map_dynamic_joint_kind(spec: DynamicJointScriptSpec2D) -> JointKind2D {
    match spec.kind {
        DynamicJointKind2D::Fixed => JointKind2D::Fixed {
            local_anchor_a: spec.local_anchor_a,
            local_anchor_b: spec.local_anchor_b,
            reference_angle_rad: 0.0,
        },
        DynamicJointKind2D::Revolute => JointKind2D::Revolute {
            local_anchor_a: spec.local_anchor_a,
            local_anchor_b: spec.local_anchor_b,
            reference_angle_rad: 0.0,
            enable_limits: spec.enable_limits,
            lower_angle_rad: spec.lower_rad,
            upper_angle_rad: spec.upper_rad,
            enable_motor: spec.enable_motor,
            motor_speed_rad_s: spec.motor_speed,
            max_motor_torque: spec.max_motor_torque,
        },
        DynamicJointKind2D::Distance => {
            let auto_configure_distance =
                spec.auto_anchor && spec.min_distance.is_none() && spec.max_distance.is_none();
            let min_distance = spec.min_distance.unwrap_or(0.0);
            let max_distance = spec.max_distance.unwrap_or(min_distance.max(1.0));
            JointKind2D::Distance {
                local_anchor_a: spec.local_anchor_a,
                local_anchor_b: spec.local_anchor_b,
                min_distance,
                max_distance,
                is_rope: spec.max_distance.is_some() && spec.min_distance.is_none(),
                auto_configure_distance,
            }
        }
        DynamicJointKind2D::Spring => JointKind2D::Spring {
            local_anchor_a: spec.local_anchor_a,
            local_anchor_b: spec.local_anchor_b,
            rest_length: spec.rest_length,
            frequency_hz: spec.frequency,
            damping_ratio: spec.damping_ratio,
            auto_configure_distance: false,
        },
        DynamicJointKind2D::Target => JointKind2D::Target {
            local_anchor: spec.local_anchor_a,
            target: spec.target_point,
            max_force: spec.max_force,
            frequency_hz: spec.frequency,
            damping_ratio: spec.damping_ratio,
        },
    }
}
