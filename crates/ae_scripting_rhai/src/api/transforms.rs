// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai entity transform, hierarchy, visibility, and bulk `BatchTransform` bindings supporting
//! both free-function (`translate(e, v)`) and method (`e.translate(v)`) syntax cleanly.

use super::helpers::{
    dyn_to_f32, dyn_to_vec3, dyn_to_vec4, expect_entity, expect_entity_array, expect_opt_vec3,
    expect_opt_vec4_array, push_deferred, query_host, runtime_err,
};
use crate::bridge::{RhaiDeferredOp, RhaiHostQuery, RhaiHostQueryResult};
use crate::types::{BatchTransform, EntityHandle, RhaiVec3};
use rhai::{Array, Dynamic, Engine, EvalAltResult, NativeCallContext};

pub(super) fn register_transforms(engine: &mut Engine) {
    register_write_transforms(engine);
    register_read_transforms(engine);
    register_batch_transforms(engine);
}

fn register_write_transforms(engine: &mut Engine) {
    engine.register_fn(
        "set_position",
        |ctx: NativeCallContext, e: EntityHandle, x: Dynamic, y: Dynamic, z: Dynamic| {
            let pos = dyn_to_vec3(x, y, z)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetPosition {
                    entity_bits: e.bits,
                    pos,
                },
            )
        },
    );
    engine.register_fn(
        "set_position",
        |ctx: NativeCallContext, e: EntityHandle, v: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetPosition {
                    entity_bits: e.bits,
                    pos: v.to_array(),
                },
            )
        },
    );

    engine.register_fn(
        "translate",
        |ctx: NativeCallContext, e: EntityHandle, dx: Dynamic, dy: Dynamic, dz: Dynamic| {
            let delta = dyn_to_vec3(dx, dy, dz)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::Translate {
                    entity_bits: e.bits,
                    delta,
                },
            )
        },
    );
    engine.register_fn(
        "translate",
        |ctx: NativeCallContext, e: EntityHandle, v: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::Translate {
                    entity_bits: e.bits,
                    delta: v.to_array(),
                },
            )
        },
    );

    engine.register_fn(
        "set_rotation_quat",
        |ctx: NativeCallContext,
         e: EntityHandle,
         x: Dynamic,
         y: Dynamic,
         z: Dynamic,
         w: Dynamic| {
            let quat = dyn_to_vec4(x, y, z, w)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetRotationQuat {
                    entity_bits: e.bits,
                    quat,
                },
            )
        },
    );

    engine.register_fn(
        "set_rotation_euler",
        |ctx: NativeCallContext, e: EntityHandle, pitch: Dynamic, yaw: Dynamic, roll: Dynamic| {
            let euler_deg = dyn_to_vec3(pitch, yaw, roll)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetRotationEulerDeg {
                    entity_bits: e.bits,
                    euler_deg,
                },
            )
        },
    );

    engine.register_fn(
        "look_at",
        |ctx: NativeCallContext, e: EntityHandle, target: RhaiVec3, up_hint: RhaiVec3| {
            query_host(
                &ctx,
                RhaiHostQuery::LookAt {
                    entity_bits: e.bits,
                    target: target.to_array(),
                    up_hint: up_hint.to_array(),
                },
            )
            .map(|_| ())
        },
    );

    engine.register_fn(
        "set_scale",
        |ctx: NativeCallContext, e: EntityHandle, sx: Dynamic, sy: Dynamic, sz: Dynamic| {
            let scale = dyn_to_vec3(sx, sy, sz)?;
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetScale {
                    entity_bits: e.bits,
                    scale,
                },
            )
        },
    );
    engine.register_fn(
        "set_scale",
        |ctx: NativeCallContext, e: EntityHandle, v: RhaiVec3| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetScale {
                    entity_bits: e.bits,
                    scale: v.to_array(),
                },
            )
        },
    );

    engine.register_fn(
        "set_parent",
        |ctx: NativeCallContext, child: EntityHandle, parent: EntityHandle| {
            if parent.is_valid() {
                push_deferred(
                    &ctx,
                    RhaiDeferredOp::SetParent {
                        child_bits: child.bits,
                        parent_bits: parent.bits,
                    },
                )
            } else {
                push_deferred(
                    &ctx,
                    RhaiDeferredOp::Unparent {
                        child_bits: child.bits,
                    },
                )
            }
        },
    );
    engine.register_fn("unparent", |ctx: NativeCallContext, child: EntityHandle| {
        push_deferred(
            &ctx,
            RhaiDeferredOp::Unparent {
                child_bits: child.bits,
            },
        )
    });

    engine.register_fn("despawn", |ctx: NativeCallContext, e: EntityHandle| {
        push_deferred(
            &ctx,
            RhaiDeferredOp::Despawn {
                entity_bits: e.bits,
            },
        )
    });

    engine.register_fn(
        "set_visible",
        |ctx: NativeCallContext, e: EntityHandle, visible: bool| {
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetVisible {
                    entity_bits: e.bits,
                    visible,
                },
            )
        },
    );
}

fn register_read_transforms(engine: &mut Engine) {
    engine.register_fn("get_position", |ctx: NativeCallContext, e: EntityHandle| {
        expect_opt_vec3(query_host(&ctx, RhaiHostQuery::GetPosition(e.bits))?)
    });
    engine.register_fn(
        "get_world_position",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec3(query_host(&ctx, RhaiHostQuery::GetWorldPosition(e.bits))?)
        },
    );
    engine.register_fn(
        "get_rotation_quat",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec4_array(query_host(&ctx, RhaiHostQuery::GetRotationQuat(e.bits))?)
        },
    );
    engine.register_fn(
        "get_rotation_euler",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec3(query_host(&ctx, RhaiHostQuery::GetRotationEuler(e.bits))?)
        },
    );
    engine.register_fn("get_forward", |ctx: NativeCallContext, e: EntityHandle| {
        expect_opt_vec3(query_host(&ctx, RhaiHostQuery::GetForward(e.bits))?)
    });
    engine.register_fn("get_right", |ctx: NativeCallContext, e: EntityHandle| {
        expect_opt_vec3(query_host(&ctx, RhaiHostQuery::GetRight(e.bits))?)
    });
    engine.register_fn("get_up", |ctx: NativeCallContext, e: EntityHandle| {
        expect_opt_vec3(query_host(&ctx, RhaiHostQuery::GetUp(e.bits))?)
    });
    engine.register_fn("get_scale", |ctx: NativeCallContext, e: EntityHandle| {
        expect_opt_vec3(query_host(&ctx, RhaiHostQuery::GetScale(e.bits))?)
    });
    engine.register_fn("get_parent", |ctx: NativeCallContext, e: EntityHandle| {
        expect_entity(query_host(&ctx, RhaiHostQuery::GetParent(e.bits))?)
    });
    engine.register_fn("get_children", |ctx: NativeCallContext, e: EntityHandle| {
        expect_entity_array(query_host(&ctx, RhaiHostQuery::GetChildren(e.bits))?)
    });

    engine.register_fn(
        "rotate_y",
        |ctx: NativeCallContext,
         e: EntityHandle,
         yaw_deg: Dynamic|
         -> Result<(), Box<EvalAltResult>> {
            let dyaw = dyn_to_f32(yaw_deg)?;
            let RhaiHostQueryResult::OptVec3(Some(current)) =
                query_host(&ctx, RhaiHostQuery::GetRotationEuler(e.bits))?
            else {
                return Ok(());
            };
            push_deferred(
                &ctx,
                RhaiDeferredOp::SetRotationEulerDeg {
                    entity_bits: e.bits,
                    euler_deg: [current[0], current[1] + dyaw, current[2]],
                },
            )
        },
    );
}

fn register_batch_transforms(engine: &mut Engine) {
    engine.register_fn(
        "batch_get_transforms",
        |ctx: NativeCallContext, entities: Array| -> Result<Array, Box<EvalAltResult>> {
            let mut ids = Vec::with_capacity(entities.len());
            for item in entities {
                if let Some(handle) = item.read_lock::<EntityHandle>() {
                    ids.push(handle.bits);
                }
            }
            match query_host(&ctx, RhaiHostQuery::BatchGetTransforms(ids))? {
                RhaiHostQueryResult::BatchTransforms(list) => {
                    Ok(list.into_iter().map(Dynamic::from).collect())
                }
                _ => Err(runtime_err(
                    "Unexpected host query response type (expected BatchTransforms)",
                )),
            }
        },
    );

    engine.register_fn(
        "batch_set_transforms",
        |ctx: NativeCallContext, items: Array| -> Result<(), Box<EvalAltResult>> {
            let mut batch = Vec::with_capacity(items.len());
            for item in items {
                if let Some(t) = item.read_lock::<BatchTransform>() {
                    batch.push(*t);
                }
            }
            push_deferred(&ctx, RhaiDeferredOp::BatchSetTransforms(batch))
        },
    );
}
