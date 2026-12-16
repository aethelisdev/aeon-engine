// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Markup-driven Rich Text parser (`[color]`, `[b]`, `[i]`, `[size]`, `[icon:...]`,
//! `[action:...]`, `<a href=...>`) with per-glyph span indexing, `AutoFit`, `Ellipsis`, and
//! markup-safe `PseudoLocalization 1.5x`.

pub mod layout;
pub mod parser;
#[cfg(test)]
mod tests;

pub use layout::{
    FittedRichTextResult, UiTextOptions, UiTextOverflowMode, measure_and_fit_rich_text,
};
pub use parser::{
    ParsedRichText, RichTextLinkSpan, RichTextSegment, RichTextStyleState,
    apply_pseudo_localization, parse_rich_text,
};
