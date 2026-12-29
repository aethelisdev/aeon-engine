// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Color Palette Card Primitives
//!
//! Provides [`UiScope::color_palette_card`] and [`ColorPaletteCardConfig`]
//! for rendering an integrated card containing an interactive color swatch,
//! live hex input, and quick-select palette grid in a single declarative call.

use irisui_core::{Color, UiIcon};

use crate::declarative::scope::core::UiScope;
use crate::declarative::scope::properties::swatch_row::PropertyColorSwatchRowConfig;

/// Configuration options for rendering a declarative color palette card.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorPaletteCardConfig<'a> {
    /// Human-readable title displayed in the card header.
    pub title: &'a str,
    /// Semantic node name assigned to the container card.
    pub card_name: &'a str,
    /// Optional header icon (atlas UV quad or unicode glyph) rendered beside `title`.
    pub icon: Option<UiIcon>,
    /// Currently active color rendered inside the swatch and used as default addition.
    pub current_color: Color,
    /// Hex-formatted string displayed inside the text input box.
    pub hex: &'a str,
    /// Slice of default colors presented at the head of the palette.
    pub default_palette: &'a [Color],
    /// Optional semantic tag assigned to the color swatch button.
    pub swatch_tag: Option<u64>,
    /// Optional semantic tag assigned to the hex input box.
    pub hex_tag: Option<u64>,
}

impl<'a> ColorPaletteCardConfig<'a> {
    /// Constructs a new [`ColorPaletteCardConfig`] with standard defaults.
    #[inline]
    #[must_use]
    pub const fn new(
        card_name: &'a str,
        title: &'a str,
        current_color: Color,
        hex: &'a str,
        default_palette: &'a [Color],
    ) -> Self {
        Self {
            card_name,
            title,
            icon: None,
            current_color,
            hex,
            default_palette,
            swatch_tag: None,
            hex_tag: None,
        }
    }

    /// Constructs a config whose hex text is auto-formatted from `current_color`.
    #[inline]
    #[must_use]
    pub const fn with_auto_hex(
        card_name: &'a str,
        title: &'a str,
        current_color: Color,
        default_palette: &'a [Color],
    ) -> Self {
        Self::new(card_name, title, current_color, "", default_palette)
    }

    /// Overrides the persistent hit-testing semantic tags for swatch and hex boxes.
    #[inline]
    #[must_use]
    pub const fn with_tags(mut self, swatch_tag: u64, hex_tag: u64) -> Self {
        self.swatch_tag = Some(swatch_tag);
        self.hex_tag = Some(hex_tag);
        self
    }
}

impl<'a> UiScope<'a> {
    /// Renders an autonomous declarative color palette card containing a preview swatch row
    /// and a quick-select swatch grid, returning `Some(Color)` if a new color was committed or selected.
    ///
    /// Completely eliminates closure nesting staircases and intermediate `let` variables in consumer UI code.
    pub fn color_palette_card(
        &mut self,
        config: ColorPaletteCardConfig<'_>,
        saved_swatches: &mut Vec<[f32; 4]>,
        is_color_picker_open: &mut bool,
    ) -> Option<Color> {
        self.render_color_palette_card_impl(config, saved_swatches, |card, row_config| {
            card.prop_color_swatch_row_with_config(row_config, is_color_picker_open)
        })
    }

    /// Renders a scoped zero-boolean color palette card whose color picker popup open state
    /// is owned directly by [`irisui_core::UiTree::active_popup_tags`].
    ///
    /// Eliminates consumer `is_color_picker_open: &mut bool` flags by toggling `config.swatch_tag`
    /// exclusively in the tree on swatch clicks.
    pub fn color_palette_card_scoped(
        &mut self,
        config: ColorPaletteCardConfig<'_>,
        saved_swatches: &mut Vec<[f32; 4]>,
    ) -> Option<Color> {
        self.render_color_palette_card_impl(config, saved_swatches, |card, row_config| {
            card.prop_color_swatch_row_scoped(row_config)
        })
    }

    /// Renders a scoped color palette card whose popup visibility and custom saved swatches
    /// are both owned directly by [`irisui_core::UiTree`] without consumer vectors or booleans.
    ///
    /// Custom swatches persist under `config.swatch_tag` (or a hash of `config.card_name` when untagged).
    pub fn color_palette_card_tree_scoped(
        &mut self,
        config: ColorPaletteCardConfig<'_>,
    ) -> Option<Color> {
        let palette_key = config
            .swatch_tag
            .unwrap_or_else(|| crate::declarative::types::hash_label(config.card_name));
        let row_config = match (config.swatch_tag, config.hex_tag) {
            (Some(st), Some(ht)) => {
                PropertyColorSwatchRowConfig::new("Object Color:", config.current_color, config.hex)
                    .with_tags(st, ht)
            }
            _ => {
                PropertyColorSwatchRowConfig::new("Object Color:", config.current_color, config.hex)
            }
        };

        self.show_palette_card_with_icon(config, |card| {
            card.prop_color_swatch_row_scoped(row_config)
                .then_palette_map_scoped(
                    card,
                    palette_key,
                    "Add to Palette:",
                    config.default_palette,
                    |c| c,
                )
        })
    }

    fn show_palette_card_with_icon<R>(
        &mut self,
        config: ColorPaletteCardConfig<'_>,
        body: impl FnOnce(&mut UiScope<'_>) -> R,
    ) -> R {
        match config.icon {
            Some(UiIcon::Atlas(uv)) => {
                self.card_builder(config.title)
                    .name(config.card_name)
                    .atlas_icon(uv)
                    .show(body)
                    .inner
            }
            Some(UiIcon::Glyph(glyph)) => {
                self.card_builder(config.title)
                    .name(config.card_name)
                    .icon(glyph)
                    .show(body)
                    .inner
            }
            None => self.card_named(config.card_name, config.title, body).inner,
        }
    }

    fn render_color_palette_card_impl<F>(
        &mut self,
        config: ColorPaletteCardConfig<'_>,
        saved_swatches: &mut Vec<[f32; 4]>,
        emit_row: F,
    ) -> Option<Color>
    where
        F: FnOnce(
            &mut UiScope<'_>,
            PropertyColorSwatchRowConfig<'_>,
        ) -> crate::declarative::scope::properties::swatch_row::PropertyColorSwatchRowResponse,
{
        let row_config = match (config.swatch_tag, config.hex_tag) {
            (Some(st), Some(ht)) => {
                PropertyColorSwatchRowConfig::new("Object Color:", config.current_color, config.hex)
                    .with_tags(st, ht)
            }
            _ => {
                PropertyColorSwatchRowConfig::new("Object Color:", config.current_color, config.hex)
            }
        };

        self.show_palette_card_with_icon(config, |card| {
            emit_row(card, row_config).then_palette_map(
                card,
                "Add to Palette:",
                config.default_palette,
                saved_swatches,
                |c| c,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::{Rect, UiTree};

    #[test]
    fn test_color_palette_card_tree_scoped_auto_hex_and_swatches() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root node");
        tree.custom_palette_mut(0xDEAD_BEEF)
            .push([0.25, 0.5, 0.75, 1.0]);

        let palette = [Color::WHITE, Color::BLACK];
        let color = Color::rgba(1.0, 0.5, 0.0, 1.0);
        let mut scope = UiScope::new(&mut tree, root);
        let picked = scope.color_palette_card_tree_scoped(
            ColorPaletteCardConfig::with_auto_hex("PalTest", "Test", color, &palette)
                .with_tags(0xDEAD_BEEF, 0xDEAD_BEF0),
        );
        scope.finish_layout(Rect::new(0.0, 0.0, 320.0, 300.0));

        assert!(picked.is_none());
        assert_eq!(tree.custom_palette(0xDEAD_BEEF).len(), 1);
        assert!(
            tree.iter()
                .any(|(_, n)| n.text.as_deref() == Some("#ff7f00")
                    || n.text.as_deref() == Some("#ff8000")),
            "Auto-formatted hex from Color must be rendered into HexInputBox"
        );
    }
}
