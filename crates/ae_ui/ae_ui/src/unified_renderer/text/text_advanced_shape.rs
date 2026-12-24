// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Advanced typography helpers connecting `ae-ui-core::rich_text` features (`UiOpenTypeFeatureSet`,
//! `ArcLengthPath`, `InlineWidgetSpan`, `RubyAnnotation`, `UiWritingMode`, `classify_emoji_runs`,
//! and `wrap_text_uax14`) directly to the unified GPU renderer shaping cache.

use crate::unified_renderer::glyph_cache::UiInlineIconPlacement;
use crate::unified_renderer::renderer::UnifiedUiRenderer;
use crate::unified_renderer::text_layout_cache::CachedShapedGlyph;
use ae_plugin_api::UiRect;
use ae_ui_core::rich_text::features::{EmojiTextSegment, RubyPairLayout, VerticalGlyphPlacement};
use ae_ui_core::rich_text::text_on_path::PathSample;
use ae_ui_core::{
    ArcLengthPath, InlineWidgetSpan, RubyAnnotation, UiOpenTypeFeatureSet, UiTextMeasurer,
    UiWritingMode, classify_emoji_runs, layout_ruby_pair, layout_vertical_text, wrap_text_uax14,
};
use ae_ui_reactive::ResolvedUiTextRun;
use cosmic_text::{
    Align, Attrs, Buffer, Family, FeatureTag, FontFeatures, FontSystem, Metrics, Shaping, Weight,
    Wrap,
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
    /// OpenType feature override bitmask (`liga=1`, `tnum=2`, `smcp=4`) active during shaping.
    pub opentype_feature_bits: u8,
    /// Resolved `cosmic_text` feature overrides forwarded into `Attrs::font_features`.
    pub cosmic_features: FontFeatures,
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
    let (opentype_feature_bits, cosmic_features) = match spec.opentype_features {
        Some(ot) => (opentype_feature_key(ot), build_cosmic_font_features(ot)),
        None => (0, FontFeatures::new()),
    };
    AdvancedTextRunMeta {
        has_color_emoji,
        emoji_segments,
        uax14_lines,
        vertical_placements,
        inline_widgets: spec.inline_widgets.to_vec(),
        opentype_feature_bits,
        cosmic_features,
    }
}

/// Converts a [`UiOpenTypeFeatureSet`] into [`cosmic_text::FontFeatures`] for shaping.
#[must_use]
pub fn build_cosmic_font_features(features: &UiOpenTypeFeatureSet) -> FontFeatures {
    let mut out = FontFeatures::new();
    for (tag, value) in features.entries() {
        out.set(FeatureTag::new(&tag.0), value);
    }
    out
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

/// Repositions emitted [`UiGlyphQuad`](crate::unified_renderer::glyph_cache::UiGlyphQuad) centers along `path`
/// preserving identical curve distances across co-located underlay/shadow/main passes.
pub fn apply_glyphs_on_path(
    glyphs: &mut [crate::unified_renderer::glyph_cache::UiGlyphQuad],
    path: &ArcLengthPath,
    start_distance: f32,
) -> usize {
    if glyphs.is_empty() {
        return 0;
    }
    let min_x = glyphs
        .iter()
        .map(|g| g.bounds[0])
        .fold(f32::INFINITY, f32::min);
    let base_dist = if start_distance.is_finite() {
        start_distance.max(0.0)
    } else {
        0.0
    };
    let origin_y = glyphs
        .iter()
        .map(|g| g.bounds[1] + g.bounds[3] * 0.5)
        .fold(None, |acc: Option<f32>, y| {
            Some(acc.map_or(y, |prev| prev.min(y)))
        })
        .unwrap_or(0.0);
    let mut placed = 0usize;
    for quad in glyphs.iter_mut() {
        let half_w = quad.bounds[2] * 0.5;
        let center_x = quad.bounds[0] + half_w;
        let rel_dist = (center_x - min_x).max(0.0);
        if let Some(sample) = path.sample_at_distance(base_dist + rel_dist) {
            let dy = (quad.bounds[1] + quad.bounds[3] * 0.5) - origin_y;
            quad.bounds[0] = sample.position[0] - half_w;
            quad.bounds[1] = sample.position[1] + dy - quad.bounds[3] * 0.5;
            quad.rotation_rad = if sample.tangent[0].is_finite()
                && sample.tangent[1].is_finite()
                && (sample.tangent[0] != 0.0 || sample.tangent[1] != 0.0)
            {
                sample.tangent[1].atan2(sample.tangent[0])
            } else {
                0.0
            };
            placed += 1;
        }
    }
    placed
}

/// Shaping parameters forwarded to [`patch_missing_glyphs_with_fallbacks`].
#[derive(Clone, Copy)]
pub struct FallbackShapeSpec<'a> {
    /// Target logical pixel font size.
    pub font_size: f32,
    /// Line height in logical pixels.
    pub line_height: f32,
    /// Font weight axis (`100..=900`).
    pub weight: Weight,
    /// OpenType feature flags matching the primary shaping buffer.
    pub features: &'a UiOpenTypeFeatureSet,
    /// Horizontal paragraph alignment.
    pub align: Option<Align>,
    /// Maximum wrap width in logical pixels.
    pub max_width: f32,
    /// Maximum wrap height in logical pixels.
    pub max_height: f32,
}

/// Replaces unresolved `.notdef` glyphs (`glyph_id == 0`, excluding inline widget slots) by
/// shaping against `fallback_families` in priority order until every missing glyph is resolved.
pub fn patch_missing_glyphs_with_fallbacks(
    font_system: &mut FontSystem,
    fallback_families: &[String],
    run_text: &str,
    spec: &FallbackShapeSpec<'_>,
    glyphs: &mut [CachedShapedGlyph],
) -> usize {
    if fallback_families.is_empty() || !glyphs.iter().any(|g| g.glyph_id == 0 && !g.is_inline_slot)
    {
        return 0;
    }
    let mut patched = 0usize;
    let mut fb_buf = Buffer::new(font_system, Metrics::new(spec.font_size, spec.line_height));
    fb_buf.set_wrap(Wrap::Word);
    fb_buf.set_size(Some(spec.max_width), Some(spec.max_height));
    let cosmic_feats = build_cosmic_font_features(spec.features);
    for family_name in fallback_families {
        let exists = font_system.db().faces().any(|face| {
            face.families
                .iter()
                .any(|(f, _)| f.eq_ignore_ascii_case(family_name))
        });
        if !exists {
            continue;
        }
        let attrs = Attrs::new()
            .family(Family::Name(family_name.as_str()))
            .weight(spec.weight)
            .font_features(cosmic_feats.clone());
        fb_buf.set_text(run_text, &attrs, Shaping::Advanced, spec.align);
        fb_buf.shape_until_scroll(font_system, false);
        let mut advance_shifts: Vec<(usize, f32, f32)> = Vec::new();
        for fb_run in fb_buf.layout_runs() {
            for fg in fb_run.glyphs {
                if fg.glyph_id == 0 {
                    continue;
                }
                for idx in 0..glyphs.len() {
                    if glyphs[idx].glyph_id == 0
                        && !glyphs[idx].is_inline_slot
                        && glyphs[idx].byte_start == fg.start
                    {
                        let orig_w = glyphs
                            .get(idx + 1)
                            .filter(|n| (n.line_y - glyphs[idx].line_y).abs() < 1e-3)
                            .map_or(fg.w, |n| (n.x - glyphs[idx].x).max(0.0));
                        let delta_w = fg.w - orig_w;
                        let char_boundary = glyphs[idx].char_index;
                        let line_y = glyphs[idx].line_y;
                        glyphs[idx].font_id = fg.font_id;
                        glyphs[idx].glyph_id = fg.glyph_id;
                        glyphs[idx].font_weight = fg.font_weight;
                        glyphs[idx].cache_key_flags = fg.cache_key_flags;
                        glyphs[idx].x_offset = fg.x_offset;
                        glyphs[idx].y_offset = fg.y_offset;
                        if delta_w.abs() > 1e-3 {
                            advance_shifts.push((char_boundary, line_y, delta_w));
                        }
                        patched += 1;
                    }
                }
            }
        }
        for (char_boundary, line_y, delta_w) in advance_shifts {
            for g in glyphs.iter_mut() {
                if g.char_index > char_boundary && (g.line_y - line_y).abs() < 1e-3 {
                    g.x += delta_w;
                }
            }
        }
        if !glyphs.iter().any(|g| g.glyph_id == 0 && !g.is_inline_slot) {
            break;
        }
    }
    patched
}

/// Reserves horizontal advance gaps inside `glyphs` for each configured [`InlineWidgetSpan`].
pub fn apply_inline_widget_glyph_spacing(
    glyphs: &mut [CachedShapedGlyph],
    spans: &[InlineWidgetSpan],
) {
    if spans.is_empty() || glyphs.is_empty() {
        return;
    }
    for span in spans {
        let w = if span.width.is_finite() && span.width > 0.0 {
            span.width
        } else {
            continue;
        };
        for g in glyphs.iter_mut() {
            if g.char_index >= span.char_index {
                g.x += w;
            }
        }
    }
}

/// Positioning parameters forwarded to [`collect_inline_widget_placements`].
#[derive(Clone, Copy)]
pub struct InlineWidgetPlacementSpec {
    /// Logical left edge of the text run.
    pub run_origin_x: f32,
    /// Logical top edge of the text run.
    pub run_origin_y: f32,
    /// Centered vertical alignment offset.
    pub vertical_offset: f32,
    /// Run base font size in logical pixels.
    pub font_size: f32,
    /// Effective opacity multiplier `[0.0..=1.0]`.
    pub layer_alpha: f32,
}

/// Emits positioned [`UiInlineIconPlacement`] bounding boxes at configured [`InlineWidgetSpan`] anchors.
pub fn collect_inline_widget_placements(
    spans: &[InlineWidgetSpan],
    glyphs: &[CachedShapedGlyph],
    spec: InlineWidgetPlacementSpec,
    out_icons: &mut Vec<UiInlineIconPlacement>,
) {
    if spans.is_empty() {
        return;
    }
    let alpha = spec.layer_alpha.clamp(0.0, 1.0);
    for span in spans {
        if !span.width.is_finite()
            || !span.height.is_finite()
            || span.width <= 0.0
            || span.height <= 0.0
        {
            continue;
        }
        let anchor = glyphs.iter().find(|g| g.char_index >= span.char_index);
        let tail = glyphs.last();
        let x = anchor.map_or_else(
            || {
                tail.map_or(spec.run_origin_x, |last| {
                    spec.run_origin_x + last.x + spec.font_size * 0.5
                })
            },
            |g| (spec.run_origin_x + g.x - span.width).max(spec.run_origin_x),
        );
        let baseline_y = anchor.or(tail).map_or(
            spec.run_origin_y + spec.vertical_offset + spec.font_size,
            |g| spec.run_origin_y + spec.vertical_offset + g.line_y,
        );
        let tex_id = span
            .widget_id
            .parse::<u64>()
            .unwrap_or_else(|_| fnv1a_widget_id(&span.widget_id));
        out_icons.push(UiInlineIconPlacement {
            bounds: [
                x,
                baseline_y - span.height + span.baseline_offset,
                span.width,
                span.height,
            ],
            texture_id: tex_id,
            tint: [1.0, 1.0, 1.0, alpha],
        });
    }
}

/// Builds a sub-run positioned above a matched `base_text` span for ruby/furigana rendering.
#[must_use]
pub fn build_ruby_overlay_run(
    base_run: &ResolvedUiTextRun,
    annotation: &RubyAnnotation,
    base_char_offset: usize,
    glyphs: &[CachedShapedGlyph],
    run_origin_x: f32,
    run_origin_y: f32,
    vertical_offset: f32,
) -> Option<ResolvedUiTextRun> {
    let base_chars = annotation.base_text.chars().count().max(1);
    let end_char = base_char_offset + base_chars;
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut matched_line_y: Option<f32> = None;
    for g in glyphs {
        if g.char_index >= base_char_offset && g.char_index < end_char {
            min_x = min_x.min(g.x);
            max_x = max_x.max(g.x + g.font_size * 0.6);
            matched_line_y.get_or_insert(g.line_y);
        }
    }
    let baseline_y = matched_line_y.map_or_else(
        || {
            glyphs
                .first()
                .map_or(run_origin_y + vertical_offset + base_run.font_size, |g| {
                    run_origin_y + vertical_offset + g.line_y
                })
        },
        |ly| run_origin_y + vertical_offset + ly,
    );
    let base_advance = if min_x.is_finite() && max_x > min_x {
        max_x - min_x
    } else {
        (base_chars as f32) * base_run.font_size * 0.8
    };
    let origin_x = run_origin_x + if min_x.is_finite() { min_x } else { 0.0 };
    let ruby_est = (annotation.ruby_text.chars().count() as f32)
        * (base_run.font_size * annotation.ruby_scale.clamp(0.25, 1.0) * 0.6);
    let pair = shape_ruby_annotation(annotation, base_advance, ruby_est, base_run.font_size);
    let mut ruby_run = base_run.clone();
    ruby_run.text = annotation.ruby_text.clone();
    ruby_run.font_size = pair.ruby_font_size;
    ruby_run.bounds = UiRect::new(
        origin_x + pair.ruby_x,
        baseline_y + pair.ruby_y_offset - pair.ruby_font_size,
        origin_x + pair.ruby_x + pair.total_advance.max(ruby_est.max(4.0)),
        baseline_y + pair.ruby_y_offset + 4.0,
    );
    ruby_run.inline_icons.clear();
    Some(ruby_run)
}

pub(crate) fn per_glyph_offset(run: &ResolvedUiTextRun, char_idx: usize) -> [f32; 2] {
    let offset = run
        .glyph_offsets
        .get(char_idx)
        .copied()
        .unwrap_or([0.0, 0.0]);
    [
        if offset[0].is_finite() {
            offset[0]
        } else {
            0.0
        },
        if offset[1].is_finite() {
            offset[1]
        } else {
            0.0
        },
    ]
}

pub(crate) fn modulated_glyph_alpha(
    run: &ResolvedUiTextRun,
    char_idx: usize,
    effective_alpha: f32,
) -> f32 {
    let per_glyph = run.glyph_alphas.get(char_idx).copied().unwrap_or(1.0);
    let safe_glyph = if per_glyph.is_finite() {
        per_glyph.clamp(0.0, 1.0)
    } else {
        1.0
    };
    (run.color[3].clamp(0.0, 1.0)) * effective_alpha.clamp(0.0, 1.0) * safe_glyph
}

fn fnv1a_widget_id(id: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in id.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash.max(1)
}

pub(crate) fn record_inline_icons(
    run: &ResolvedUiTextRun,
    glyph: &CachedShapedGlyph,
    run_origin_x: f32,
    baseline_y: f32,
    effective_alpha: f32,
    placed_icon_mask: &mut u64,
    out_icons: &mut Vec<UiInlineIconPlacement>,
) {
    for (idx, icon) in run.inline_icons.iter().enumerate() {
        if icon.glyph_index == glyph.char_index {
            let size = if icon.size_px.is_finite() && icon.size_px > 0.0 {
                icon.size_px
            } else {
                run.font_size.max(8.0)
            };
            let icon_alpha = (icon.tint[3].clamp(0.0, 1.0)) * effective_alpha.clamp(0.0, 1.0);
            out_icons.push(UiInlineIconPlacement {
                bounds: [run_origin_x + glyph.x, baseline_y - size * 0.8, size, size],
                texture_id: icon.texture_id,
                tint: [icon.tint[0], icon.tint[1], icon.tint[2], icon_alpha],
            });
            if idx < 64 {
                *placed_icon_mask |= 1_u64 << idx;
            }
        }
    }
}

pub(crate) fn append_fallback_icons(
    run: &ResolvedUiTextRun,
    effective_alpha: f32,
    shaped_lines_empty: bool,
    vertical_offset: f32,
    placed_icon_mask: u64,
    out_icons: &mut Vec<UiInlineIconPlacement>,
) {
    let mut cursor_x = run.bounds.min_x;
    let top_y = if shaped_lines_empty {
        run.bounds.min_y + ((run.bounds.height() - run.font_size).max(0.0) * 0.5)
    } else {
        run.bounds.min_y + vertical_offset
    };
    for (idx, icon) in run.inline_icons.iter().enumerate() {
        if idx < 64 && (placed_icon_mask & (1_u64 << idx)) != 0 {
            continue;
        }
        let size = if icon.size_px.is_finite() && icon.size_px > 0.0 {
            icon.size_px
        } else {
            run.font_size.max(8.0)
        };
        let icon_alpha = (icon.tint[3].clamp(0.0, 1.0)) * effective_alpha.clamp(0.0, 1.0);
        out_icons.push(UiInlineIconPlacement {
            bounds: [cursor_x, top_y, size, size],
            texture_id: icon.texture_id,
            tint: [icon.tint[0], icon.tint[1], icon.tint[2], icon_alpha],
        });
        cursor_x += size + 2.0;
    }
}

impl UnifiedUiRenderer {
    /// Configures optional arc-length curve placement (`Text-on-Path`) for shaped glyph runs.
    pub fn set_text_path(&mut self, path: Option<ArcLengthPath>, start_distance: f32) {
        self.glyph_cache.set_text_path(path, start_distance);
    }

    /// Configures active Ruby/furigana annotations paired cleanly onto matching base text spans.
    pub fn set_ruby_annotations(&mut self, annotations: Vec<RubyAnnotation>) {
        self.glyph_cache.set_ruby_annotations(annotations);
    }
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
        let cf = build_cosmic_font_features(&ot);
        assert_eq!(cf.features.len(), 2);
        assert!(
            cf.features
                .iter()
                .any(|f| f.tag.as_bytes() == b"liga" && f.value == 1)
        );
        assert!(
            cf.features
                .iter()
                .any(|f| f.tag.as_bytes() == b"tnum" && f.value == 1)
        );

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

    #[test]
    fn fallback_chain_patches_tofu_inline_widget_reserves_space_and_path_repositions_quads() {
        let mut fs = crate::unified_renderer::text_measurer::create_bundled_font_system();
        let mut glyphs = vec![
            CachedShapedGlyph {
                font_id: cosmic_text::fontdb::ID::dummy(),
                font_weight: Weight::NORMAL,
                glyph_id: 0,
                font_size: 16.0,
                cache_key_flags: cosmic_text::CacheKeyFlags::empty(),
                byte_start: 0,
                char_index: 0,
                x: 0.0,
                y: 0.0,
                x_offset: 0.0,
                y_offset: 0.0,
                line_y: 14.0,
                is_inline_slot: false,
                is_color_emoji: false,
            },
            CachedShapedGlyph {
                font_id: cosmic_text::fontdb::ID::dummy(),
                font_weight: Weight::NORMAL,
                glyph_id: 42,
                font_size: 16.0,
                cache_key_flags: cosmic_text::CacheKeyFlags::empty(),
                byte_start: 1,
                char_index: 1,
                x: 10.0,
                y: 0.0,
                x_offset: 0.0,
                y_offset: 0.0,
                line_y: 14.0,
                is_inline_slot: false,
                is_color_emoji: false,
            },
        ];
        let patched = patch_missing_glyphs_with_fallbacks(
            &mut fs,
            &["Noto Sans".to_owned()],
            "AB",
            &FallbackShapeSpec {
                font_size: 16.0,
                line_height: 20.0,
                weight: Weight::NORMAL,
                features: &UiOpenTypeFeatureSet::new(),
                align: Some(Align::Left),
                max_width: 200.0,
                max_height: 40.0,
            },
            &mut glyphs,
        );
        assert_eq!(patched, 1);
        assert_ne!(glyphs[0].glyph_id, 0);
        let x_after_patch = glyphs[1].x;
        assert!(x_after_patch > 10.0);

        let spans = vec![InlineWidgetSpan {
            widget_id: "777".to_owned(),
            char_index: 1,
            width: 24.0,
            height: 20.0,
            baseline_offset: 2.0,
        }];
        apply_inline_widget_glyph_spacing(&mut glyphs, &spans);
        assert!((glyphs[1].x - (x_after_patch + 24.0)).abs() < 1e-4);

        let mut icons = Vec::new();
        collect_inline_widget_placements(
            &spans,
            &glyphs,
            InlineWidgetPlacementSpec {
                run_origin_x: 10.0,
                run_origin_y: 20.0,
                vertical_offset: 0.0,
                font_size: 16.0,
                layer_alpha: 1.0,
            },
            &mut icons,
        );
        assert_eq!(icons.len(), 1);
        assert_eq!(icons[0].texture_id, 777);
        assert_eq!(icons[0].bounds[2], 24.0);

        let mut quads = vec![
            crate::unified_renderer::glyph_cache::UiGlyphQuad {
                texture_slot: 1,
                bounds: [2.0, 2.0, 10.0, 12.0],
                uv_rect: [0.0; 4],
                color: [0.0, 0.0, 0.0, 0.5],
                outline_color: [0.0; 4],
                mode_flag: [0.0; 2],
                sdf_params: [0.0; 4],
                rotation_rad: 0.0,
            },
            crate::unified_renderer::glyph_cache::UiGlyphQuad {
                texture_slot: 1,
                bounds: [0.0, 0.0, 10.0, 12.0],
                uv_rect: [0.0; 4],
                color: [1.0; 4],
                outline_color: [0.0; 4],
                mode_flag: [0.0; 2],
                sdf_params: [0.0; 4],
                rotation_rad: 0.0,
            },
        ];
        let curve = ArcLengthPath::from_polyline(&[[50.0, 20.0], [150.0, 20.0]]);
        assert_eq!(apply_glyphs_on_path(&mut quads, &curve, 0.0), 2);
        // Main quad starts at arc distance 0.0 (curve start x = 50.0); shadow sits +2.0px ahead.
        assert!((quads[1].bounds[0] - 50.0).abs() < 1e-4);
        assert!((quads[0].bounds[0] - quads[1].bounds[0] - 2.0).abs() < 1e-3);
        assert!(quads[1].rotation_rad.abs() < 1e-4);

        // Diagonal 45-degree curve sets non-zero tangent rotation angle on every placed glyph.
        let diag = ArcLengthPath::from_polyline(&[[0.0, 0.0], [100.0, 100.0]]);
        assert_eq!(apply_glyphs_on_path(&mut quads, &diag, 10.0), 2);
        let expected_rad = std::f32::consts::FRAC_PI_4;
        assert!((quads[1].rotation_rad - expected_rad).abs() < 1e-4);
    }
}
