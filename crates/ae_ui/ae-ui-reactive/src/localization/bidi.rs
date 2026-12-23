// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unicode Bidirectional Algorithm (UAX #9) paragraph direction detection and visual run
//! reordering powered by `unicode-bidi` (`U4.3`).

use std::ops::Range;

use serde::{Deserialize, Serialize};
use unicode_bidi::{BidiInfo, Level};

/// Base paragraph direction for mixed LTR/RTL text shaping and layout mirroring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub enum UiTextDirection {
    /// Detect paragraph direction automatically from the first strong character (UAX #9 P2/P3).
    #[default]
    Auto,
    /// Explicit left-to-right base paragraph direction.
    Ltr,
    /// Explicit right-to-left base paragraph direction.
    Rtl,
}

/// Contiguous directional slice emitted in visual display order by [`resolve_bidi_visual_runs`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BidiVisualRun {
    /// UTF-8 byte range in the original logical input string.
    pub byte_range: Range<usize>,
    /// Extracted slice text for this run (logical order within the run for shapers).
    pub text: String,
    /// Resolved UAX #9 embedding level (`even` = LTR, `odd` = RTL).
    pub level: u8,
    /// `true` when this run flows right-to-left.
    pub is_rtl: bool,
}

/// Detects the effective paragraph direction (`Ltr` or `Rtl`) from the first strong character.
///
/// Returns [`UiTextDirection::Ltr`] when no strong RTL character precedes a strong LTR character
/// (or on empty / neutral-only strings).
#[must_use]
pub fn detect_base_direction(text: &str) -> UiTextDirection {
    let bidi = BidiInfo::new(text, None);
    if bidi.paragraphs.first().is_some_and(|p| p.level.is_rtl()) {
        UiTextDirection::Rtl
    } else {
        UiTextDirection::Ltr
    }
}

/// Resolves the effective UAX #9 paragraph base direction (`Ltr` or `Rtl`) respecting explicit
/// `base_dir` hints without allocating directional run vectors or per-run strings.
#[must_use]
pub fn resolve_paragraph_direction(text: &str, base_dir: UiTextDirection) -> UiTextDirection {
    match base_dir {
        UiTextDirection::Ltr => UiTextDirection::Ltr,
        UiTextDirection::Rtl => UiTextDirection::Rtl,
        UiTextDirection::Auto => detect_base_direction(text),
    }
}

/// Splits `text` into UAX #9 visual-order directional runs using `base_dir`.
///
/// Returns `(resolved_base_direction, visual_runs)`. Empty strings return `(Ltr|Rtl, vec![])`.
#[must_use]
pub fn resolve_bidi_visual_runs(
    text: &str,
    base_dir: UiTextDirection,
) -> (UiTextDirection, Vec<BidiVisualRun>) {
    let explicit_level = match base_dir {
        UiTextDirection::Auto => None,
        UiTextDirection::Ltr => Some(Level::ltr()),
        UiTextDirection::Rtl => Some(Level::rtl()),
    };
    if text.is_empty() {
        let dir = if base_dir == UiTextDirection::Rtl {
            UiTextDirection::Rtl
        } else {
            UiTextDirection::Ltr
        };
        return (dir, Vec::new());
    }

    let bidi = BidiInfo::new(text, explicit_level);
    let resolved_dir = bidi.paragraphs.first().map_or(UiTextDirection::Ltr, |p| {
        if p.level.is_rtl() {
            UiTextDirection::Rtl
        } else {
            UiTextDirection::Ltr
        }
    });

    let mut runs = Vec::new();
    for para in &bidi.paragraphs {
        let line_range = para.range.clone();
        let (levels, visual_ranges) = bidi.visual_runs(para, line_range);
        for range in visual_ranges {
            let Some(slice) = text.get(range.clone()) else {
                continue;
            };
            let lvl = levels.get(range.start).map_or(0, |l| l.number());
            runs.push(BidiVisualRun {
                byte_range: range,
                text: slice.to_owned(),
                level: lvl,
                is_rtl: lvl % 2 == 1,
            });
        }
    }
    (resolved_dir, runs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_arabic_and_english_reorders_visually_under_uax9() {
        assert_eq!(detect_base_direction("Hello 123"), UiTextDirection::Ltr);
        assert_eq!(detect_base_direction("مرحبا Hello"), UiTextDirection::Rtl);
        assert_eq!(detect_base_direction("שלום עולם"), UiTextDirection::Rtl);

        let (dir, runs) = resolve_bidi_visual_runs("مرحبا Hello 123", UiTextDirection::Auto);
        assert_eq!(dir, UiTextDirection::Rtl);
        assert!(runs.len() >= 2);
        // Under RTL paragraph, the Arabic prefix appears visually on the right (last run).
        assert!(
            runs.last()
                .is_some_and(|r| r.is_rtl && r.text.contains("مرحبا"))
        );
        assert!(runs.iter().any(|r| !r.is_rtl && r.text.contains("Hello")));
    }

    #[test]
    fn empty_and_neutral_strings_resolve_cleanly() {
        let (dir, runs) = resolve_bidi_visual_runs("", UiTextDirection::Auto);
        assert_eq!(dir, UiTextDirection::Ltr);
        assert!(runs.is_empty());

        let (rtl_dir, rtl_runs) = resolve_bidi_visual_runs("", UiTextDirection::Rtl);
        assert_eq!(rtl_dir, UiTextDirection::Rtl);
        assert!(rtl_runs.is_empty());
    }
}
