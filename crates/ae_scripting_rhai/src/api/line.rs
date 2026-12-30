// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai bindings for `LineRenderer` ribbon geometry, GPU style properties, shadow-merged
//! read queries across all 8 [`ae_scripting::LineSnapshot`] fields, and deferred bakes.

use super::helpers::{
    dyn_num_raw, expect_i64, expect_opt_bool, expect_opt_f64, expect_opt_vec2, push_deferred,
    query_host,
};
use crate::bridge::{RhaiDeferredOp, RhaiHostQuery};
use crate::types::{EntityHandle, RhaiVec2, RhaiVec3};
use ae_scripting::{
    LineScriptCommand, MAX_LINE_POINTS_PER_CALL, sanitize_line_emissive, sanitize_line_point,
    sanitize_line_tolerance, sanitize_line_uv_scroll, sanitize_line_width,
};
use rhai::{Array, Dynamic, Engine, EvalAltResult, NativeCallContext};

/// Read-only `LineRenderer` metadata queries routed into `LineReadCache` + `LineWriteShadow`.
#[derive(Debug, Clone, Copy)]
pub enum RhaiLineQuery {
    /// Reads `LineRenderer::enabled` (`None` when entity has no `LineRenderer`).
    Enabled(u64),
    /// Reads `LineRenderer::points.len()` (`-1` when absent).
    PointCount(u64),
    /// Reads `LineRenderer::width_multiplier` (`None` when absent).
    WidthMultiplier(u64),
    /// Reads `LineRenderer::closed_loop` (`None` when absent).
    ClosedLoop(u64),
    /// Reads `LineRenderer::uv_scroll` (`None` when absent).
    UvScroll(u64),
    /// Reads `LineRenderer::emissive_intensity` (`None` when absent).
    EmissiveIntensity(u64),
    /// Reads `LineRenderer::sorting_layer` (`None` when absent).
    SortingLayer(u64),
    /// Reads `LineRenderer::order_in_layer` (`None` when absent).
    OrderInLayer(u64),
}

pub(super) fn register_line(engine: &mut Engine) {
    register_line_writes(engine);
    register_line_reads(engine);
}

fn push_line_if_valid(
    ctx: &NativeCallContext<'_>,
    entity_bits: u64,
    cmd: LineScriptCommand,
) -> Result<bool, Box<EvalAltResult>> {
    if entity_bits == 0 {
        return Ok(false);
    }
    push_deferred(ctx, RhaiDeferredOp::Line(cmd))?;
    Ok(true)
}

fn dyn_finite_f32(item: &Dynamic) -> Option<f32> {
    let val = if let Some(f) = item.read_lock::<rhai::FLOAT>() {
        *f as f32
    } else {
        *item.read_lock::<rhai::INT>()? as f32
    };
    val.is_finite().then_some(val)
}

fn parse_points_3d(arr: Array) -> Option<Vec<[f32; 3]>> {
    if arr.len() > MAX_LINE_POINTS_PER_CALL {
        return None;
    }
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(v) = item.read_lock::<RhaiVec3>() {
            let p = [v.x, v.y, v.z];
            out.push(sanitize_line_point(p)?);
        } else if let Some(inner) = item.read_lock::<Array>()
            && inner.len() == 3
        {
            let p = [
                dyn_finite_f32(&inner[0])?,
                dyn_finite_f32(&inner[1])?,
                dyn_finite_f32(&inner[2])?,
            ];
            out.push(p);
        } else {
            return None;
        }
    }
    Some(out)
}

fn parse_points_2d(arr: Array) -> Option<Vec<[f32; 2]>> {
    if arr.len() > MAX_LINE_POINTS_PER_CALL {
        return None;
    }
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(v) = item.read_lock::<RhaiVec2>() {
            if !v.x.is_finite() || !v.y.is_finite() {
                return None;
            }
            out.push([v.x, v.y]);
        } else if let Some(inner) = item.read_lock::<Array>()
            && inner.len() == 2
        {
            out.push([dyn_finite_f32(&inner[0])?, dyn_finite_f32(&inner[1])?]);
        } else {
            return None;
        }
    }
    Some(out)
}

fn register_line_writes(engine: &mut Engine) {
    engine.register_fn(
        "line_set_enabled",
        |ctx: NativeCallContext, e: EntityHandle, enabled: bool| {
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetEnabled {
                    entity_bits: e.bits,
                    enabled,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_points",
        |ctx: NativeCallContext, e: EntityHandle, pts: Array| {
            let Some(points) = parse_points_3d(pts) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetPoints {
                    entity_bits: e.bits,
                    points,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_points_2d",
        |ctx: NativeCallContext, e: EntityHandle, pts: Array| {
            let Some(points) = parse_points_2d(pts) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetPoints2D {
                    entity_bits: e.bits,
                    points,
                    z: 0.0,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_points_2d",
        |ctx: NativeCallContext, e: EntityHandle, pts: Array, z: Dynamic| {
            let z_val = dyn_num_raw(z)?;
            if !z_val.is_finite() {
                return Ok(false);
            }
            let Some(points) = parse_points_2d(pts) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetPoints2D {
                    entity_bits: e.bits,
                    points,
                    z: z_val,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_point",
        |ctx: NativeCallContext, e: EntityHandle, index: i64, p: RhaiVec3| {
            if index < 0 {
                return Ok(false);
            }
            let Some(point) = sanitize_line_point([p.x, p.y, p.z]) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetPoint {
                    entity_bits: e.bits,
                    index: index as usize,
                    point,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_width_multiplier",
        |ctx: NativeCallContext, e: EntityHandle, width: Dynamic| {
            let Some(clean) = sanitize_line_width(dyn_num_raw(width)?) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetWidthMultiplier {
                    entity_bits: e.bits,
                    width: clean,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_uv_scroll",
        |ctx: NativeCallContext, e: EntityHandle, u: Dynamic, v: Dynamic| {
            let Some(scroll) = sanitize_line_uv_scroll([dyn_num_raw(u)?, dyn_num_raw(v)?]) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetUvScroll {
                    entity_bits: e.bits,
                    scroll,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_uv_scroll",
        |ctx: NativeCallContext, e: EntityHandle, scroll: RhaiVec2| {
            let Some(clean) = sanitize_line_uv_scroll([scroll.x, scroll.y]) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetUvScroll {
                    entity_bits: e.bits,
                    scroll: clean,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_emissive_intensity",
        |ctx: NativeCallContext, e: EntityHandle, intensity: Dynamic| {
            let Some(clean) = sanitize_line_emissive(dyn_num_raw(intensity)?) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetEmissiveIntensity {
                    entity_bits: e.bits,
                    intensity: clean,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_closed_loop",
        |ctx: NativeCallContext, e: EntityHandle, closed: bool| {
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetClosedLoop {
                    entity_bits: e.bits,
                    closed,
                },
            )
        },
    );
    engine.register_fn(
        "line_set_sorting",
        |ctx: NativeCallContext, e: EntityHandle, layer: i64, order: i64| {
            let sorting_layer = i32::try_from(layer).ok();
            let order_in_layer = i32::try_from(order).ok();
            if sorting_layer.is_none() || order_in_layer.is_none() {
                return Ok(false);
            }
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::SetSorting {
                    entity_bits: e.bits,
                    sorting_layer,
                    order_in_layer,
                },
            )
        },
    );
    engine.register_fn(
        "line_bake_to_model",
        |ctx: NativeCallContext,
         src: EntityHandle,
         target: EntityHandle|
         -> Result<bool, Box<EvalAltResult>> {
            if src.bits == 0 || target.bits == 0 {
                return Ok(false);
            }
            push_deferred(
                &ctx,
                RhaiDeferredOp::Line(LineScriptCommand::BakeToModel {
                    entity_bits: src.bits,
                    target_entity_bits: target.bits,
                }),
            )?;
            Ok(true)
        },
    );
    engine.register_fn(
        "line_bake_to_collider_2d",
        |ctx: NativeCallContext, e: EntityHandle, tolerance: Dynamic| {
            let Some(clean) = sanitize_line_tolerance(dyn_num_raw(tolerance)?) else {
                return Ok(false);
            };
            push_line_if_valid(
                &ctx,
                e.bits,
                LineScriptCommand::BakeToCollider2D {
                    entity_bits: e.bits,
                    tolerance: clean,
                },
            )
        },
    );
}

fn expect_opt_i64_dyn(
    res: crate::bridge::RhaiHostQueryResult,
) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        crate::bridge::RhaiHostQueryResult::OptInt(Some(v)) => Ok(Dynamic::from_int(i64::from(v))),
        crate::bridge::RhaiHostQueryResult::OptInt(None) => Ok(Dynamic::UNIT),
        _ => Err("Unexpected host query result for line sorting".into()),
    }
}

fn register_line_reads(engine: &mut Engine) {
    engine.register_fn(
        "line_get_enabled",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_bool(query_host(
                &ctx,
                RhaiHostQuery::Line(RhaiLineQuery::Enabled(e.bits)),
            )?)
        },
    );
    engine.register_fn(
        "line_get_point_count",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_i64(query_host(
                &ctx,
                RhaiHostQuery::Line(RhaiLineQuery::PointCount(e.bits)),
            )?)
        },
    );
    engine.register_fn(
        "line_get_width_multiplier",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_f64(query_host(
                &ctx,
                RhaiHostQuery::Line(RhaiLineQuery::WidthMultiplier(e.bits)),
            )?)
        },
    );
    engine.register_fn(
        "line_get_closed_loop",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_bool(query_host(
                &ctx,
                RhaiHostQuery::Line(RhaiLineQuery::ClosedLoop(e.bits)),
            )?)
        },
    );
    engine.register_fn(
        "line_get_uv_scroll",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec2(query_host(
                &ctx,
                RhaiHostQuery::Line(RhaiLineQuery::UvScroll(e.bits)),
            )?)
        },
    );
    engine.register_fn(
        "line_get_emissive_intensity",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_f64(query_host(
                &ctx,
                RhaiHostQuery::Line(RhaiLineQuery::EmissiveIntensity(e.bits)),
            )?)
        },
    );
    engine.register_fn(
        "line_get_sorting_layer",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_i64_dyn(query_host(
                &ctx,
                RhaiHostQuery::Line(RhaiLineQuery::SortingLayer(e.bits)),
            )?)
        },
    );
    engine.register_fn(
        "line_get_order_in_layer",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_i64_dyn(query_host(
                &ctx,
                RhaiHostQuery::Line(RhaiLineQuery::OrderInLayer(e.bits)),
            )?)
        },
    );
}
