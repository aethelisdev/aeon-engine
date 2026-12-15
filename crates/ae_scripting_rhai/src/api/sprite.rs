// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai bindings for `SpriteRenderer` mutations, HDR RGB/Alpha tint clamping, non-blocking
//! texture path resolution, and write-through shadow reads across all 10 component fields.

use super::helpers::{
    expect_bool, expect_i64, expect_opt_bool, expect_opt_vec2, expect_opt_vec4_array,
    push_deferred, query_host, runtime_err,
};
use crate::bridge::{RhaiDeferredOp, RhaiHostQuery, RhaiHostQueryResult, RhaiSpriteQuery};
use crate::types::{EntityHandle, RhaiColorRgba, RhaiVec2};
use ae_plugin_api::SpriteDrawMode;
use ae_scripting::{
    SpriteScriptCommand, sanitize_sprite_tint, validate_sprite_draw_mode, validate_sprite_size,
    validate_sprite_uv_rect,
};
use rhai::{Array, Dynamic, Engine, EvalAltResult, NativeCallContext};

pub(super) fn register_sprite(engine: &mut Engine) {
    register_sprite_writes(engine);
    register_sprite_reads(engine);
}

#[inline]
fn dyn_num_raw(value: Dynamic) -> Result<f32, Box<EvalAltResult>> {
    if let Ok(f) = value.as_float() {
        Ok(f as f32)
    } else if let Ok(i) = value.as_int() {
        Ok(i as f32)
    } else {
        Err(runtime_err(format!(
            "Expected numeric value, found {}",
            value.type_name()
        )))
    }
}

fn push_sprite_if_valid(
    ctx: &NativeCallContext<'_>,
    entity_bits: u64,
    cmd: SpriteScriptCommand,
) -> Result<bool, Box<EvalAltResult>> {
    if entity_bits == 0 {
        return Ok(false);
    }
    push_deferred(ctx, RhaiDeferredOp::Sprite(cmd))?;
    Ok(true)
}

fn sprite_query(
    ctx: &NativeCallContext<'_>,
    q: RhaiSpriteQuery,
) -> Result<RhaiHostQueryResult, Box<EvalAltResult>> {
    query_host(ctx, RhaiHostQuery::Sprite(q))
}

fn register_sprite_writes(engine: &mut Engine) {
    engine.register_fn(
        "sprite_set_enabled",
        |ctx: NativeCallContext, e: EntityHandle, enabled: bool| {
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetEnabled {
                    entity_bits: e.bits,
                    enabled,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_texture",
        |ctx: NativeCallContext, e: EntityHandle, asset_path: &str| {
            expect_bool(sprite_query(
                &ctx,
                RhaiSpriteQuery::SetTexture {
                    entity_bits: e.bits,
                    asset_path: asset_path.to_owned(),
                },
            )?)
        },
    );
    engine.register_fn(
        "sprite_set_size",
        |ctx: NativeCallContext, e: EntityHandle, w: Dynamic, h: Dynamic| {
            let Some(clean) = validate_sprite_size([dyn_num_raw(w)?, dyn_num_raw(h)?]) else {
                return Ok(false);
            };
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetSize {
                    entity_bits: e.bits,
                    size: clean,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_size",
        |ctx: NativeCallContext, e: EntityHandle, size: RhaiVec2| {
            let Some(clean) = validate_sprite_size(size.to_array()) else {
                return Ok(false);
            };
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetSize {
                    entity_bits: e.bits,
                    size: clean,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_draw_mode",
        |ctx: NativeCallContext, e: EntityHandle, mode: &str| {
            let parsed = match mode.to_ascii_lowercase().as_str() {
                "simple" => SpriteDrawMode::Simple,
                "tiled" => SpriteDrawMode::Tiled,
                "sliced" => SpriteDrawMode::sliced(0.25, 0.25, 0.25, 0.25),
                _ => return Ok(false),
            };
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetDrawMode {
                    entity_bits: e.bits,
                    draw_mode: parsed,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_draw_mode",
        |ctx: NativeCallContext, e: EntityHandle, mode: &str, borders: Array| {
            let lower = mode.to_ascii_lowercase();
            let parsed = if lower == "simple" {
                SpriteDrawMode::Simple
            } else if lower == "tiled" {
                SpriteDrawMode::Tiled
            } else if lower == "sliced" && borders.len() == 4 {
                let b = [
                    dyn_num_raw(borders[0].clone())?,
                    dyn_num_raw(borders[1].clone())?,
                    dyn_num_raw(borders[2].clone())?,
                    dyn_num_raw(borders[3].clone())?,
                ];
                let Some(valid) = validate_sprite_draw_mode(SpriteDrawMode::Sliced { borders: b })
                else {
                    return Ok(false);
                };
                valid
            } else {
                return Ok(false);
            };
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetDrawMode {
                    entity_bits: e.bits,
                    draw_mode: parsed,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_draw_mode",
        |ctx: NativeCallContext,
         e: EntityHandle,
         left: Dynamic,
         bottom: Dynamic,
         right: Dynamic,
         top: Dynamic| {
            let borders = [
                dyn_num_raw(left)?,
                dyn_num_raw(bottom)?,
                dyn_num_raw(right)?,
                dyn_num_raw(top)?,
            ];
            let Some(valid) = validate_sprite_draw_mode(SpriteDrawMode::Sliced { borders }) else {
                return Ok(false);
            };
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetDrawMode {
                    entity_bits: e.bits,
                    draw_mode: valid,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_tint",
        |ctx: NativeCallContext,
         e: EntityHandle,
         r: Dynamic,
         g: Dynamic,
         b: Dynamic,
         a: Dynamic| {
            let Some(clean) = sanitize_sprite_tint([
                dyn_num_raw(r)?,
                dyn_num_raw(g)?,
                dyn_num_raw(b)?,
                dyn_num_raw(a)?,
            ]) else {
                return Ok(false);
            };
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetTint {
                    entity_bits: e.bits,
                    tint: clean,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_tint",
        |ctx: NativeCallContext, e: EntityHandle, rgba: RhaiColorRgba| {
            let Some(clean) = sanitize_sprite_tint([rgba.r, rgba.g, rgba.b, rgba.a]) else {
                return Ok(false);
            };
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetTint {
                    entity_bits: e.bits,
                    tint: clean,
                },
            )
        },
    );
    register_sprite_flip_sorting_uv(engine);
}

fn register_sprite_flip_sorting_uv(engine: &mut Engine) {
    engine.register_fn(
        "sprite_set_flip_x",
        |ctx: NativeCallContext, e: EntityHandle, flip_x: bool| {
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetFlip {
                    entity_bits: e.bits,
                    flip_x: Some(flip_x),
                    flip_y: None,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_flip_y",
        |ctx: NativeCallContext, e: EntityHandle, flip_y: bool| {
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetFlip {
                    entity_bits: e.bits,
                    flip_x: None,
                    flip_y: Some(flip_y),
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_flip",
        |ctx: NativeCallContext, e: EntityHandle, flip_x: bool, flip_y: bool| {
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetFlip {
                    entity_bits: e.bits,
                    flip_x: Some(flip_x),
                    flip_y: Some(flip_y),
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_sorting_layer",
        |ctx: NativeCallContext, e: EntityHandle, layer: i64| {
            let layer_i32 =
                i32::try_from(layer.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0);
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetSorting {
                    entity_bits: e.bits,
                    sorting_layer: Some(layer_i32),
                    order_in_layer: None,
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_order_in_layer",
        |ctx: NativeCallContext, e: EntityHandle, order: i64| {
            let order_i32 =
                i32::try_from(order.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0);
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetSorting {
                    entity_bits: e.bits,
                    sorting_layer: None,
                    order_in_layer: Some(order_i32),
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_sorting",
        |ctx: NativeCallContext, e: EntityHandle, layer: i64, order: i64| {
            let layer_i32 =
                i32::try_from(layer.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0);
            let order_i32 =
                i32::try_from(order.clamp(i64::from(i32::MIN), i64::from(i32::MAX))).unwrap_or(0);
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetSorting {
                    entity_bits: e.bits,
                    sorting_layer: Some(layer_i32),
                    order_in_layer: Some(order_i32),
                },
            )
        },
    );
    engine.register_fn(
        "sprite_set_uv_rect",
        |ctx: NativeCallContext,
         e: EntityHandle,
         u0: Dynamic,
         v0: Dynamic,
         u1: Dynamic,
         v1: Dynamic| {
            let Some(clean) = validate_sprite_uv_rect([
                dyn_num_raw(u0)?,
                dyn_num_raw(v0)?,
                dyn_num_raw(u1)?,
                dyn_num_raw(v1)?,
            ]) else {
                return Ok(false);
            };
            push_sprite_if_valid(
                &ctx,
                e.bits,
                SpriteScriptCommand::SetUvRect {
                    entity_bits: e.bits,
                    uv_rect: clean,
                },
            )
        },
    );
}

fn expect_opt_int(res: RhaiHostQueryResult) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptInt(Some(v)) => Ok(Dynamic::from(i64::from(v))),
        RhaiHostQueryResult::OptInt(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptInt)",
        )),
    }
}

fn expect_opt_draw_mode(res: RhaiHostQueryResult) -> Result<Dynamic, Box<EvalAltResult>> {
    match res {
        RhaiHostQueryResult::OptSpriteDrawMode(Some(mode)) => Ok(Dynamic::from(match mode {
            SpriteDrawMode::Simple => "simple",
            SpriteDrawMode::Sliced { .. } => "sliced",
            SpriteDrawMode::Tiled => "tiled",
        })),
        RhaiHostQueryResult::OptSpriteDrawMode(None) => Ok(Dynamic::UNIT),
        _ => Err(runtime_err(
            "Unexpected host query response type (expected OptSpriteDrawMode)",
        )),
    }
}

fn register_sprite_reads(engine: &mut Engine) {
    engine.register_fn(
        "sprite_get_enabled",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_bool(sprite_query(&ctx, RhaiSpriteQuery::GetEnabled(e.bits))?)
        },
    );
    engine.register_fn(
        "sprite_get_texture_id",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_i64(sprite_query(&ctx, RhaiSpriteQuery::GetTextureId(e.bits))?)
        },
    );
    engine.register_fn(
        "sprite_get_size",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec2(sprite_query(&ctx, RhaiSpriteQuery::GetSize(e.bits))?)
        },
    );
    engine.register_fn(
        "sprite_get_draw_mode",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_draw_mode(sprite_query(&ctx, RhaiSpriteQuery::GetDrawMode(e.bits))?)
        },
    );
    engine.register_fn(
        "sprite_get_sliced_borders",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec4_array(sprite_query(
                &ctx,
                RhaiSpriteQuery::GetSlicedBorders(e.bits),
            )?)
        },
    );
    engine.register_fn(
        "sprite_get_tint",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec4_array(sprite_query(&ctx, RhaiSpriteQuery::GetTint(e.bits))?)
        },
    );
    engine.register_fn(
        "sprite_get_flip_x",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_bool(sprite_query(&ctx, RhaiSpriteQuery::GetFlipX(e.bits))?)
        },
    );
    engine.register_fn(
        "sprite_get_flip_y",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_bool(sprite_query(&ctx, RhaiSpriteQuery::GetFlipY(e.bits))?)
        },
    );
    engine.register_fn(
        "sprite_get_sorting_layer",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_int(sprite_query(
                &ctx,
                RhaiSpriteQuery::GetSortingLayer(e.bits),
            )?)
        },
    );
    engine.register_fn(
        "sprite_get_order_in_layer",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_int(sprite_query(
                &ctx,
                RhaiSpriteQuery::GetOrderInLayer(e.bits),
            )?)
        },
    );
    engine.register_fn(
        "sprite_get_uv_rect",
        |ctx: NativeCallContext, e: EntityHandle| {
            expect_opt_vec4_array(sprite_query(&ctx, RhaiSpriteQuery::GetUvRect(e.bits))?)
        },
    );
}
