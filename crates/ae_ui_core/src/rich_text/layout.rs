// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless Rich Text fitting, binary-search `AutoFit`, and binary-search `Ellipsis` (`...`)
//! truncation built atop [`UiTextMeasurer`].

use super::parser::{ParsedRichText, apply_pseudo_localization, parse_rich_text};
use crate::traits::{UiMeasuredText, UiTextMeasureRequest, UiTextMeasurer};
use ae_plugin_api::UiLayoutDirection;
use serde::{Deserialize, Serialize};

/// Behavior when measured text exceeds its container width or height bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiTextOverflowMode {
    /// Allows glyphs to extend past bounds without trimming.
    #[default]
    Overflow,
    /// Hard-clips visual rendering at box bounds while preserving full string data.
    Clip,
    /// Binary-searches the longest UTF-8 character prefix plus `"..."` that fits inside bounds.
    Ellipsis,
}

/// Optional text shaping, wrapping, `AutoFit`, and pseudo-localization flags stored cleanly on
/// ECS text entities or passed into [`measure_and_fit_rich_text`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiTextOptions {
    /// Enables Rich Text markup parsing (`[color]`, `[b]`, `[i]`, `[size]`, `[icon:]`, `[action:]`, `<a href=>`).
    pub rich_text: bool,
    /// Binary-searches font size in `[min_font_size, max_font_size]` to fit fixed bounds.
    pub auto_fit: bool,
    /// Lower font size bound for [`Self::auto_fit`].
    pub min_font_size: f32,
    /// Upper font size bound for [`Self::auto_fit`].
    pub max_font_size: f32,
    /// Overflow clipping / ellipsis mode when content exceeds container dimensions.
    pub overflow: UiTextOverflowMode,
    /// Applies markup-safe 1.5x Pseudo-Localization expansion for design-time overflow checks.
    pub pseudo_localization: bool,
    /// Line spacing multiplier (default `1.2`).
    pub line_height_scale: f32,
}

impl Default for UiTextOptions {
    fn default() -> Self {
        Self {
            rich_text: true,
            auto_fit: false,
            min_font_size: 8.0,
            max_font_size: 48.0,
            overflow: UiTextOverflowMode::Overflow,
            pseudo_localization: false,
            line_height_scale: 1.2,
        }
    }
}

/// Output of measuring and fitting Rich Text under optional width/height constraints.
#[derive(Debug, Clone, PartialEq)]
pub struct FittedRichTextResult {
    /// Parsed segments with active formatting and inline slot indices.
    pub parsed: ParsedRichText,
    /// Display string after stripping markup and optionally applying `"..."` ellipsis truncation.
    pub display_text: String,
    /// Resolved font size after optional `AutoFit` binary search.
    pub resolved_font_size: f32,
    /// Final measured box dimensions.
    pub measured: UiMeasuredText,
    /// `true` when [`UiTextOverflowMode::Ellipsis`] truncated trailing characters.
    pub truncated_with_ellipsis: bool,
}

/// Measures, auto-fits, and optionally ellipsis-truncates `raw_text` deterministically using
/// `measurer` without GPU or font rasterizer dependencies.
#[must_use]
pub fn measure_and_fit_rich_text(
    raw_text: &str,
    base_font_size: f32,
    direction: UiLayoutDirection,
    max_width: Option<f32>,
    max_height: Option<f32>,
    opts: &UiTextOptions,
    measurer: &dyn UiTextMeasurer,
) -> FittedRichTextResult {
    let source = if opts.pseudo_localization {
        apply_pseudo_localization(raw_text)
    } else {
        raw_text.to_string()
    };

    let parsed = if opts.rich_text {
        parse_rich_text(&source)
    } else {
        let count = source.chars().count();
        ParsedRichText {
            plain_text: source.clone(),
            segments: if source.is_empty() {
                Vec::new()
            } else {
                vec![super::parser::RichTextSegment::Text {
                    text: source,
                    style: Default::default(),
                    glyph_start: 0,
                    glyph_count: count,
                }]
            },
            links: Vec::new(),
            total_glyph_count: count,
        }
    };

    let safe_base = if base_font_size.is_finite() && base_font_size > 0.0 {
        base_font_size
    } else {
        14.0
    };
    let line_scale = if opts.line_height_scale.is_finite() && opts.line_height_scale > 0.0 {
        opts.line_height_scale
    } else {
        1.2
    };
    let wrap_w = max_width.filter(|w| w.is_finite() && *w > 0.0);
    let cap_h = max_height.filter(|h| h.is_finite() && *h > 0.0);

    let resolved_font_size = if opts.auto_fit && (wrap_w.is_some() || cap_h.is_some()) {
        binary_search_font_size(
            &FitSearchContext {
                plain: &parsed.plain_text,
                base_size: safe_base,
                direction,
                line_scale,
                wrap_w,
                cap_h,
                opts,
            },
            measurer,
        )
    } else {
        safe_base
    };

    let initial_measured = measure_plain(
        &parsed.plain_text,
        resolved_font_size,
        direction,
        line_scale,
        wrap_w,
        measurer,
    );

    if opts.overflow == UiTextOverflowMode::Ellipsis
        && exceeds_bounds(&initial_measured, wrap_w, cap_h)
    {
        let (display_text, measured, truncated) = truncate_with_ellipsis(
            &parsed.plain_text,
            resolved_font_size,
            direction,
            line_scale,
            wrap_w,
            cap_h,
            measurer,
        );
        return FittedRichTextResult {
            parsed,
            display_text,
            resolved_font_size,
            measured,
            truncated_with_ellipsis: truncated,
        };
    }

    let display_text = parsed.plain_text.clone();
    FittedRichTextResult {
        parsed,
        display_text,
        resolved_font_size,
        measured: initial_measured,
        truncated_with_ellipsis: false,
    }
}

#[inline]
fn measure_plain(
    plain: &str,
    font_size: f32,
    direction: UiLayoutDirection,
    line_height_scale: f32,
    max_width: Option<f32>,
    measurer: &dyn UiTextMeasurer,
) -> UiMeasuredText {
    measurer.measure_text(&UiTextMeasureRequest {
        text: plain,
        font_size,
        max_width,
        line_height_scale,
        direction,
        font_id: 0,
    })
}

#[inline]
fn exceeds_bounds(m: &UiMeasuredText, max_w: Option<f32>, max_h: Option<f32>) -> bool {
    let over_w = max_w.is_some_and(|w| m.width > w + 1e-3);
    let over_h = max_h.is_some_and(|h| m.height > h + 1e-3);
    over_w || over_h
}

struct FitSearchContext<'a> {
    plain: &'a str,
    base_size: f32,
    direction: UiLayoutDirection,
    line_scale: f32,
    wrap_w: Option<f32>,
    cap_h: Option<f32>,
    opts: &'a UiTextOptions,
}

fn binary_search_font_size(ctx: &FitSearchContext<'_>, measurer: &dyn UiTextMeasurer) -> f32 {
    let min_s = if ctx.opts.min_font_size.is_finite() && ctx.opts.min_font_size > 0.0 {
        ctx.opts.min_font_size
    } else {
        1.0
    };
    let raw_max = if ctx.opts.max_font_size.is_finite() && ctx.opts.max_font_size > 0.0 {
        ctx.opts.max_font_size
    } else {
        ctx.base_size
    };
    let mut lo = min_s.min(raw_max);
    let mut hi = raw_max.max(lo);
    let mut best = lo;

    for _ in 0..14 {
        let mid = 0.5 * (lo + hi);
        let m = measure_plain(
            ctx.plain,
            mid,
            ctx.direction,
            ctx.line_scale,
            ctx.wrap_w,
            measurer,
        );
        if !exceeds_bounds(&m, ctx.wrap_w, ctx.cap_h) {
            best = mid;
            lo = mid;
        } else {
            hi = mid;
        }
        if (hi - lo) <= 0.1 {
            break;
        }
    }
    best
}

fn truncate_with_ellipsis(
    plain: &str,
    font_size: f32,
    direction: UiLayoutDirection,
    line_scale: f32,
    wrap_w: Option<f32>,
    cap_h: Option<f32>,
    measurer: &dyn UiTextMeasurer,
) -> (String, UiMeasuredText, bool) {
    let char_indices: Vec<usize> = plain.char_indices().map(|(i, _)| i).collect();
    if char_indices.is_empty() {
        let m = measure_plain("", font_size, direction, line_scale, wrap_w, measurer);
        return (String::new(), m, false);
    }

    let mut lo = 0usize;
    let mut hi = char_indices.len();
    let mut best_candidate = "...".to_string();
    let mut best_measured =
        measure_plain("...", font_size, direction, line_scale, wrap_w, measurer);

    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let byte_end = if mid == char_indices.len() {
            plain.len()
        } else {
            char_indices[mid]
        };
        let mut candidate = String::with_capacity(byte_end + 3);
        candidate.push_str(&plain[..byte_end]);
        candidate.push_str("...");
        let measured = measure_plain(
            &candidate, font_size, direction, line_scale, wrap_w, measurer,
        );
        if !exceeds_bounds(&measured, wrap_w, cap_h) {
            best_candidate = candidate;
            best_measured = measured;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }

    (best_candidate, best_measured, true)
}
