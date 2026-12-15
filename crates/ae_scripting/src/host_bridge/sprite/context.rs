// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`ScriptHostContext`] extension methods for validated `SpriteRenderer` mutations and
//! write-through shadow reads.

use super::cache::{SpriteReadCache, resolve_sprite_snapshot};
use super::commands::SpriteScriptCommand;
use super::shadow::SpriteWriteShadow;
use super::types::{
    SpriteSnapshot, sanitize_sprite_tint, validate_sprite_draw_mode, validate_sprite_size,
    validate_sprite_uv_rect,
};
use crate::host_bridge::write_context::{ScriptHostContext, entity_from_bits};
use ae_plugin_api::SpriteDrawMode;

impl<'a> ScriptHostContext<'a> {
    #[inline]
    fn emit_sprite_cmd(
        &mut self,
        cmd: SpriteScriptCommand,
        shadow: Option<&mut SpriteWriteShadow>,
    ) {
        if let Some(sh) = shadow {
            sh.record_command(&cmd);
        }
        self.push_extension_command(cmd);
    }

    /// Toggles `SpriteRenderer::enabled` visibility and updates `shadow` cleanly.
    pub fn sprite_set_enabled(
        &mut self,
        entity_bits: u64,
        enabled: bool,
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetEnabled {
                entity_bits,
                enabled,
            },
            shadow,
        );
        true
    }

    /// Sets `SpriteRenderer::size`, rejecting negative or non-finite values.
    pub fn sprite_set_size(
        &mut self,
        entity_bits: u64,
        size: [f32; 2],
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        let Some(clean) = validate_sprite_size(size) else {
            return false;
        };
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetSize {
                entity_bits,
                size: clean,
            },
            shadow,
        );
        true
    }

    /// Sets `SpriteRenderer::draw_mode`, rejecting negative or non-finite slice borders.
    pub fn sprite_set_draw_mode(
        &mut self,
        entity_bits: u64,
        draw_mode: SpriteDrawMode,
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        let Some(clean) = validate_sprite_draw_mode(draw_mode) else {
            return false;
        };
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetDrawMode {
                entity_bits,
                draw_mode: clean,
            },
            shadow,
        );
        true
    }

    /// Sets `SpriteRenderer::tint` (`RGB` clamped `[0.0, 100.0]`, `A` clamped `[0.0, 1.0]`).
    ///
    /// Returns `false` if any channel is non-finite (`NaN`/`+/-Inf`) or `entity_bits` is invalid.
    pub fn sprite_set_tint(
        &mut self,
        entity_bits: u64,
        tint: [f32; 4],
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        let Some(clean) = sanitize_sprite_tint(tint) else {
            return false;
        };
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetTint {
                entity_bits,
                tint: clean,
            },
            shadow,
        );
        true
    }

    /// Sets horizontal UV flip (`flip_x`) independently without modifying `flip_y`.
    pub fn sprite_set_flip_x(
        &mut self,
        entity_bits: u64,
        flip_x: bool,
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetFlip {
                entity_bits,
                flip_x: Some(flip_x),
                flip_y: None,
            },
            shadow,
        );
        true
    }

    /// Sets vertical UV flip (`flip_y`) independently without modifying `flip_x`.
    pub fn sprite_set_flip_y(
        &mut self,
        entity_bits: u64,
        flip_y: bool,
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetFlip {
                entity_bits,
                flip_x: None,
                flip_y: Some(flip_y),
            },
            shadow,
        );
        true
    }

    /// Sets both `flip_x` and `flip_y` together.
    pub fn sprite_set_flip(
        &mut self,
        entity_bits: u64,
        flip_x: bool,
        flip_y: bool,
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetFlip {
                entity_bits,
                flip_x: Some(flip_x),
                flip_y: Some(flip_y),
            },
            shadow,
        );
        true
    }

    /// Sets `SpriteRenderer::sorting_layer` independently without modifying `order_in_layer`.
    pub fn sprite_set_sorting_layer(
        &mut self,
        entity_bits: u64,
        sorting_layer: i32,
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetSorting {
                entity_bits,
                sorting_layer: Some(sorting_layer),
                order_in_layer: None,
            },
            shadow,
        );
        true
    }

    /// Sets `SpriteRenderer::order_in_layer` independently without modifying `sorting_layer`.
    pub fn sprite_set_order_in_layer(
        &mut self,
        entity_bits: u64,
        order_in_layer: i32,
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetSorting {
                entity_bits,
                sorting_layer: None,
                order_in_layer: Some(order_in_layer),
            },
            shadow,
        );
        true
    }

    /// Sets `SpriteRenderer::uv_rect`, rejecting non-finite or degenerate zero-span rectangles.
    pub fn sprite_set_uv_rect(
        &mut self,
        entity_bits: u64,
        uv_rect: [f32; 4],
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        let Some(clean) = validate_sprite_uv_rect(uv_rect) else {
            return false;
        };
        if entity_from_bits(entity_bits).is_none() {
            return false;
        }
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetUvRect {
                entity_bits,
                uv_rect: clean,
            },
            shadow,
        );
        true
    }

    /// Resolves `asset_path` via the non-blocking [`crate::SpriteTextureResolver`].
    ///
    /// - When already loaded/registered, queues [`SpriteScriptCommand::SetTexture`], updates
    ///   `shadow.texture_id` immediately for same-tick `sprite_get_texture_id` consistency, and
    ///   returns `true`.
    /// - When missing or async-loading, preserves the existing fallback texture without queueing a
    ///   command and returns `false`.
    pub fn sprite_set_texture(
        &mut self,
        entity_bits: u64,
        asset_path: &str,
        shadow: Option<&mut SpriteWriteShadow>,
    ) -> bool {
        if entity_from_bits(entity_bits).is_none() || asset_path.trim().is_empty() {
            return false;
        }
        let Some(resolved) = self
            .extension::<SpriteReadCache>()
            .and_then(|c| c.texture_resolver())
            .and_then(|resolver| resolver.resolve_or_queue_texture(asset_path))
        else {
            return false;
        };
        self.emit_sprite_cmd(
            SpriteScriptCommand::SetTexture {
                entity_bits,
                handle: Some(resolved.handle),
                texture_id: resolved.texture_id,
            },
            shadow,
        );
        true
    }

    /// Resolves the effective intra-tick [`SpriteSnapshot`] honoring `shadow` overrides.
    #[must_use]
    pub fn sprite_snapshot(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<SpriteSnapshot> {
        entity_from_bits(entity_bits)?;
        resolve_sprite_snapshot(entity_bits, self.extension::<SpriteReadCache>(), shadow)
    }

    /// Reads effective `SpriteRenderer::enabled` honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_enabled(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<bool> {
        self.sprite_snapshot(entity_bits, shadow).map(|s| s.enabled)
    }

    /// Reads effective `SpriteRenderer::texture` ID (`0` when untextured) honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_texture_id(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<u64> {
        self.sprite_snapshot(entity_bits, shadow)
            .map(|s| s.texture_id)
    }

    /// Reads effective `SpriteRenderer::size` honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_size(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<[f32; 2]> {
        self.sprite_snapshot(entity_bits, shadow).map(|s| s.size)
    }

    /// Reads effective [`SpriteDrawMode`] honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_draw_mode(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<SpriteDrawMode> {
        self.sprite_snapshot(entity_bits, shadow)
            .map(|s| s.draw_mode)
    }

    /// Reads effective linear RGBA `tint` honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_tint(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<[f32; 4]> {
        self.sprite_snapshot(entity_bits, shadow).map(|s| s.tint)
    }

    /// Reads effective `flip_x` honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_flip_x(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<bool> {
        self.sprite_snapshot(entity_bits, shadow).map(|s| s.flip_x)
    }

    /// Reads effective `flip_y` honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_flip_y(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<bool> {
        self.sprite_snapshot(entity_bits, shadow).map(|s| s.flip_y)
    }

    /// Reads effective `sorting_layer` honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_sorting_layer(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<i32> {
        self.sprite_snapshot(entity_bits, shadow)
            .map(|s| s.sorting_layer)
    }

    /// Reads effective `order_in_layer` honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_order_in_layer(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<i32> {
        self.sprite_snapshot(entity_bits, shadow)
            .map(|s| s.order_in_layer)
    }

    /// Reads effective `uv_rect` honoring intra-tick `shadow`.
    #[must_use]
    pub fn sprite_get_uv_rect(
        &self,
        entity_bits: u64,
        shadow: Option<&SpriteWriteShadow>,
    ) -> Option<[f32; 4]> {
        self.sprite_snapshot(entity_bits, shadow).map(|s| s.uv_rect)
    }
}
