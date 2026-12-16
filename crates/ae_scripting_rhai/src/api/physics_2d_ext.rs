// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Extended Rhai 2D physics bindings: runtime collider toggling, multi-slot dynamic joints
//! with strict `opts_map` validation, motor/target slot updates, box/capsule overlaps, and
//! per-lane overlap truncation telemetry.

use super::helpers::{
    dyn_to_f32, dyn_to_vec2, expect_i64, expect_opt_bool, expect_opt_f64, expect_opt_vec2,
    expect_overlap_array, push_deferred, reset_overlap_telemetry, with_tag_ctx,
};
use super::physics_2d::{clamp_u32, p2d_query, push_p2d};
use crate::bridge::{RHAI_OVERLAP_CAP, RhaiDeferredOp, RhaiPhysics2DQuery};
use crate::types::{EntityHandle, RhaiVec2};
use ae_scripting::{
    DynamicJointKind2D, DynamicJointScriptSpec2D, MIN_COLLIDER_EXTENT_2D, Physics2DScriptCommand,
    ScriptLogLevel,
};
use rhai::{Dynamic, Engine, Map, NativeCallContext};

pub(super) fn register_physics_2d_ext(engine: &mut Engine) {
    register_collider_and_joint_controls(engine);
    register_box_capsule_overlaps(engine);
}

fn push_err_log(ctx: &NativeCallContext<'_>, message: String) {
    let _ = push_deferred(
        ctx,
        RhaiDeferredOp::Log {
            level: ScriptLogLevel::Error,
            message,
            source_file: None,
            source_line: None,
        },
    );
}

fn parse_sensor_mode_u8(mode: i64) -> Option<u8> {
    u8::try_from(mode).ok().filter(|&m| m <= 2)
}

fn parse_cap(max_hits: i64) -> Option<usize> {
    usize::try_from(max_hits).ok().filter(|&n| n > 0)
}

fn dyn_to_anchor2(val: Dynamic) -> Result<[f32; 2], String> {
    if let Some(v) = val.clone().try_cast::<crate::types::RhaiVec2>() {
        return if v.x.is_finite() && v.y.is_finite() {
            Ok(v.to_array())
        } else {
            Err("Non-finite Vec2 anchor".to_owned())
        };
    }
    if let Ok(arr) = val.into_array()
        && arr.len() == 2
    {
        let x = dyn_to_f32(arr[0].clone()).map_err(|e| e.to_string())?;
        let y = dyn_to_f32(arr[1].clone()).map_err(|e| e.to_string())?;
        return Ok([x, y]);
    }
    Err("Expected Vec2 or [x, y] array for joint anchor".to_owned())
}

fn dyn_to_finite_f32(val: Dynamic, key: &str) -> Result<f32, String> {
    dyn_to_f32(val).map_err(|e| format!("Invalid numeric value for '{key}': {e}"))
}

fn parse_opts_map(kind: DynamicJointKind2D, opts: Map) -> Result<DynamicJointScriptSpec2D, String> {
    let mut spec = DynamicJointScriptSpec2D {
        kind,
        ..DynamicJointScriptSpec2D::default()
    };
    let mut has_min_dist = false;
    let mut has_max_dist = false;

    for (key, val) in opts {
        match key.as_str() {
            "auto_anchor" => {
                spec.auto_anchor = val
                    .as_bool()
                    .map_err(|_| "Expected bool for 'auto_anchor'".to_owned())?;
            }
            "collide_connected" => {
                spec.collide_connected = val
                    .as_bool()
                    .map_err(|_| "Expected bool for 'collide_connected'".to_owned())?;
            }
            "local_anchor_a" => spec.local_anchor_a = dyn_to_anchor2(val)?,
            "local_anchor_b" => spec.local_anchor_b = dyn_to_anchor2(val)?,
            "target_point" => spec.target_point = dyn_to_anchor2(val)?,
            "break_force" => {
                let bf = dyn_to_finite_f32(val, "break_force")?;
                if bf <= 0.0 {
                    return Err("'break_force' must be strictly > 0.0".to_owned());
                }
                spec.break_force = Some(bf);
            }
            "break_torque" => {
                let bt = dyn_to_finite_f32(val, "break_torque")?;
                if bt <= 0.0 {
                    return Err("'break_torque' must be strictly > 0.0".to_owned());
                }
                spec.break_torque = Some(bt);
            }
            "enable_limits" => {
                spec.enable_limits = val
                    .as_bool()
                    .map_err(|_| "Expected bool for 'enable_limits'".to_owned())?;
            }
            "lower_rad" => spec.lower_rad = dyn_to_finite_f32(val, "lower_rad")?,
            "upper_rad" => spec.upper_rad = dyn_to_finite_f32(val, "upper_rad")?,
            "enable_motor" => {
                spec.enable_motor = val
                    .as_bool()
                    .map_err(|_| "Expected bool for 'enable_motor'".to_owned())?;
            }
            "motor_speed" => spec.motor_speed = dyn_to_finite_f32(val, "motor_speed")?,
            "max_motor_torque" => {
                let m = dyn_to_finite_f32(val, "max_motor_torque")?;
                if m < 0.0 {
                    return Err("'max_motor_torque' must be >= 0.0".to_owned());
                }
                spec.max_motor_torque = m;
            }
            "min_dist" => {
                let d = dyn_to_finite_f32(val, "min_dist")?;
                if d < 0.0 {
                    return Err("'min_dist' must be >= 0.0".to_owned());
                }
                spec.min_distance = Some(d);
                has_min_dist = true;
            }
            "max_dist" => {
                let d = dyn_to_finite_f32(val, "max_dist")?;
                if d < 0.0 {
                    return Err("'max_dist' must be >= 0.0".to_owned());
                }
                spec.max_distance = Some(d);
                has_max_dist = true;
            }
            "rest_length" => {
                let r = dyn_to_finite_f32(val, "rest_length")?;
                if r < 0.0 {
                    return Err("'rest_length' must be >= 0.0".to_owned());
                }
                spec.rest_length = r;
            }
            "frequency" => {
                let f = dyn_to_finite_f32(val, "frequency")?;
                if f <= 0.0 {
                    return Err("'frequency' must be strictly > 0.0".to_owned());
                }
                spec.frequency = f;
            }
            "damping_ratio" => {
                let d = dyn_to_finite_f32(val, "damping_ratio")?;
                if d < 0.0 {
                    return Err("'damping_ratio' must be >= 0.0".to_owned());
                }
                spec.damping_ratio = d;
            }
            "max_force" => {
                let f = dyn_to_finite_f32(val, "max_force")?;
                if f <= 0.0 {
                    return Err("'max_force' must be strictly > 0.0".to_owned());
                }
                spec.max_force = f;
            }
            unknown => {
                return Err(format!("Unknown attach_joint_2d option key '{unknown}'"));
            }
        }
    }

    if spec.enable_limits && spec.lower_rad > spec.upper_rad {
        return Err("'lower_rad' must be <= 'upper_rad'".to_owned());
    }
    if has_min_dist
        && has_max_dist
        && let (Some(mn), Some(mx)) = (spec.min_distance, spec.max_distance)
        && mn > mx
    {
        return Err("'min_dist' must be <= 'max_dist'".to_owned());
    }
    Ok(spec)
}

fn attach_joint_impl(
    ctx: &NativeCallContext<'_>,
    owner: EntityHandle,
    target_bits: u64,
    kind_str: &str,
    opts: Map,
) -> Result<i64, Box<rhai::EvalAltResult>> {
    let kind = match kind_str {
        "fixed" => DynamicJointKind2D::Fixed,
        "revolute" => DynamicJointKind2D::Revolute,
        "distance" => DynamicJointKind2D::Distance,
        "spring" => DynamicJointKind2D::Spring,
        "target" => DynamicJointKind2D::Target,
        other => {
            push_err_log(ctx, format!("Unknown attach_joint_2d kind '{other}'"));
            return Ok(0);
        }
    };
    let spec = match parse_opts_map(kind, opts) {
        Ok(s) => s,
        Err(err) => {
            push_err_log(ctx, err);
            return Ok(0);
        }
    };
    expect_i64(p2d_query(
        ctx,
        RhaiPhysics2DQuery::AttachDynamicJoint {
            owner_bits: owner.bits,
            target_bits,
            spec,
        },
    )?)
}

fn dyn_to_target_bits(target: Dynamic) -> Result<u64, String> {
    if target.is_unit() {
        return Ok(0);
    }
    if let Some(handle) = target.clone().try_cast::<EntityHandle>() {
        return Ok(handle.bits);
    }
    if let Some(n) = target.try_cast::<i64>() {
        return (n == 0)
            .then_some(0)
            .ok_or_else(|| "Expected EntityHandle, 0, or () for target body".to_owned());
    }
    Err("Expected EntityHandle, 0, or () for target body".to_owned())
}

fn attach_joint_from_map(
    ctx: &NativeCallContext<'_>,
    owner: EntityHandle,
    target: Dynamic,
    mut opts: Map,
) -> Result<i64, Box<rhai::EvalAltResult>> {
    let target_bits = match dyn_to_target_bits(target) {
        Ok(b) => b,
        Err(err) => {
            push_err_log(ctx, err);
            return Ok(0);
        }
    };
    let Some(kind_val) = opts.remove("kind") else {
        push_err_log(
            ctx,
            "attach_joint_2d options map missing required 'kind' field".to_owned(),
        );
        return Ok(0);
    };
    let Ok(kind_str) = kind_val.into_immutable_string() else {
        push_err_log(
            ctx,
            "Expected string for attach_joint_2d 'kind' option".to_owned(),
        );
        return Ok(0);
    };
    attach_joint_impl(ctx, owner, target_bits, kind_str.as_str(), opts)
}

fn register_collider_and_joint_controls(engine: &mut Engine) {
    engine.register_fn(
        "set_collider_2d_enabled",
        |ctx: NativeCallContext, e: EntityHandle, enabled: bool| {
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetColliderEnabled2D {
                    entity_bits: e.bits,
                    enabled,
                },
            )
        },
    );
    engine.register_fn(
        "get_collider_2d_enabled",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_bool(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::GetColliderEnabled(e.bits),
            )?)
        },
    );
    engine.register_fn(
        "set_collider_2d_size",
        |ctx: NativeCallContext, e: EntityHandle, w: Dynamic, h: Dynamic| {
            let size = dyn_to_vec2(w, h)?;
            if size[0] < MIN_COLLIDER_EXTENT_2D || size[1] < MIN_COLLIDER_EXTENT_2D {
                push_err_log(
                    &ctx,
                    format!(
                        "set_collider_2d_size rejected non-positive dimensions [{}, {}]",
                        size[0], size[1]
                    ),
                );
                return Ok(());
            }
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetColliderSize2D {
                    entity_bits: e.bits,
                    size,
                },
            )
        },
    );
    engine.register_fn(
        "set_collider_2d_size",
        |ctx: NativeCallContext, e: EntityHandle, size: RhaiVec2| {
            let arr = size.to_array();
            if !arr[0].is_finite()
                || !arr[1].is_finite()
                || arr[0] < MIN_COLLIDER_EXTENT_2D
                || arr[1] < MIN_COLLIDER_EXTENT_2D
            {
                push_err_log(
                    &ctx,
                    format!(
                        "set_collider_2d_size rejected invalid Vec2 [{}, {}]",
                        arr[0], arr[1]
                    ),
                );
                return Ok(());
            }
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetColliderSize2D {
                    entity_bits: e.bits,
                    size: arr,
                },
            )
        },
    );
    engine.register_fn(
        "get_collider_2d_size",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec2(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::GetColliderSize(e.bits),
            )?)
        },
    );
    engine.register_fn(
        "set_collider_2d_offset",
        |ctx: NativeCallContext, e: EntityHandle, x: Dynamic, y: Dynamic| {
            let offset = dyn_to_vec2(x, y)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetColliderOffset2D {
                    entity_bits: e.bits,
                    offset,
                },
            )
        },
    );
    engine.register_fn(
        "set_collider_2d_offset",
        |ctx: NativeCallContext, e: EntityHandle, offset: RhaiVec2| {
            let arr = offset.to_array();
            if !arr[0].is_finite() || !arr[1].is_finite() {
                push_err_log(
                    &ctx,
                    "Non-finite Vec2 offset rejected by set_collider_2d_offset".to_owned(),
                );
                return Ok(());
            }
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetColliderOffset2D {
                    entity_bits: e.bits,
                    offset: arr,
                },
            )
        },
    );
    engine.register_fn(
        "get_collider_2d_offset",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec2(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::GetColliderOffset(e.bits),
            )?)
        },
    );
    engine.register_fn(
        "set_gravity_scale_2d",
        |ctx: NativeCallContext, e: EntityHandle, scale: Dynamic| {
            let gravity_scale = dyn_to_f32(scale)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetGravityScale2D {
                    entity_bits: e.bits,
                    gravity_scale,
                },
            )
        },
    );
    engine.register_fn(
        "get_gravity_scale_2d",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_f64(p2d_query(
                &ctx,
                RhaiPhysics2DQuery::GetGravityScale(e.bits),
            )?)
        },
    );
    engine.register_fn(
        "attach_joint_2d",
        |ctx: NativeCallContext, owner: EntityHandle, target: Dynamic, opts: Map| {
            attach_joint_from_map(&ctx, owner, target, opts)
        },
    );
    engine.register_fn(
        "attach_joint_2d",
        |ctx: NativeCallContext, owner: EntityHandle, target: Dynamic, kind: &str, opts: Map| {
            let target_bits = match dyn_to_target_bits(target) {
                Ok(b) => b,
                Err(err) => {
                    push_err_log(&ctx, err);
                    return Ok(0);
                }
            };
            attach_joint_impl(&ctx, owner, target_bits, kind, opts)
        },
    );
    engine.register_fn(
        "detach_joint_2d",
        |ctx: NativeCallContext, owner: EntityHandle, joint_id: i64| {
            let slot_token = u64::try_from(joint_id).unwrap_or(0);
            if slot_token == 0 {
                return Ok(());
            }
            push_p2d(
                &ctx,
                Physics2DScriptCommand::DetachDynamicJoint2D {
                    owner_bits: owner.bits,
                    slot_token,
                },
            )
        },
    );
    engine.register_fn(
        "is_joint_2d_alive",
        |ctx: NativeCallContext, owner: EntityHandle, joint_id: i64| {
            let slot_token = u64::try_from(joint_id).unwrap_or(0);
            if slot_token == 0 {
                return Ok(false);
            }
            let res = p2d_query(
                &ctx,
                RhaiPhysics2DQuery::IsJointAlive {
                    owner_bits: owner.bits,
                    slot_token,
                },
            )?;
            super::helpers::expect_bool(res)
        },
    );
    engine.register_fn(
        "set_joint_motor_2d",
        |ctx: NativeCallContext,
         owner: EntityHandle,
         joint_id: i64,
         enabled: bool,
         speed: Dynamic,
         max_force_or_torque: Dynamic| {
            let slot_token = u64::try_from(joint_id).unwrap_or(0);
            let s = dyn_to_f32(speed)?;
            let m = dyn_to_f32(max_force_or_torque)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetJointMotor2D {
                    owner_bits: owner.bits,
                    slot_token,
                    enabled,
                    speed: s,
                    max_force_or_torque: m,
                },
            )
        },
    );
    engine.register_fn(
        "set_target_joint_2d",
        |ctx: NativeCallContext, owner: EntityHandle, joint_id: i64, x: Dynamic, y: Dynamic| {
            let slot_token = u64::try_from(joint_id).unwrap_or(0);
            let target = dyn_to_vec2(x, y)?;
            push_p2d(
                &ctx,
                Physics2DScriptCommand::SetTargetJoint2D {
                    entity_bits: owner.bits,
                    slot_token,
                    target,
                },
            )
        },
    );
}

fn register_box_capsule_overlaps(engine: &mut Engine) {
    engine.register_fn(
        "overlap_box_2d",
        |ctx: NativeCallContext,
         cx: Dynamic,
         cy: Dynamic,
         hx: Dynamic,
         hy: Dynamic,
         angle_rad: Dynamic,
         layer_mask: i64,
         sensor_mode: i64| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = parse_sensor_mode_u8(sensor_mode) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapBox {
                        center: dyn_to_vec2(cx, cy)?,
                        half_extents: dyn_to_vec2(hx, hy)?,
                        angle_rad: dyn_to_f32(angle_rad)?,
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
        "overlap_box_2d",
        |ctx: NativeCallContext,
         cx: Dynamic,
         cy: Dynamic,
         hx: Dynamic,
         hy: Dynamic,
         angle_rad: Dynamic,
         layer_mask: i64,
         sensor_mode: i64,
         exclude: EntityHandle| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = parse_sensor_mode_u8(sensor_mode) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapBox {
                        center: dyn_to_vec2(cx, cy)?,
                        half_extents: dyn_to_vec2(hx, hy)?,
                        angle_rad: dyn_to_f32(angle_rad)?,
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
        "overlap_box_2d",
        |ctx: NativeCallContext,
         cx: Dynamic,
         cy: Dynamic,
         hx: Dynamic,
         hy: Dynamic,
         angle_rad: Dynamic,
         layer_mask: i64,
         sensor_mode: i64,
         exclude: EntityHandle,
         max_hits: i64| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = parse_sensor_mode_u8(sensor_mode) else {
                return Ok(rhai::Array::new());
            };
            let Some(cap) = parse_cap(max_hits) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapBox {
                        center: dyn_to_vec2(cx, cy)?,
                        half_extents: dyn_to_vec2(hx, hy)?,
                        angle_rad: dyn_to_f32(angle_rad)?,
                        layer_mask: clamp_u32(layer_mask),
                        sensor_mode: mode,
                        exclude_bits: exclude.bits,
                        max_hits: cap,
                    },
                )?,
            )
        },
    );
    engine.register_fn(
        "overlap_capsule_2d",
        |ctx: NativeCallContext,
         x0: Dynamic,
         y0: Dynamic,
         x1: Dynamic,
         y1: Dynamic,
         radius: Dynamic,
         layer_mask: i64,
         sensor_mode: i64| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = parse_sensor_mode_u8(sensor_mode) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapCapsule {
                        p0: dyn_to_vec2(x0, y0)?,
                        p1: dyn_to_vec2(x1, y1)?,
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
        "overlap_capsule_2d",
        |ctx: NativeCallContext,
         x0: Dynamic,
         y0: Dynamic,
         x1: Dynamic,
         y1: Dynamic,
         radius: Dynamic,
         layer_mask: i64,
         sensor_mode: i64,
         exclude: EntityHandle| {
            reset_overlap_telemetry(&ctx)?;
            let Some(mode) = parse_sensor_mode_u8(sensor_mode) else {
                return Ok(rhai::Array::new());
            };
            expect_overlap_array(
                &ctx,
                p2d_query(
                    &ctx,
                    RhaiPhysics2DQuery::OverlapCapsule {
                        p0: dyn_to_vec2(x0, y0)?,
                        p1: dyn_to_vec2(x1, y1)?,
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
    engine.register_fn("overlap_last_total_count", |ctx: NativeCallContext| {
        with_tag_ctx(&ctx, |tag| Ok(i64::from(tag.overlap_telemetry().0)))
    });
    engine.register_fn("overlap_last_truncated", |ctx: NativeCallContext| {
        with_tag_ctx(&ctx, |tag| Ok(tag.overlap_telemetry().1))
    });
}
