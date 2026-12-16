// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Single-pass Rich Text tokenizer and markup-preserving 1.5x pseudo-localization helper.
//!
//! Gracefully treats unclosed or unknown brackets/tags as literal text so malformed localized
//! or user-authored strings never fail or panic.

/// Visual formatting attributes active for a parsed Rich Text span.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RichTextStyleState {
    /// Active RGBA color override stack top (`None` uses base text color).
    pub color: Option<[f32; 4]>,
    /// Bold emphasis toggle.
    pub bold: bool,
    /// Italic slant toggle.
    pub italic: bool,
    /// Explicit pixel font size override (`None` inherits widget font size).
    pub font_size_override: Option<f32>,
    /// Active hyperlink target when nested inside `<a href=...>`.
    pub link_href: Option<String>,
}

/// Interactive hyperlink span indexed over resolved display glyph indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RichTextLinkSpan {
    /// Target URL or custom link identifier from `<a href=...>`.
    pub href: String,
    /// Inclusive first display glyph index belonging to this hyperlink.
    pub glyph_start: usize,
    /// Exclusive trailing display glyph index belonging to this hyperlink.
    pub glyph_end: usize,
}

/// Discrete segment inside a parsed Rich Text run carrying explicit display glyph ranges.
#[derive(Debug, Clone, PartialEq)]
pub enum RichTextSegment {
    /// Contiguous styled UTF-8 character run.
    Text {
        /// Plain display substring (markup tags stripped).
        text: String,
        /// Visual formatting attributes active for this run.
        style: RichTextStyleState,
        /// Inclusive starting glyph index in [`ParsedRichText::plain_text`].
        glyph_start: usize,
        /// Number of Unicode scalar glyphs emitted by this run.
        glyph_count: usize,
    },
    /// Static inline sprite/icon reference (`[icon:asset_key]`).
    InlineIcon {
        /// Asset lookup key following `icon:`.
        asset_key: String,
        /// Inherited formatting state (`color`, `link_href`, `font_size_override`).
        style: RichTextStyleState,
        /// Single glyph slot index reserved in display glyph indexing.
        glyph_index: usize,
    },
    /// Input-device-reactive gameplay action glyph (`[action:action_name]`).
    ActionGlyph {
        /// Logical action name following `action:` (e.g. `"interact"`, `"jump"`).
        action_name: String,
        /// Inherited formatting state.
        style: RichTextStyleState,
        /// Single glyph slot index reserved in display glyph indexing.
        glyph_index: usize,
    },
}

/// Complete parsed Rich Text representation with stripped plain text, inline slots, and links.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ParsedRichText {
    /// Ordered list of text, `[icon:...]`, and `[action:...]` segments.
    pub segments: Vec<RichTextSegment>,
    /// Concatenated plain display text containing placeholder characters for inline slots.
    pub plain_text: String,
    /// Hyperlink spans mapped onto display glyph indices.
    pub links: Vec<RichTextLinkSpan>,
    /// Total display glyph count across all text characters and inline glyph slots.
    pub total_glyph_count: usize,
}

/// Placeholder glyph emitted into `plain_text` for inline icon/action slots during width shaping.
pub const INLINE_SLOT_CHAR: char = '\u{FFFC}';

#[derive(Default)]
struct StyleStacks {
    colors: Vec<[f32; 4]>,
    bold_depth: u32,
    italic_depth: u32,
    sizes: Vec<f32>,
    links: Vec<(String, usize)>,
}

impl StyleStacks {
    fn current_style(&self) -> RichTextStyleState {
        RichTextStyleState {
            color: self.colors.last().copied(),
            bold: self.bold_depth > 0,
            italic: self.italic_depth > 0,
            font_size_override: self.sizes.last().copied(),
            link_href: self.links.last().map(|(h, _)| h.clone()),
        }
    }
}

/// Parses Rich Text markup (`[color]`, `[b]`, `[i]`, `[size]`, `[icon:...]`, `[action:...]`,
/// `<a href=...>`) into styled segments and exact display glyph indices.
#[must_use]
pub fn parse_rich_text(input: &str) -> ParsedRichText {
    let mut parsed = ParsedRichText::default();
    let mut stacks = StyleStacks::default();
    let mut text_buf = String::new();
    let mut pos = 0usize;

    while pos < input.len() {
        let rest = &input[pos..];
        if rest.starts_with('[')
            && let Some(end_rel) = rest.find(']')
        {
            let inner = &rest[1..end_rel];
            if try_handle_bracket_tag(inner, &mut stacks, &mut text_buf, &mut parsed) {
                pos += end_rel + 1;
                continue;
            }
        } else if rest.starts_with('<')
            && let Some(end_rel) = rest.find('>')
        {
            let inner = rest[1..end_rel].trim();
            if try_handle_link_tag(inner, &mut stacks, &mut text_buf, &mut parsed) {
                pos += end_rel + 1;
                continue;
            }
        }

        if let Some(ch) = rest.chars().next() {
            text_buf.push(ch);
            pos += ch.len_utf8();
        } else {
            break;
        }
    }

    flush_text_segment(&mut text_buf, &stacks.current_style(), &mut parsed);
    while let Some((href, glyph_start)) = stacks.links.pop() {
        if parsed.total_glyph_count > glyph_start {
            parsed.links.push(RichTextLinkSpan {
                href,
                glyph_start,
                glyph_end: parsed.total_glyph_count,
            });
        }
    }
    parsed
}

fn flush_text_segment(buf: &mut String, style: &RichTextStyleState, out: &mut ParsedRichText) {
    if buf.is_empty() {
        return;
    }
    let text = std::mem::take(buf);
    let glyph_count = text.chars().count();
    let glyph_start = out.total_glyph_count;
    out.plain_text.push_str(&text);
    out.total_glyph_count += glyph_count;
    out.segments.push(RichTextSegment::Text {
        text,
        style: style.clone(),
        glyph_start,
        glyph_count,
    });
}

fn try_handle_bracket_tag(
    inner: &str,
    stacks: &mut StyleStacks,
    text_buf: &mut String,
    out: &mut ParsedRichText,
) -> bool {
    let trimmed = inner.trim();
    if trimmed.eq_ignore_ascii_case("b") {
        flush_text_segment(text_buf, &stacks.current_style(), out);
        stacks.bold_depth = stacks.bold_depth.saturating_add(1);
        return true;
    }
    if trimmed.eq_ignore_ascii_case("/b") {
        flush_text_segment(text_buf, &stacks.current_style(), out);
        stacks.bold_depth = stacks.bold_depth.saturating_sub(1);
        return true;
    }
    if trimmed.eq_ignore_ascii_case("i") {
        flush_text_segment(text_buf, &stacks.current_style(), out);
        stacks.italic_depth = stacks.italic_depth.saturating_add(1);
        return true;
    }
    if trimmed.eq_ignore_ascii_case("/i") {
        flush_text_segment(text_buf, &stacks.current_style(), out);
        stacks.italic_depth = stacks.italic_depth.saturating_sub(1);
        return true;
    }
    if trimmed.eq_ignore_ascii_case("/color") {
        flush_text_segment(text_buf, &stacks.current_style(), out);
        let _ = stacks.colors.pop();
        return true;
    }
    if trimmed.eq_ignore_ascii_case("/size") {
        flush_text_segment(text_buf, &stacks.current_style(), out);
        let _ = stacks.sizes.pop();
        return true;
    }
    if let Some((key, val)) = split_tag_pair(trimmed) {
        if key.eq_ignore_ascii_case("color")
            && let Some(rgba) = parse_color_token(val)
        {
            flush_text_segment(text_buf, &stacks.current_style(), out);
            stacks.colors.push(rgba);
            return true;
        }
        if key.eq_ignore_ascii_case("size")
            && let Ok(sz) = val.parse::<f32>()
            && sz.is_finite()
            && sz > 0.0
        {
            flush_text_segment(text_buf, &stacks.current_style(), out);
            stacks.sizes.push(sz);
            return true;
        }
        if key.eq_ignore_ascii_case("icon") && !val.is_empty() {
            let style = stacks.current_style();
            flush_text_segment(text_buf, &style, out);
            let glyph_index = out.total_glyph_count;
            out.plain_text.push(INLINE_SLOT_CHAR);
            out.total_glyph_count += 1;
            out.segments.push(RichTextSegment::InlineIcon {
                asset_key: val.to_string(),
                style,
                glyph_index,
            });
            return true;
        }
        if key.eq_ignore_ascii_case("action") && !val.is_empty() {
            let style = stacks.current_style();
            flush_text_segment(text_buf, &style, out);
            let glyph_index = out.total_glyph_count;
            out.plain_text.push(INLINE_SLOT_CHAR);
            out.total_glyph_count += 1;
            out.segments.push(RichTextSegment::ActionGlyph {
                action_name: val.to_string(),
                style,
                glyph_index,
            });
            return true;
        }
    }
    false
}

fn try_handle_link_tag(
    inner: &str,
    stacks: &mut StyleStacks,
    text_buf: &mut String,
    out: &mut ParsedRichText,
) -> bool {
    if inner.eq_ignore_ascii_case("/a") {
        flush_text_segment(text_buf, &stacks.current_style(), out);
        if let Some((href, glyph_start)) = stacks.links.pop()
            && out.total_glyph_count > glyph_start
        {
            out.links.push(RichTextLinkSpan {
                href,
                glyph_start,
                glyph_end: out.total_glyph_count,
            });
        }
        return true;
    }
    if let Some(after_a) = inner
        .strip_prefix("a ")
        .or_else(|| inner.strip_prefix("A "))
        && let Some((attr, raw_val)) = split_tag_pair(after_a.trim())
        && attr.eq_ignore_ascii_case("href")
    {
        let href = raw_val
            .trim()
            .trim_matches('"')
            .trim_matches('\'')
            .to_string();
        if !href.is_empty() {
            flush_text_segment(text_buf, &stacks.current_style(), out);
            stacks.links.push((href, out.total_glyph_count));
            return true;
        }
    }
    false
}

fn split_tag_pair(s: &str) -> Option<(&str, &str)> {
    let idx = s.find(['=', ':'])?;
    Some((s[..idx].trim(), s[idx + 1..].trim()))
}

fn parse_color_token(token: &str) -> Option<[f32; 4]> {
    let hex = token.trim().strip_prefix('#');
    if let Some(h) = hex {
        return parse_hex_rgba(h);
    }
    match token.trim().to_ascii_lowercase().as_str() {
        "red" => Some([1.0, 0.2, 0.2, 1.0]),
        "green" => Some([0.2, 0.9, 0.3, 1.0]),
        "blue" => Some([0.25, 0.55, 1.0, 1.0]),
        "yellow" => Some([1.0, 0.9, 0.2, 1.0]),
        "cyan" => Some([0.2, 0.9, 0.95, 1.0]),
        "white" => Some([1.0, 1.0, 1.0, 1.0]),
        "black" => Some([0.0, 0.0, 0.0, 1.0]),
        "gray" | "grey" => Some([0.6, 0.6, 0.6, 1.0]),
        _ => None,
    }
}

fn parse_hex_rgba(h: &str) -> Option<[f32; 4]> {
    let bytes = h.as_bytes();
    match bytes.len() {
        6 | 8 => {
            let r = u8::from_str_radix(&h[0..2], 16).ok()?;
            let g = u8::from_str_radix(&h[2..4], 16).ok()?;
            let b = u8::from_str_radix(&h[4..6], 16).ok()?;
            let a = if bytes.len() == 8 {
                u8::from_str_radix(&h[6..8], 16).ok()?
            } else {
                255
            };
            Some([
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
                f32::from(a) / 255.0,
            ])
        }
        _ => None,
    }
}

/// Applies markup-safe 1.5x Pseudo-Localization (accented diacritics + ~50% expansion padding)
/// without breaking `[...]` or `<a ...>` tags so UI overflow bugs appear immediately at design time.
#[must_use]
pub fn apply_pseudo_localization(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity((input.len() * 3) / 2 + 8);
    out.push('[');
    let mut visible_chars = 0usize;
    let mut pos = 0usize;
    while pos < input.len() {
        let rest = &input[pos..];
        if rest.starts_with('[')
            && let Some(end_rel) = rest.find(']')
        {
            out.push_str(&rest[..=end_rel]);
            if rest[1..end_rel].starts_with("icon:") || rest[1..end_rel].starts_with("action:") {
                visible_chars += 1;
            }
            pos += end_rel + 1;
            continue;
        }
        if rest.starts_with('<')
            && let Some(end_rel) = rest.find('>')
        {
            out.push_str(&rest[..=end_rel]);
            pos += end_rel + 1;
            continue;
        }
        if let Some(ch) = rest.chars().next() {
            out.push(accent_char(ch));
            visible_chars += 1;
            pos += ch.len_utf8();
        } else {
            break;
        }
    }

    // Target >= 1.5x visible glyph length using deterministic filler characters.
    let target_total = (visible_chars * 3).div_ceil(2);
    let needed = target_total.saturating_sub(visible_chars + 2);
    if needed > 0 {
        out.push(' ');
        for i in 0..needed.saturating_sub(1) {
            out.push(if i % 2 == 0 { '~' } else { '!' });
        }
    }
    out.push(']');
    out
}

#[inline]
const fn accent_char(ch: char) -> char {
    match ch {
        'a' => 'á',
        'e' => 'é',
        'i' => 'í',
        'o' => 'ó',
        'u' => 'ú',
        'A' => 'Á',
        'E' => 'É',
        'I' => 'Í',
        'O' => 'Ó',
        'U' => 'Ú',
        other => other,
    }
}
