// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! OpenType feature tags (`liga`, `tnum`, `smcp`), `InlineWidgetSpan` metrics, Ruby/vertical
//! East Asian layout (`VerticalRl`/`VerticalLr`), and color-emoji (`COLR`/`CBDT`/`sbix`) run
//! classification.

use std::collections::BTreeMap;

/// Canonical 4-byte ASCII OpenType feature tag (e.g. `b"liga"`, `b"tnum"`, `b"smcp"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UiOpenTypeFeatureTag(pub [u8; 4]);

impl UiOpenTypeFeatureTag {
    /// Standard ligatures (`"liga"`).
    pub const LIGA: Self = Self(*b"liga");
    /// Discretionary ligatures (`"dlig"`).
    pub const DLIG: Self = Self(*b"dlig");
    /// Contextual ligatures (`"clig"`).
    pub const CLIG: Self = Self(*b"clig");
    /// Tabular lining figures (`"tnum"`).
    pub const TNUM: Self = Self(*b"tnum");
    /// Oldstyle figures (`"onum"`).
    pub const ONUM: Self = Self(*b"onum");
    /// Small capitals (`"smcp"`).
    pub const SMCP: Self = Self(*b"smcp");
    /// Capitals to small capitals (`"c2sc"`).
    pub const C2SC: Self = Self(*b"c2sc");
    /// Kerning (`"kern"`).
    pub const KERN: Self = Self(*b"kern");
    /// Contextual alternates (`"calt"`).
    pub const CALT: Self = Self(*b"calt");

    /// Validates and builds a feature tag from 4 printable ASCII bytes (`0x20..=0x7E`).
    #[must_use]
    pub const fn from_ascii_bytes(bytes: [u8; 4]) -> Option<Self> {
        let mut i = 0;
        while i < 4 {
            if bytes[i] < 0x20 || bytes[i] > 0x7E {
                return None;
            }
            i += 1;
        }
        Some(Self(bytes))
    }

    /// Returns the tag as a 4-byte UTF-8 string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("    ")
    }
}

/// Deterministic ordered set of OpenType feature overrides (`tag -> value`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiOpenTypeFeatureSet {
    features: BTreeMap<UiOpenTypeFeatureTag, u32>,
}

impl UiOpenTypeFeatureSet {
    /// Creates an empty feature override set using font defaults.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets a feature tag to `value` (`0` = disabled, `1` = enabled, `>1` = stylistic alternate).
    pub fn set_feature(&mut self, tag: UiOpenTypeFeatureTag, value: u32) {
        self.features.insert(tag, value);
    }

    /// Builder enabling standard ligatures (`liga = 1`).
    #[must_use]
    pub fn with_liga(mut self, enabled: bool) -> Self {
        self.set_feature(UiOpenTypeFeatureTag::LIGA, u32::from(enabled));
        self
    }

    /// Builder enabling tabular figures (`tnum = 1`).
    #[must_use]
    pub fn with_tnum(mut self, enabled: bool) -> Self {
        self.set_feature(UiOpenTypeFeatureTag::TNUM, u32::from(enabled));
        self
    }

    /// Builder enabling small caps (`smcp = 1`).
    #[must_use]
    pub fn with_smcp(mut self, enabled: bool) -> Self {
        self.set_feature(UiOpenTypeFeatureTag::SMCP, u32::from(enabled));
        self
    }

    /// Returns `true` when `tag` is explicitly enabled (`value > 0`).
    #[must_use]
    pub fn is_enabled(&self, tag: UiOpenTypeFeatureTag) -> bool {
        self.features.get(&tag).is_some_and(|&v| v > 0)
    }

    /// Returns the raw numeric override configured for `tag`, if any.
    #[must_use]
    pub fn value_of(&self, tag: UiOpenTypeFeatureTag) -> Option<u32> {
        self.features.get(&tag).copied()
    }

    /// Returns deterministic `(tag, value)` pairs ordered lexicographically by tag.
    #[must_use]
    pub fn entries(&self) -> Vec<(UiOpenTypeFeatureTag, u32)> {
        self.features.iter().map(|(&k, &v)| (k, v)).collect()
    }
}

/// Inline widget placeholder reserved inside a shaped text run.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InlineWidgetSpan {
    /// Logical widget identifier bound by host composition.
    pub widget_id: String,
    /// Character offset in the source text where this inline widget is anchored.
    pub char_index: usize,
    /// Reserved inline width in logical pixels (`>= 0.0`).
    pub width: f32,
    /// Reserved inline height in logical pixels (`>= 0.0`).
    pub height: f32,
    /// Vertical baseline adjustment in logical pixels.
    pub baseline_offset: f32,
}

impl InlineWidgetSpan {
    /// Constructs a sanitized inline widget span clamping non-finite or negative sizes to `0.0`.
    #[must_use]
    pub fn new(
        widget_id: impl Into<String>,
        char_index: usize,
        width: f32,
        height: f32,
        baseline_offset: f32,
    ) -> Self {
        Self {
            widget_id: widget_id.into(),
            char_index,
            width: if width.is_finite() {
                width.max(0.0)
            } else {
                0.0
            },
            height: if height.is_finite() {
                height.max(0.0)
            } else {
                0.0
            },
            baseline_offset: if baseline_offset.is_finite() {
                baseline_offset
            } else {
                0.0
            },
        }
    }
}

/// Phonetic Ruby annotation pair (e.g. kanji base with furigana reading above/beside it).
#[derive(Debug, Clone, PartialEq)]
pub struct RubyAnnotation {
    /// Primary base text displayed at full font size.
    pub base_text: String,
    /// Secondary annotation text displayed at `font_size * ruby_scale`.
    pub ruby_text: String,
    /// Relative scale of the annotation (`0.25..=1.0`, typically `0.5`).
    pub ruby_scale: f32,
    /// Vertical gap in logical pixels separating base top and annotation baseline.
    pub gap_px: f32,
}

/// Resolved placement offsets for one Ruby base + annotation pair.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RubyPairLayout {
    /// Horizontal offset for the base text run.
    pub base_x: f32,
    /// Horizontal offset for the centered ruby text run.
    pub ruby_x: f32,
    /// Vertical offset above base baseline (negative = upward in Y-down UI coords).
    pub ruby_y_offset: f32,
    /// Resolved font size for the ruby annotation run.
    pub ruby_font_size: f32,
    /// Total inline advance reserving space for the wider of base or ruby.
    pub total_advance: f32,
}

/// Centers a Ruby annotation over its base run using pre-measured inline advances.
#[must_use]
pub fn layout_ruby_pair(
    annotation: &RubyAnnotation,
    base_advance: f32,
    ruby_advance: f32,
    font_size: f32,
) -> RubyPairLayout {
    let base_w = if base_advance.is_finite() {
        base_advance.max(0.0)
    } else {
        0.0
    };
    let ruby_w = if ruby_advance.is_finite() {
        ruby_advance.max(0.0)
    } else {
        0.0
    };
    let fsize = if font_size.is_finite() {
        font_size.max(1.0)
    } else {
        1.0
    };
    let scale = if annotation.ruby_scale.is_finite() {
        annotation.ruby_scale.clamp(0.25, 1.0)
    } else {
        0.5
    };
    let gap = if annotation.gap_px.is_finite() {
        annotation.gap_px.max(0.0)
    } else {
        0.0
    };
    let total_advance = base_w.max(ruby_w);
    let base_x = (total_advance - base_w) * 0.5;
    let ruby_x = (total_advance - ruby_w) * 0.5;
    RubyPairLayout {
        base_x,
        ruby_x,
        ruby_y_offset: -(fsize + gap),
        ruby_font_size: fsize * scale,
        total_advance,
    }
}

/// Primary writing progression mode supporting horizontal and East Asian vertical text columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum UiWritingMode {
    /// Left-to-right lines progressing top-to-bottom.
    #[default]
    HorizontalLtr,
    /// Right-to-left lines progressing top-to-bottom.
    HorizontalRtl,
    /// Top-to-bottom vertical columns progressing right-to-left.
    VerticalRl,
    /// Top-to-bottom vertical columns progressing left-to-right.
    VerticalLr,
}

/// One placed character cell emitted by [`layout_vertical_text`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalGlyphPlacement {
    /// Character scalar placed at this cell.
    pub ch: char,
    /// Logical X offset relative to text box origin.
    pub x: f32,
    /// Logical Y offset relative to text box origin.
    pub y: f32,
    /// Zero-based vertical column index.
    pub column: usize,
    /// `true` when Latin/ASCII glyphs rotate 90 degrees clockwise inside vertical flow.
    pub rotate_cw_90: bool,
}

/// Lays out characters into top-to-bottom vertical columns (`VerticalRl` or `VerticalLr`).
///
/// CJK ideographs and fullwidth characters remain upright; ASCII alphanumerics rotate 90° CW.
#[must_use]
pub fn layout_vertical_text(
    text: &str,
    font_size: f32,
    column_gap: f32,
    max_column_height: f32,
    mode: UiWritingMode,
) -> Vec<VerticalGlyphPlacement> {
    let step_y = if font_size.is_finite() {
        font_size.max(1.0)
    } else {
        1.0
    };
    let step_x = step_y
        + if column_gap.is_finite() {
            column_gap.max(0.0)
        } else {
            0.0
        };
    let limit_h = if max_column_height.is_finite() && max_column_height > 0.0 {
        max_column_height
    } else {
        f32::INFINITY
    };

    let mut placements = Vec::new();
    let mut col = 0_usize;
    let mut y = 0.0_f32;
    for ch in text.chars() {
        if ch == '\n' {
            col += 1;
            y = 0.0;
            continue;
        }
        if y > 0.0 && y + step_y > limit_h {
            col += 1;
            y = 0.0;
        }
        let rotate_cw_90 = ch.is_ascii_alphanumeric();
        placements.push(VerticalGlyphPlacement {
            ch,
            x: 0.0,
            y,
            column: col,
            rotate_cw_90,
        });
        y += step_y;
    }

    let total_cols = placements.last().map_or(0, |p| p.column + 1);
    for p in &mut placements {
        p.x = match mode {
            UiWritingMode::VerticalRl => ((total_cols - 1 - p.column) as f32) * step_x,
            _ => (p.column as f32) * step_x,
        };
    }
    placements
}

/// Color-glyph table format identifier for emoji atlas dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColorEmojiFormat {
    /// Layered vector color glyph (`COLR`/`CPAL`).
    Colr,
    /// Embedded PNG/bitmap color glyph (`CBDT`/`CBLC`).
    Cbdt,
    /// Embedded Apple-style bitmap color glyph (`sbix`).
    Sbix,
    /// Fallback monochrome outline/MTSDF glyph.
    Monochrome,
}

/// Classified slice distinguishing normal text runs from multi-codepoint color emoji sequences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiTextSegment {
    /// UTF-8 substring belonging to this segment.
    pub text: String,
    /// `true` when this segment should route through the color-emoji atlas pipeline.
    pub is_color_emoji: bool,
}

/// Returns `true` for standard Unicode emoji presentation codepoints.
#[must_use]
pub const fn is_color_emoji_codepoint(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x1F300..=0x1F5FF
            | 0x1F600..=0x1F64F
            | 0x1F680..=0x1F6FF
            | 0x1F700..=0x1F77F
            | 0x1F900..=0x1F9FF
            | 0x1FA70..=0x1FAFF
            | 0x2600..=0x26FF
            | 0x2700..=0x27BF
    )
}

const fn is_emoji_modifier_or_joiner(ch: char) -> bool {
    let cp = ch as u32;
    matches!(cp, 0x200D | 0xFE0F | 0x1F3FB..=0x1F3FF)
}

/// Splits `text` into contiguous normal text vs color-emoji sequence runs (preserving ZWJ `U+200D`,
/// VS16 `U+FE0F`, and skin-tone modifiers inside the emoji run).
#[must_use]
pub fn classify_emoji_runs(text: &str) -> Vec<EmojiTextSegment> {
    let mut segments: Vec<EmojiTextSegment> = Vec::new();
    let mut current_emoji = false;
    let mut buf = String::new();
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        let ch_is_emoji = is_color_emoji_codepoint(ch)
            || (current_emoji && is_emoji_modifier_or_joiner(ch))
            || (matches!(chars.peek(), Some('\u{FE0F}')) && !ch.is_whitespace());

        if buf.is_empty() {
            current_emoji = ch_is_emoji;
        } else if ch_is_emoji != current_emoji {
            segments.push(EmojiTextSegment {
                text: std::mem::take(&mut buf),
                is_color_emoji: current_emoji,
            });
            current_emoji = ch_is_emoji;
        }
        buf.push(ch);
        // Consume trailing VS16 or ZWJ+emoji inside the same emoji segment.
        if current_emoji
            && matches!(chars.peek(), Some(&n) if is_emoji_modifier_or_joiner(n))
            && let Some(mod_ch) = chars.next()
        {
            buf.push(mod_ch);
        }
    }
    if !buf.is_empty() {
        segments.push(EmojiTextSegment {
            text: buf,
            is_color_emoji: current_emoji,
        });
    }
    segments
}
