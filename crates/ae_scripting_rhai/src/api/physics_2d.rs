// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai bindings for 2D rigid-body kinematics, forces/impulses, joints, sleep control,
//! write-through state getters, and 2D spatial queries.

use super::helpers::{
    dyn_to_f32, dyn_to_vec2, expect_bool, expect_f32, expect_opt_f64, expect_opt_vec2,
    expect_opt_vec3, expect_overlap_array, expect_raycast_2d, push_deferred, query_host,
    reset_overlap_telemetry,
};
use crate::bridge::{RHAI_OVERLAP_CAP, RhaiDeferredOp, RhaiHostQuery, RhaiPhysics2DQuery};
use crate::types::{EntityHandle, RhaiVec2};
use ae_scripting::Physics2DScriptCommand;
use rhai::{Dynamic, Engine, NativeCallContext};

pub(super) fn register_physics_2d(engine: &mut Engine) {
    register_2d_writes(engine);
    register_2d_reads(engine);
    register_2d_queries(engine);
}

pub(super) fn push_p2d(
    ctx: &NativeCallContext<'_>,
    cmd: Physics2DScriptCommand,
) -> Result<(), Box<rhai::EvalAltResult>> {
    push_deferred(ctx, RhaiDeferredOp::Physics2D(cmd))
}

pub(super) fn p2d_query(
    ctx: &NativeCallContext<'_>,
    q: RhaiPhysics2DQuery,
) -> Result<crate::bridge::RhaiHostQueryResult, Box<rhai::EvalAltResult>> {
    query_host(ctx, RhaiHostQuery::Physics2D(q))
}

pub(super) fn clamp_u32(mask: i64) -> u32 {
    if mask < 0 {
        u32::MAX
    } else {
        u32::try_from(mask).unwrap_or(u32::MAX)
    }
}

fn register_2d_writes(engine: &mut Engine) {
    engine.register_fn(
        "set_velocity_2d",
        |ctx: NativeCallContext, e: EntityHandle, vx: Dynamic, vy: Dynamic, ang: Dynamic| {
            let linear = dyn_to_vec2(vx, vy)?;
            let angular = dyn_to_f32(ang)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetVelocity2D {
                    entity_bits: e.bits,
                    linear,
                    angular,
                },
            )
        },
    );
    engine.register_fn(
        "set_velocity_2d",
        |ctx: NativeCallContext, e: EntityHandle, vel: RhaiVec2| {
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetVelocity2D {
                    entity_bits: e.bits,
                    linear: vel.to_array(),
                    angular: 0.0,
                },
            )
        },
    );
    engine.register_fn(
        "move_position_2d",
        |ctx: NativeCallContext, e: EntityHandle, x: Dynamic, y: Dynamic| {
            let position = dyn_to_vec2(x, y)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::MovePosition2D {
                    entity_bits: e.bits,
                    position,
                },
            )
        },
    );
    engine.register_fn(
        "move_position_2d",
        |ctx: NativeCallContext, e: EntityHandle, pos: RhaiVec2| {
            push_p2d(
                &ctx,
                Physics2DScriptCommand::MovePosition2D {
                    entity_bits: e.bits,
                    position: pos.to_array(),
                },
            )
        },
    );
    engine.register_fn(
        "move_rotation_2d",
        |ctx: NativeCallContext, e: EntityHandle, angle_rad: Dynamic| {
            let angle = dyn_to_f32(angle_rad)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::MoveRotation2D {
                    entity_bits: e.bits,
                    angle_rad: angle,
                },
            )
        },
    );
    engine.register_fn(
        "move_pose_2d",
        |ctx: NativeCallContext, e: EntityHandle, x: Dynamic, y: Dynamic, angle_rad: Dynamic| {
            let position = dyn_to_vec2(x, y)?;
            let angle = dyn_to_f32(angle_rad)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::MovePose2D {
                    entity_bits: e.bits,
                    position,
                    angle_rad: angle,
                },
            )
        },
    );
    engine.register_fn(
        "add_force_2d",
        |ctx: NativeCallContext, e: EntityHandle, fx: Dynamic, fy: Dynamic| {
            let force = dyn_to_vec2(fx, fy)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::AddForce2D {
                    entity_bits: e.bits,
                    force,
                },
            )
        },
    );
    engine.register_fn(
        "add_force_at_point_2d",
        |ctx: NativeCallContext,
         e: EntityHandle,
         fx: Dynamic,
         fy: Dynamic,
         px: Dynamic,
         py: Dynamic| {
            let force = dyn_to_vec2(fx, fy)?;
            let point = dyn_to_vec2(px, py)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::AddForceAtPoint2D {
                    entity_bits: e.bits,
                    force,
                    point,
                },
            )
        },
    );
    engine.register_fn(
        "apply_impulse_2d",
        |ctx: NativeCallContext, e: EntityHandle, ix: Dynamic, iy: Dynamic| {
            let impulse = dyn_to_vec2(ix, iy)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::ApplyImpulse2D {
                    entity_bits: e.bits,
                    impulse,
                },
            )
        },
    );
    engine.register_fn(
        "apply_impulse_at_point_2d",
        |ctx: NativeCallContext,
         e: EntityHandle,
         ix: Dynamic,
         iy: Dynamic,
         px: Dynamic,
         py: Dynamic| {
            let impulse = dyn_to_vec2(ix, iy)?;
            let point = dyn_to_vec2(px, py)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::ApplyImpulseAtPoint2D {
                    entity_bits: e.bits,
                    impulse,
                    point,
                },
            )
        },
    );
    engine.register_fn(
        "add_torque_2d",
        |ctx: NativeCallContext, e: EntityHandle, torque: Dynamic| {
            let t = dyn_to_f32(torque)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::AddTorque2D {
                    entity_bits: e.bits,
                    torque: t,
                },
            )
        },
    );
    engine.register_fn(
        "apply_angular_impulse_2d",
        |ctx: NativeCallContext, e: EntityHandle, impulse: Dynamic| {
            let imp = dyn_to_f32(impulse)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::ApplyAngularImpulse2D {
                    entity_bits: e.bits,
                    impulse: imp,
                },
            )
        },
    );
    engine.register_fn(
        "set_target_joint_2d",
        |ctx: NativeCallContext, e: EntityHandle, x: Dynamic, y: Dynamic| {
            let target = dyn_to_vec2(x, y)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetTargetJoint2D {
                    entity_bits: e.bits,
                    slot_token: 0,
                    target,
                },
            )
        },
    );
    engine.register_fn(
        "ignore_collision_2d",
        |ctx: NativeCallContext, a: EntityHandle, b: EntityHandle, ignore: bool| {
            push_p2d(
                &ctx,
                Physics2DScriptCommand::IgnoreCollision2D {
                    entity_a_bits: a.bits,
                    entity_b_bits: b.bits,
                    ignore,
                },
            )
        },
    );
    engine.register_fn(
        "set_drop_through_2d",
        |ctx: NativeCallContext, e: EntityHandle, duration_secs: Dynamic| {
            let secs = dyn_to_f32(duration_secs)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetDropThrough2D {
                    entity_bits: e.bits,
                    duration_secs: secs,
                },
            )
        },
    );
    engine.register_fn(
        "break_joint_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            push_p2d(
                &ctx,
                Physics2DScriptCommand::BreakJoint2D {
                    entity_bits: e.bits,
                },
            )
        },
    );
    engine.register_fn("sleep_2d", |ctx: NativeCallContext, e: EntityHandle| {
        push_p2d(
            &ctx,
            Physics2DScriptCommand::Sleep2D {
                entity_bits: e.bits,
            },
        )
    });
    engine.register_fn("wake_up_2d", |ctx: NativeCallContext, e: EntityHandle| {
        push_p2d(
            &ctx,
            Physics2DScriptCommand::WakeUp2D {
                entity_bits: e.bits,
            },
        )
    });
    engine.register_fn(
        "set_simulated_2d",
        |ctx: NativeCallContext, e: EntityHandle, simulated: bool| {
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetSimulated2D {
                    entity_bits: e.bits,
                    simulated,
                },
            )
        },
    );
    engine.register_fn(
        "move_character_2d",
        |ctx: NativeCallContext, e: EntityHandle, dx: Dynamic, dy: Dynamic| {
            let desired = dyn_to_vec2(dx, dy)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::MoveCharacter2D {
                    entity_bits: e.bits,
                    desired,
                },
            )
        },
    );
    engine.register_fn("physics_2d_step", |ctx: NativeCallContext, dt: Dynamic| {
        let step = dyn_to_f32(dt)?;
        push_p2d(&ctx, Physics2DScriptCommand::StepManual2D { dt: step })
    });
}

fn register_2d_reads(engine: &mut Engine) {
    engine.register_fn(
        "get_position_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec2(p2d_query(&ctx, RhaiPhysics2DQuery::GetPosition(e.bits))?)
        },
    );
    engine.register_fn(
        "get_rotation_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_f64(p2d_query(&ctx, RhaiPhysics2DQuery::GetRotation(e.bits))?)
        },
    );
    engine.register_fn(
        "get_velocity_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec2(p2d_query(&ctx, RhaiPhysics2DQuery::GetVelocity(e.bits))?)
        },
    );
    engine.register_fn(
        "get_angular_velocity_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_f64(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::GetAngularVelocity(e.bits),
            )?)
        },
    );
    engine.register_fn(
        "is_sleeping_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_bool(p2d_query(&ctx, RhaiPhysics2DQuery::IsSleeping(e.bits))?)
        },
    );
    engine.register_fn(
        "is_grounded_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_bool(p2d_query(&ctx, RhaiPhysics2DQuery::IsGrounded(e.bits))?)
        },
    );
    engine.register_fn(
        "time_since_grounded_2d",
        |ctx: NativeCallContext, e: EntityHandle| -> Result<f64, Box<rhai::EvalAltResult>> {
            Ok(f64::from(expect_f32(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::TimeSinceGrounded(e.bits),
            )?)?))
        },
    );
    engine.register_fn(
        "get_target_joint_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec2(p2d_query(&ctx, RhaiPhysics2DQuery::GetTargetJoint(e.bits))?)
        },
    );
    engine.register_fn(
        "get_joint_reaction_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec3(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::GetJointReaction(e.bits),
            )?)
        },
    );
}

fn register_2d_queries(engine: &mut Engine) {
    engine.register_fn(
        "raycast_2d",
        |ctx: NativeCallContext,
         ox: Dynamic,
         oy: Dynamic,
         dx: Dynamic,
         dy: Dynamic,
         max_dist: Dynamic,
         layer_mask: i64,
         exclude: EntityHandle,
         exclude_sensors: bool| {
            expect_raycast_2d(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::Raycast {
                    origin: dyn_to_vec2(ox, oy)?,
                    direction: dyn_to_vec2(dx, dy)?,
                    max_distance: dyn_to_f32(max_dist)?,
                    layer_mask: clamp_u32(layer_mask),
                    exclude_bits: exclude.bits,
                    exclude_sensors,
                },
            )?)
        },
    );
    engine.register_fn(
        "linecast_2d",
        |ctx: NativeCallContext,
         sx: Dynamic,
         sy: Dynamic,
         ex: Dynamic,
         ey: Dynamic,
         layer_mask: i64,
         exclude: EntityHandle,
         exclude_sensors: bool| {
            expect_raycast_2d(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::Linecast {
                    start: dyn_to_vec2(sx, sy)?,
                    end: dyn_to_vec2(ex, ey)?,
                    layer_mask: clamp_u32(layer_mask),
                    exclude_bits: exclude.bits,
                    exclude_sensors,
                },
            )?)
        },
    );
    engine.register_fn(
        "circle_cast_2d",
        |ctx: NativeCallContext,
         ox: Dynamic,
         oy: Dynamic,
         radius: Dynamic,
         dx: Dynamic,
         dy: Dynamic,
         max_dist: Dynamic,
         layer_mask: i64,
         exclude: EntityHandle,
         exclude_sensors: bool| {
            expect_raycast_2d(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::CircleCast {
                    origin: dyn_to_vec2(ox, oy)?,
                    radius: dyn_to_f32(radius)?,
                    direction: dyn_to_vec2(dx, dy)?,
                    max_distance: dyn_to_f32(max_dist)?,
                    layer_mask: clamp_u32(layer_mask),
                    exclude_bits: exclude.bits,
                    exclude_sensors,
                },
            )?)
        },
    );
    engine.register_fn(
        "box_cast_2d",
        |ctx: NativeCallContext,
         ox: Dynamic,
         oy: Dynamic,
         hx: Dynamic,
         hy: Dynamic,
         angle_rad: Dynamic,
         dx: Dynamic,
         dy: Dynamic,
         max_dist: Dynamic,
         layer_mask: i64,
         exclude: EntityHandle,
         exclude_sensors: bool| {
            expect_raycast_2d(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::BoxCast {
                    origin: dyn_to_vec2(ox, oy)?,
                    half_extents: dyn_to_vec2(hx, hy)?,
                    angle_rad: dyn_to_f32(angle_rad)?,
                    direction: dyn_to_vec2(dx, dy)?,
                    max_distance: dyn_to_f32(max_dist)?,
                    layer_mask: clamp_u32(layer_mask),
                    exclude_bits: exclude.bits,
                    exclude_sensors,
                },
            )?)
        },
    );
    engine.register_fn(
        "overlap_point_2d",
        |ctx: NativeCallContext, px: Dynamic, py: Dynamic, layer_mask: i64, sensor_mode: i64| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = u8::try_from(sensor_mode).ok().filter(|&m| m <= 2) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapPoint {
                        point: dyn_to_vec2(px, py)?,
                        layer_mask: clamp_u32(layer_mask),
                        sensor_mode: mode,
                        exclude_bits: 0,
                        max_hits: RHAI_OVERLAP_CAP,
                    },
                )?,
            )
        },
    );
    engine.register_fn(
        "overlap_point_2d",
        |ctx: NativeCallContext,
         px: Dynamic,
         py: Dynamic,
         layer_mask: i64,
         sensor_mode: i64,
         exclude: EntityHandle| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = u8::try_from(sensor_mode).ok().filter(|&m| m <= 2) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapPoint {
                        point: dyn_to_vec2(px, py)?,
                        layer_mask: clamp_u32(layer_mask),
                        sensor_mode: mode,
                        exclude_bits: exclude.bits,
                        max_hits: RHAI_OVERLAP_CAP,
                    },
                )?,
            )
        },
    );
    engine.register_fn(
        "overlap_circle_2d",
        |ctx: NativeCallContext,
         cx: Dynamic,
         cy: Dynamic,
         radius: Dynamic,
         layer_mask: i64,
         sensor_mode: i64| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = u8::try_from(sensor_mode).ok().filter(|&m| m <= 2) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapCircle {
                        center: dyn_to_vec2(cx, cy)?,
                        radius: dyn_to_f32(radius)?,
                        layer_mask: clamp_u32(layer_mask),
                        sensor_mode: mode,
                        exclude_bits: 0,
                        max_hits: RHAI_OVERLAP_CAP,
                    },
                )?,
            )
        },
    );
    engine.register_fn(
        "overlap_circle_2d",
        |ctx: NativeCallContext,
         cx: Dynamic,
         cy: Dynamic,
         radius: Dynamic,
         layer_mask: i64,
         sensor_mode: i64,
         exclude: EntityHandle| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = u8::try_from(sensor_mode).ok().filter(|&m| m <= 2) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapCircle {
                        center: dyn_to_vec2(cx, cy)?,
                        radius: dyn_to_f32(radius)?,
                        layer_mask: clamp_u32(layer_mask),
                        sensor_mode: mode,
                        exclude_bits: exclude.bits,
                        max_hits: RHAI_OVERLAP_CAP,
                    },
                )?,
            )
        },
    );
    engine.register_fn(
        "closest_point_2d",
        |ctx: NativeCallContext, e: EntityHandle, px: Dynamic, py: Dynamic| {
            expect_opt_vec2(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::ClosestPoint {
                    entity_bits: e.bits,
                    point: dyn_to_vec2(px, py)?,
                },
            )?)
        },
    );
    engine.register_fn(
        "distance_2d",
        |ctx: NativeCallContext, a: EntityHandle, b: EntityHandle| {
            expect_opt_f64(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::Distance {
                    entity_a_bits: a.bits,
                    entity_b_bits: b.bits,
                },
            )?)
        },
    );
    engine.register_fn(
        "is_touching_2d",
        |ctx: NativeCallContext, a: EntityHandle, b: EntityHandle| {
            expect_bool(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::IsTouching {
                    entity_a_bits: a.bits,
                    entity_b_bits: b.bits,
                },
            )?)
        },
    );
}
