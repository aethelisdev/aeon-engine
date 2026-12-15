// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai sprite read/texture query envelope and host execution routing with write-through
//! shadow merging (`SpriteWriteShadow`).

use super::ops::RhaiHostQueryResult;
use ae_plugin_api::SpriteDrawMode;
use ae_scripting::{ScriptHostContext, SpriteWriteShadow};

/// Synchronous `SpriteRenderer` read and non-blocking texture assignment queries issued from Rhai.
#[derive(Debug, Clone)]
pub enum RhaiSpriteQuery {
    /// Reads `SpriteRenderer::enabled` (`None` if no sprite component).
    GetEnabled(u64),
    /// Reads `SpriteRenderer::texture` ID (`0` when untextured/absent).
    GetTextureId(u64),
    /// Reads `SpriteRenderer::size` (`None` if absent).
    GetSize(u64),
    /// Reads `SpriteRenderer::draw_mode` kind and borders (`None` if absent).
    GetDrawMode(u64),
    /// Reads 9-slice border thicknesses `[L, B, R, T]` when `draw_mode == Sliced`, else `None`.
    GetSlicedBorders(u64),
    /// Reads `SpriteRenderer::tint` `[r, g, b, a]` (`None` if absent).
    GetTint(u64),
    /// Reads `SpriteRenderer::flip_x` (`None` if absent).
    GetFlipX(u64),
    /// Reads `SpriteRenderer::flip_y` (`None` if absent).
    GetFlipY(u64),
    /// Reads `SpriteRenderer::sorting_layer` (`None` if absent).
    GetSortingLayer(u64),
    /// Reads `SpriteRenderer::order_in_layer` (`None` if absent).
    GetOrderInLayer(u64),
    /// Reads `SpriteRenderer::uv_rect` `[u0, v0, u1, v1]` (`None` if absent).
    GetUvRect(u64),
    /// Non-blocking texture resolution & immediate write-through shadow update (`-> bool`).
    SetTexture {
        /// Target entity packed bits.
        entity_bits: u64,
        /// Asset path relative to project content root.
        asset_path: String,
    },
}

/// Resolves a synchronous Rhai sprite query against `ctx` and the caller lane's `shadow`.
#[must_use]
pub fn resolve_sprite_query(
    query: RhaiSpriteQuery,
    ctx: &mut ScriptHostContext<'_>,
    shadow: &mut SpriteWriteShadow,
) -> RhaiHostQueryResult {
    match query {
        RhaiSpriteQuery::GetEnabled(e) => {
            RhaiHostQueryResult::OptBool(ctx.sprite_get_enabled(e, Some(shadow)))
        }
        RhaiSpriteQuery::GetTextureId(e) => {
            RhaiHostQueryResult::Int(ctx.sprite_get_texture_id(e, Some(shadow)).unwrap_or(0) as i64)
        }
        RhaiSpriteQuery::GetSize(e) => {
            RhaiHostQueryResult::OptVec2(ctx.sprite_get_size(e, Some(shadow)))
        }
        RhaiSpriteQuery::GetDrawMode(e) => {
            RhaiHostQueryResult::OptSpriteDrawMode(ctx.sprite_get_draw_mode(e, Some(shadow)))
        }
        RhaiSpriteQuery::GetSlicedBorders(e) => {
            RhaiHostQueryResult::OptVec4(match ctx.sprite_get_draw_mode(e, Some(shadow)) {
                Some(SpriteDrawMode::Sliced { borders }) => Some(borders),
                _ => None,
            })
        }
        RhaiSpriteQuery::GetTint(e) => {
            RhaiHostQueryResult::OptVec4(ctx.sprite_get_tint(e, Some(shadow)))
        }
        RhaiSpriteQuery::GetFlipX(e) => {
            RhaiHostQueryResult::OptBool(ctx.sprite_get_flip_x(e, Some(shadow)))
        }
        RhaiSpriteQuery::GetFlipY(e) => {
            RhaiHostQueryResult::OptBool(ctx.sprite_get_flip_y(e, Some(shadow)))
        }
        RhaiSpriteQuery::GetSortingLayer(e) => {
            RhaiHostQueryResult::OptInt(ctx.sprite_get_sorting_layer(e, Some(shadow)))
        }
        RhaiSpriteQuery::GetOrderInLayer(e) => {
            RhaiHostQueryResult::OptInt(ctx.sprite_get_order_in_layer(e, Some(shadow)))
        }
        RhaiSpriteQuery::GetUvRect(e) => {
            RhaiHostQueryResult::OptVec4(ctx.sprite_get_uv_rect(e, Some(shadow)))
        }
        RhaiSpriteQuery::SetTexture {
            entity_bits,
            asset_path,
        } => RhaiHostQueryResult::Bool(ctx.sprite_set_texture(
            entity_bits,
            &asset_path,
            Some(shadow),
        )),
    }
}
