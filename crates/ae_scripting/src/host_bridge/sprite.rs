// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backend-agnostic 2D sprite read cache, sorted per-lane write-through shadow overlay,
//! non-blocking texture path resolver trait, and FIFO extension commands (`Rule 17.1`).

pub mod cache;
pub mod commands;
pub mod context;
pub mod shadow;
pub mod types;

#[cfg(test)]
mod tests;

pub use cache::{SpriteReadCache, resolve_sprite_snapshot};
pub use commands::SpriteScriptCommand;
pub use shadow::{SpriteEntityShadow, SpriteWriteShadow};
pub use types::{
    ResolvedSpriteTexture, SPRITE_MAX_HDR_RGB, SPRITE_UV_DEGENERATE_EPSILON, SpriteSnapshot,
    SpriteTextureResolver, decode_asset_handle_u64, encode_asset_handle_u64, sanitize_sprite_tint,
    validate_sprite_draw_mode, validate_sprite_size, validate_sprite_uv_rect,
};
