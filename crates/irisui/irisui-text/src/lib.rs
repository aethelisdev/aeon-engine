// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Iris UI Typography Engine (`irisui-text`)
//!
//! Subpixel GPU text rendering, font shaping, and glyph caching engine for Iris UI.
//! Powered by `cosmic-text` and `glyphon`.
//!
//! Adheres strictly to a zero-unsafe policy (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod cache;
pub mod caret;
pub mod collector;
pub mod hit_test;
pub mod renderer;
pub mod section;
pub mod system;

pub use caret::{
    CaretBlinkTimer, CaretBlinkUpdate, CaretDescriptor, DEFAULT_CARET_BLINK_INTERVAL_MS,
    DEFAULT_CARET_WIDTH, calculate_caret_rect,
};
pub use collector::{
    TextCollectionOptions, TextVolatilityFilter, collect_split_text_sections_by_layer_with_options,
    collect_split_text_sections_with_options, collect_text_sections,
    collect_text_sections_by_layer_with_options, collect_text_sections_with_options,
};
pub use hit_test::{
    hit_test_from_cached_advances, hit_test_from_cached_clusters, index_for_position_in_system,
};
pub use irisui_core::TextMeasurer;
pub use renderer::{LayeredTextRenderer, TextRenderer};
pub use section::TextSection;
pub use system::{TextShapeParams, TextSystem, measure_text_advance, set_default_text_family};

/// Safely truncates UTF-8 `text` to `keep_chars` scalar characters plus `"..."` when exceeding `max_chars`.
///
/// Prevents slicing inside multi-byte UTF-8 sequences such as accented letters, CJK, or emojis.
#[must_use]
pub fn truncate_with_ellipsis(text: &str, max_chars: usize, keep_chars: usize) -> String {
    if text.chars().count() > max_chars {
        let cutoff = text
            .char_indices()
            .nth(keep_chars.min(max_chars))
            .map_or(text.len(), |(idx, _)| idx);
        format!("{}...", &text[..cutoff])
    } else {
        text.to_string()
    }
}

/// Typography engine prelude re-exporting text systems, sections, and measurement helpers.
///
/// Designed to be imported via wildcard `use irisui_text::prelude::*;` or through the `irisui` facade.
pub mod prelude {
    pub use crate::{
        CaretBlinkTimer, CaretBlinkUpdate, CaretDescriptor, DEFAULT_CARET_BLINK_INTERVAL_MS,
        DEFAULT_CARET_WIDTH, LayeredTextRenderer, TextCollectionOptions, TextMeasurer,
        TextRenderer, TextSection, TextShapeParams, TextSystem, TextVolatilityFilter,
        calculate_caret_rect, collect_split_text_sections_by_layer_with_options,
        collect_split_text_sections_with_options, collect_text_sections,
        collect_text_sections_by_layer_with_options, collect_text_sections_with_options,
        hit_test_from_cached_advances, hit_test_from_cached_clusters, index_for_position_in_system,
        measure_text_advance, set_default_text_family, truncate_with_ellipsis,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::{Color, Rect, TextAlign};

    #[cfg(feature = "bundled-sans")]
    #[test]
    fn test_text_measurement() {
        let mut system = TextSystem::new();
        let size = system.measure_text("Hello Iris UI", 16.0, 20.0, None);

        assert!(size.width > 0.0);
        assert!(size.height >= 20.0);
    }

    #[cfg(feature = "bundled-sans")]
    #[test]
    fn test_custom_font_family() {
        let mut system = TextSystem::new();
        assert_eq!(system.default_family(), "sans-serif");

        system.set_default_family("Noto Sans");
        assert_eq!(system.default_family(), "Noto Sans");

        let adv = system.measure_advance("Test String", 14.0);
        assert!(adv > 0.0);

        system.set_default_family("sans-serif");
        assert_eq!(system.default_family(), "sans-serif");
        let adv_fallback = system.measure_advance("Test String", 14.0);
        assert!(adv_fallback > 0.0);
    }

    #[cfg(feature = "bundled-sans")]
    #[test]
    fn test_text_advance_dynamic() {
        let adv_11 = measure_text_advance("Hello World", 11.0);
        let adv_22 = measure_text_advance("Hello World", 22.0);

        assert!(adv_11 > 0.0);
        assert!(adv_22 > adv_11);
        assert!((adv_22 - adv_11 * 2.0).abs() < 5.0);

        let empty = measure_text_advance("", 11.0);
        assert_eq!(empty, 0.0);
    }

    #[test]
    fn test_text_section_builder() {
        let section = TextSection::new("Button Label", Rect::new(0.0, 0.0, 100.0, 40.0))
            .with_font_size(14.0, 18.0)
            .with_color(Color::RED)
            .with_align(TextAlign::Center);

        assert_eq!(section.text, "Button Label");
        assert_eq!(section.font_size, 14.0);
        assert_eq!(section.color, Color::RED);
        assert_eq!(section.align, TextAlign::Center);
    }

    #[cfg(feature = "bundled-sans")]
    #[test]
    fn test_text_wrapping_modes() {
        use irisui_core::TextWrap;

        let mut system = TextSystem::new();
        let long_sentence = "Place 3D models, textures, shaders, or scenes into this folder.";

        // In a narrow box of 120px with sufficient height (40px) and TextWrap::Auto, it should wrap into multiple lines
        let wrapped_buf = system.shape_text(
            long_sentence,
            TextShapeParams {
                font_size: 12.0,
                line_height: 16.0,
                bounds_width: 120.0,
                bounds_height: 60.0,
                align: TextAlign::Left,
                wrap: TextWrap::Auto,
            },
        );
        let wrapped_lines = wrapped_buf.layout_runs().count();
        assert!(
            wrapped_lines > 1,
            "Expected wrapped lines > 1, got {wrapped_lines}"
        );

        // With TextWrap::None, it must strictly produce exactly 1 line
        let single_buf = system.shape_text(
            long_sentence,
            TextShapeParams {
                font_size: 12.0,
                line_height: 16.0,
                bounds_width: 120.0,
                bounds_height: 60.0,
                align: TextAlign::Left,
                wrap: TextWrap::None,
            },
        );
        let single_lines = single_buf.layout_runs().count();
        assert_eq!(
            single_lines, 1,
            "Expected exactly 1 line for TextWrap::None, got {single_lines}"
        );
    }

    #[test]
    fn test_truncate_with_ellipsis() {
        assert_eq!(truncate_with_ellipsis("mesh.gltf", 12, 9), "mesh.gltf");
        assert_eq!(
            truncate_with_ellipsis("very_long_asset_name", 12, 9),
            "very_long..."
        );
        // UTF-8 multi-byte characters must slice on char boundaries safely.
        assert_eq!(
            truncate_with_ellipsis("ğüşiöç_dosya.png", 10, 7),
            "ğüşiöç_..."
        );
        assert_eq!(truncate_with_ellipsis("abcdef", 3, 5), "abc...");
    }
}
