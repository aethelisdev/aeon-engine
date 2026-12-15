// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side runtime bridge connecting `SpriteRenderer` ECS components and `AssetManager` textures
//! to scripting via [`ae_scripting::SpriteReadCache`] and [`ae_scripting::SpriteScriptCommand`].

pub mod apply;
pub mod bridge;
pub mod texture_lookup;

#[cfg(all(test, feature = "script-wasmi", feature = "script-rhai"))]
mod parity_tests;
#[cfg(test)]
mod tests;

pub use apply::{apply_sprite_commands, populate_sprite_read_cache};
pub use bridge::SpriteScriptBridge;
pub use texture_lookup::{SpriteTextureLookup, normalize_sprite_asset_path};
