// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Markup-driven Rich Text parser (`[color]`, `[b]`, `[i]`, `[size]`, `[icon:...]`,
//! `[action:...]`, `<a href=...>`) with per-glyph span indexing, `AutoFit`, `Ellipsis`, and
//! markup-safe `PseudoLocalization 1.5x`.

pub mod features;
pub mod layout;
pub mod line_break;
pub mod parser;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_typography;
pub mod text_on_path;

pub use features::{
    ColorEmojiFormat, EmojiTextSegment, InlineWidgetSpan, RubyAnnotation, RubyPairLayout,
    UiOpenTypeFeatureSet, UiOpenTypeFeatureTag, UiWritingMode, VerticalGlyphPlacement,
    classify_emoji_runs, is_color_emoji_codepoint, layout_ruby_pair, layout_vertical_text,
};
pub use layout::{
    FittedRichTextResult, UiTextOptions, UiTextOverflowMode, measure_and_fit_rich_text,
};
pub use line_break::{
    BreakOpportunity, compute_break_opportunities, is_cjk_ideograph, is_line_end_prohibited,
    is_line_start_prohibited, is_thai_char, wrap_text_uax14,
};
pub use parser::{
    ParsedRichText, RichTextLinkSpan, RichTextSegment, RichTextStyleState,
    apply_pseudo_localization, parse_rich_text,
};
pub use text_on_path::{ArcLengthPath, PathSample, TextOnPathPlacement};
