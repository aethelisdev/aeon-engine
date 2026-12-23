// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Script-aware UAX #14 line-breaking opportunities and greedy wrapper supporting CJK ideographs
//! (with *kinsoku shori* prohibitions), Thai syllable clusters, whitespace, and hard newlines.
//!
//! Reuses [`UiTextMeasurer`](crate::traits::UiTextMeasurer) directly for exact width probing.

use crate::traits::{UiTextMeasureRequest, UiTextMeasurer};

/// Line-break classification immediately *before* a UTF-8 character index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BreakOpportunity {
    /// Mandatory line break (e.g. after `\n`).
    Mandatory,
    /// Optional line break permitted if line width overflows.
    Allowed,
    /// Line break prohibited (e.g. before closing CJK punctuation or combining marks).
    Forbidden,
}

/// Returns `true` for CJK ideographs, Hiragana, Katakana, and Hangul syllables.
#[must_use]
pub const fn is_cjk_ideograph(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x3040..=0x30FF // Hiragana & Katakana
            | 0x3400..=0x4DBF // CJK Extension A
            | 0x4E00..=0x9FFF // CJK Unified Ideographs
            | 0xAC00..=0xD7AF // Hangul Syllables
            | 0xF900..=0xFAFF // CJK Compatibility Ideographs
    )
}

/// Returns `true` for Thai script codepoints (`U+0E00..=U+0E7F`).
#[must_use]
pub const fn is_thai_char(ch: char) -> bool {
    matches!(ch as u32, 0x0E00..=0x0E7F)
}

const fn is_thai_combining_mark(ch: char) -> bool {
    matches!(ch as u32, 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E)
}

const fn is_thai_consonant_or_leading_vowel(ch: char) -> bool {
    matches!(ch as u32, 0x0E01..=0x0E2E | 0x0E40..=0x0E44)
}

/// Returns `true` when `ch` must never begin a wrapped line (*kinsoku shori* start prohibition).
#[must_use]
pub const fn is_line_start_prohibited(ch: char) -> bool {
    matches!(
        ch,
        '。' | '、'
            | '！'
            | '？'
            | '）'
            | '］'
            | '｝'
            | '」'
            | '』'
            | '.'
            | ','
            | '!'
            | '?'
            | ')'
            | ']'
            | '}'
            | ':'
            | ';'
    )
}

/// Returns `true` when `ch` must never remain stranded at the end of a wrapped line.
#[must_use]
pub const fn is_line_end_prohibited(ch: char) -> bool {
    matches!(ch, '（' | '［' | '｛' | '「' | '『' | '(' | '[' | '{')
}

/// Computes deterministic `(byte_index, BreakOpportunity)` pairs along UTF-8 character boundaries.
#[must_use]
pub fn compute_break_opportunities(text: &str) -> Vec<(usize, BreakOpportunity)> {
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut out = Vec::with_capacity(chars.len());
    for idx in 1..chars.len() {
        let prev = chars[idx - 1].1;
        let (byte_pos, cur) = chars[idx];
        let allow_thai = is_thai_char(prev)
            && is_thai_consonant_or_leading_vowel(cur)
            && !is_thai_combining_mark(cur);
        let op = if prev == '\n' {
            BreakOpportunity::Mandatory
        } else if is_line_start_prohibited(cur)
            || is_line_end_prohibited(prev)
            || is_thai_combining_mark(cur)
        {
            BreakOpportunity::Forbidden
        } else if prev.is_whitespace()
            || is_cjk_ideograph(prev)
            || is_cjk_ideograph(cur)
            || allow_thai
        {
            BreakOpportunity::Allowed
        } else {
            BreakOpportunity::Forbidden
        };
        out.push((byte_pos, op));
    }
    out
}

fn measure_width(text: &str, font_size: f32, measurer: &dyn UiTextMeasurer) -> f32 {
    measurer
        .measure_text(&UiTextMeasureRequest {
            text,
            font_size,
            max_width: None,
            line_height_scale: 1.2,
            direction: ae_plugin_api::UiLayoutDirection::Ltr,
            font_id: 0,
        })
        .width
}

/// Wraps `text` into lines fitting `max_width` using UAX #14 CJK/Thai/Latin break opportunities.
#[must_use]
pub fn wrap_text_uax14(
    text: &str,
    max_width: f32,
    measurer: &dyn UiTextMeasurer,
    font_size: f32,
) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let width_limit = if max_width.is_finite() && max_width > 0.0 {
        max_width
    } else {
        f32::INFINITY
    };
    let ops = compute_break_opportunities(text);
    let mut lines = Vec::new();
    let mut line_start = 0_usize;
    let mut last_allowed_break: Option<usize> = None;

    for (byte_pos, op) in ops {
        if op == BreakOpportunity::Mandatory {
            lines.push(
                text[line_start..byte_pos]
                    .trim_end_matches('\n')
                    .to_string(),
            );
            line_start = byte_pos;
            last_allowed_break = None;
            continue;
        }
        if op == BreakOpportunity::Allowed {
            let candidate_w = measure_width(&text[line_start..byte_pos], font_size, measurer);
            if candidate_w > width_limit {
                if let Some(break_at) = last_allowed_break {
                    lines.push(text[line_start..break_at].trim_end().to_string());
                    line_start = break_at;
                    while text[line_start..].starts_with(' ') {
                        line_start += 1;
                    }
                    last_allowed_break = Some(byte_pos);
                } else {
                    lines.push(text[line_start..byte_pos].trim_end().to_string());
                    line_start = byte_pos;
                    last_allowed_break = None;
                }
            } else {
                last_allowed_break = Some(byte_pos);
            }
        }
    }

    let tail = &text[line_start..];
    if !tail.is_empty() {
        if let Some(break_at) = last_allowed_break
            && measure_width(tail, font_size, measurer) > width_limit
        {
            lines.push(text[line_start..break_at].trim_end().to_string());
            lines.push(text[break_at..].trim_start().to_string());
        } else {
            lines.push(tail.trim_end_matches('\n').to_string());
        }
    }
    lines
}
