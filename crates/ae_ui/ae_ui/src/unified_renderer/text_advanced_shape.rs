// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Advanced typography helpers connecting `ae-ui-core::rich_text` features (`UiOpenTypeFeatureSet`,
//! `ArcLengthPath`, `InlineWidgetSpan`, `RubyAnnotation`, `UiWritingMode`, `classify_emoji_runs`,
//! and `wrap_text_uax14`) directly to the unified GPU renderer shaping cache.

use ae_ui_core::rich_text::features::{EmojiTextSegment, RubyPairLayout, VerticalGlyphPlacement};
use ae_ui_core::rich_text::text_on_path::PathSample;
use ae_ui_core::{
    ArcLengthPath, InlineWidgetSpan, RubyAnnotation, UiOpenTypeFeatureSet, UiTextMeasurer,
    UiWritingMode, classify_emoji_runs, layout_ruby_pair, layout_vertical_text, wrap_text_uax14,
};

/// Compact per-run advanced typography metadata computed alongside shaped `cosmic-text` glyphs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdvancedTextRunMeta {
    /// Whether the source string contains at least one color-emoji cluster (`COLR`/`CBDT`/`EMOJI`).
    pub has_color_emoji: bool,
    /// Segmented text vs emoji spans classified via [`classify_emoji_runs`].
    pub emoji_segments: Vec<EmojiTextSegment>,
    /// Line-break wrapped lines computed via UAX #14 (`wrap_text_uax14`) when enabled.
    pub uax14_lines: Vec<String>,
    /// Vertical glyph placements for `VerticalRl` / `VerticalLr` writing modes.
    pub vertical_placements: Vec<VerticalGlyphPlacement>,
    /// Inline widget reservation metadata preserved at `char_index` anchors.
    pub inline_widgets: Vec<InlineWidgetSpan>,
}

/// Optional advanced typography configuration passed to [`ShapedTextCache::analyze_advanced_run`](super::ShapedTextCache).
#[derive(Debug, Clone, Default)]
pub struct AdvancedTypographySpec<'a> {
    /// OpenType feature overrides (`liga`, `tnum`, `smcp`, etc.).
    pub opentype_features: Option<&'a UiOpenTypeFeatureSet>,
    /// Writing mode governing horizontal vs vertical CJK columns.
    pub writing_mode: UiWritingMode,
    /// Maximum line or column extent in logical pixels.
    pub max_extent: f32,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Column gap for vertical writing modes.
    pub column_gap: f32,
    /// Inline widget spans anchored inside the run.
    pub inline_widgets: &'a [InlineWidgetSpan],
}

/// Returns `true` when `text` contains non-ASCII script or emoji code points benefiting from
/// UAX #14 kinsoku wrapping or emoji run segmentation.
#[must_use]
pub fn text_needs_emoji_or_cjk_analysis(text: &str) -> bool {
    !text.is_ascii()
}

/// Classifies emoji runs, applies UAX #14 wrapping for wide scripts, and resolves vertical column
/// placements using `ae-ui-core::rich_text` without duplicating typography rules.
#[must_use]
pub fn analyze_advanced_text_run(
    text: &str,
    spec: &AdvancedTypographySpec<'_>,
    measurer: &dyn UiTextMeasurer,
) -> AdvancedTextRunMeta {
    let emoji_segments = classify_emoji_runs(text);
    let has_color_emoji = emoji_segments.iter().any(|s| s.is_color_emoji);
    let uax14_lines = if spec.max_extent.is_finite() && spec.max_extent > 1.0 {
        wrap_text_uax14(text, spec.max_extent, measurer, spec.font_size.max(1.0))
    } else {
        Vec::new()
    };
    let vertical_placements = if matches!(
        spec.writing_mode,
        UiWritingMode::VerticalRl | UiWritingMode::VerticalLr
    ) {
        layout_vertical_text(
            text,
            spec.font_size.max(1.0),
            spec.column_gap.max(0.0),
            spec.max_extent.max(spec.font_size.max(1.0)),
            spec.writing_mode,
        )
    } else {
        Vec::new()
    };
    let _ = spec.opentype_features;
    AdvancedTextRunMeta {
        has_color_emoji,
        emoji_segments,
        uax14_lines,
        vertical_placements,
        inline_widgets: spec.inline_widgets.to_vec(),
    }
}

/// Computes a ruby/furigana base+annotation pair layout reusing [`layout_ruby_pair`].
#[must_use]
pub fn shape_ruby_annotation(
    annotation: &RubyAnnotation,
    base_advance: f32,
    ruby_advance: f32,
    font_size: f32,
) -> RubyPairLayout {
    layout_ruby_pair(annotation, base_advance, ruby_advance, font_size)
}

/// Samples a sequence of arc-length path glyph poses for `glyph_advances` along `path`.
#[must_use]
pub fn sample_glyphs_on_path(
    path: &ArcLengthPath,
    glyph_advances: &[f32],
    start_distance: f32,
) -> Vec<PathSample> {
    let mut dist = if start_distance.is_finite() {
        start_distance.max(0.0)
    } else {
        0.0
    };
    let mut out = Vec::with_capacity(glyph_advances.len());
    for &adv in glyph_advances {
        let half = adv.max(0.0) * 0.5;
        if let Some(sample) = path.sample_at_distance(dist + half) {
            out.push(sample);
        }
        dist += adv.max(0.0);
    }
    out
}

/// Builds a concise OpenType feature bitmask (`liga=1`, `tnum=2`, `smcp=4`) used by shaping keys
/// and debug readouts.
#[must_use]
pub fn opentype_feature_key(features: &UiOpenTypeFeatureSet) -> u8 {
    let liga = u8::from(features.is_enabled(ae_ui_core::UiOpenTypeFeatureTag::LIGA));
    let tnum = u8::from(features.is_enabled(ae_ui_core::UiOpenTypeFeatureTag::TNUM)) << 1;
    let smcp = u8::from(features.is_enabled(ae_ui_core::UiOpenTypeFeatureTag::SMCP)) << 2;
    liga | tnum | smcp
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ui_core::MonospaceMockTextMeasurer;

    #[test]
    fn test_advanced_text_analysis_emoji_uax14_vertical_ruby_and_path() {
        let measurer = MonospaceMockTextMeasurer::default();
        let ot = UiOpenTypeFeatureSet::new().with_liga(true).with_tnum(true);
        assert_eq!(opentype_feature_key(&ot), 0b011);

        let meta = analyze_advanced_text_run(
            "Hi 😀 世界テスト",
            &AdvancedTypographySpec {
                opentype_features: Some(&ot),
                writing_mode: UiWritingMode::VerticalRl,
                max_extent: 48.0,
                font_size: 16.0,
                column_gap: 6.0,
                inline_widgets: &[InlineWidgetSpan {
                    widget_id: "badge".to_string(),
                    char_index: 2,
                    width: 18.0,
                    height: 16.0,
                    baseline_offset: 0.0,
                }],
            },
            &measurer,
        );
        assert!(meta.has_color_emoji);
        assert!(!meta.uax14_lines.is_empty());
        assert!(!meta.vertical_placements.is_empty());
        assert_eq!(meta.inline_widgets.len(), 1);

        let ruby = shape_ruby_annotation(
            &RubyAnnotation {
                base_text: "漢字".to_string(),
                ruby_text: "かんじ".to_string(),
                ruby_scale: 0.5,
                gap_px: 2.0,
            },
            32.0,
            24.0,
            16.0,
        );
        assert!(ruby.total_advance >= 32.0);

        let path = ArcLengthPath::from_polyline(&[[0.0, 0.0], [100.0, 0.0]]);
        let samples = sample_glyphs_on_path(&path, &[10.0, 10.0, 10.0], 0.0);
        assert_eq!(samples.len(), 3);
        assert!((samples[0].position[0] - 5.0).abs() < 1e-3);
        assert!((samples[2].position[0] - 25.0).abs() < 1e-3);
        // Negative case: NaN start distance clamps safely to 0.0.
        let safe = sample_glyphs_on_path(&path, &[10.0], f32::NAN);
        assert_eq!(safe.len(), 1);
    }
}
