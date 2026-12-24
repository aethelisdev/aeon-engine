// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bounded LRU cache storing shaped `cosmic_text` glyph placements across frames.
//!
//! Eliminates repeated `Buffer::set_text` / HarfRust shaping calls for unchanged UI labels while
//! preserving deterministic invalidation on text, font size, container width, or alignment change.

use std::collections::{BTreeMap, HashMap};

use crate::unified_renderer::text_advanced_shape::{
    AdvancedTextRunMeta, AdvancedTypographySpec, FallbackShapeSpec, analyze_advanced_text_run,
    apply_inline_widget_glyph_spacing, build_cosmic_font_features,
    patch_missing_glyphs_with_fallbacks, text_needs_emoji_or_cjk_analysis,
};
use crate::unified_renderer::text_measurer::FontSystemTextMeasurer;
use ae_plugin_api::{UiLayoutDirection, UiTextAlignment};
use ae_ui_core::rich_text::parser::INLINE_SLOT_CHAR;
use ae_ui_core::{InlineWidgetSpan, UiDyslexiaFontProfile, UiOpenTypeFeatureSet, UiWritingMode};
use ae_ui_reactive::{BidiVisualRun, ResolvedUiTextRun, UiTextDirection, resolve_bidi_visual_runs};
use cosmic_text::{
    Align, Attrs, Buffer, CacheKeyFlags, Family, FontSystem, Metrics, Shaping, Weight, Wrap, fontdb,
};

/// Default upper limit on retained shaped paragraph entries inside [`ShapedTextCache`].
pub const DEFAULT_SHAPED_TEXT_CACHE_CAPACITY: usize = 1024;

/// Compact owned glyph snapshot produced once per paragraph shape and reused across frames.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CachedShapedGlyph {
    /// Font face identifier inside [`FontSystem`].
    pub font_id: fontdb::ID,
    /// Font weight token.
    pub font_weight: Weight,
    /// Glyph index in the font face table.
    pub glyph_id: u16,
    /// Resolved pixel size passed into rasterization.
    pub font_size: f32,
    /// Shaping flags (`DISABLE_HINTING`, fake italic, etc.).
    pub cache_key_flags: CacheKeyFlags,
    /// UTF-8 byte start offset in the source string.
    pub byte_start: usize,
    /// Resolved UTF-8 character index in the source string.
    pub char_index: usize,
    /// Horizontal position in buffer logical coordinates.
    pub x: f32,
    /// Vertical offset relative to baseline.
    pub y: f32,
    /// Sub-glyph X placement offset (`em` factor).
    pub x_offset: f32,
    /// Sub-glyph Y placement offset (`em` factor).
    pub y_offset: f32,
    /// Line baseline Y coordinate relative to paragraph top.
    pub line_y: f32,
    /// Whether this glyph occupies an inline icon slot (`INLINE_SLOT_CHAR`).
    pub is_inline_slot: bool,
    /// Whether this glyph falls inside a color-emoji span detected by `classify_emoji_runs`.
    pub is_color_emoji: bool,
}

/// Cached shaped run output returned by [`ShapedTextCache::get_or_shape`].
#[derive(Debug, Clone, PartialEq)]
pub struct CachedShapedText {
    /// Ordered positioned glyphs across all wrapped lines.
    pub glyphs: Vec<CachedShapedGlyph>,
    /// Total height of shaped lines in logical pixels.
    pub block_height: f32,
    /// `true` when zero shaped lines were emitted (e.g., empty or invisible whitespace-only run).
    pub empty_lines: bool,
    /// `true` when any emoji run was detected via [`ae_ui_core::classify_emoji_runs`].
    pub has_color_emoji: bool,
    /// Visual-order UAX #9 directional runs resolved via [`resolve_bidi_visual_runs`].
    pub bidi_runs: Vec<BidiVisualRun>,
    /// Optional advanced typography analysis (UAX #14, vertical CJK, OpenType, inline widgets).
    pub advanced: Option<AdvancedTextRunMeta>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct ShapedTextKey {
    text: String,
    font_id: Option<u64>,
    font_size_bits: u32,
    line_height_bits: u32,
    max_width_bits: u32,
    max_height_bits: u32,
    align: u8,
    dir: u8,
    wrap: bool,
    dyslexia_enabled: bool,
    letter_spacing_bits: u32,
    word_spacing_bits: u32,
    weight: u16,
    fallback_hash: u64,
    opentype_hash: u64,
    writing_mode: u8,
    inline_widgets_hash: u64,
}

struct StoredShapedText {
    value: CachedShapedText,
    last_used_frame: u64,
    lru_seq: u64,
}

/// Quantitative diagnostics for [`ShapedTextCache`] hit rate and eviction behavior.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShapedTextCacheStats {
    /// Number of lookups satisfied without running `cosmic_text` shaping.
    pub hits: u64,
    /// Number of cache misses requiring full shaping.
    pub misses: u64,
    /// Number of oldest entries evicted upon reaching capacity.
    pub evictions: u64,
    /// Current number of cached paragraphs.
    pub len: usize,
}

/// Multi-frame LRU cache holding shaped glyph runs across UI frames.
pub struct ShapedTextCache {
    max_entries: usize,
    current_frame: u64,
    next_lru_seq: u64,
    entries: HashMap<ShapedTextKey, StoredShapedText>,
    lru_order: BTreeMap<(u64, u64), ShapedTextKey>,
    scratch_buffer: Buffer,
    dyslexia_profile: UiDyslexiaFontProfile,
    font_families: BTreeMap<u64, String>,
    fallback_families: Vec<String>,
    dyslexia_font_loaded: bool,
    default_weight: Weight,
    opentype_features: UiOpenTypeFeatureSet,
    writing_mode: UiWritingMode,
    inline_widgets: Vec<InlineWidgetSpan>,
    stats: ShapedTextCacheStats,
}

impl ShapedTextCache {
    /// Creates a new shaped text layout cache bounded to `max_entries`.
    #[must_use]
    pub fn new(font_system: &mut FontSystem, max_entries: usize) -> Self {
        let scratch_buffer = Buffer::new(font_system, Metrics::new(16.0, 20.0));
        Self {
            max_entries: max_entries.max(1),
            current_frame: 1,
            next_lru_seq: 1,
            entries: HashMap::with_capacity(max_entries.min(256)),
            lru_order: BTreeMap::new(),
            scratch_buffer,
            dyslexia_profile: UiDyslexiaFontProfile::default(),
            font_families: BTreeMap::new(),
            fallback_families: Vec::new(),
            dyslexia_font_loaded: false,
            default_weight: Weight::NORMAL,
            opentype_features: UiOpenTypeFeatureSet::new(),
            writing_mode: UiWritingMode::HorizontalLtr,
            inline_widgets: Vec::new(),
            stats: ShapedTextCacheStats::default(),
        }
    }

    /// Configures OpenType feature overrides (`liga`, `tnum`, `smcp`, etc.) passed into shaping.
    pub fn set_opentype_features(&mut self, features: UiOpenTypeFeatureSet) {
        if self.opentype_features != features {
            self.opentype_features = features;
            self.clear();
        }
    }

    /// Configures horizontal vs vertical CJK writing mode applied during shaping.
    pub fn set_writing_mode(&mut self, mode: UiWritingMode) {
        if self.writing_mode != mode {
            self.writing_mode = mode;
            self.clear();
        }
    }

    /// Configures inline widget reservations preserved alongside shaped text runs.
    pub fn set_inline_widgets(&mut self, spans: Vec<InlineWidgetSpan>) {
        if self.inline_widgets != spans {
            self.inline_widgets = spans;
            self.clear();
        }
    }

    /// Configures ordered fallback typeface family names tried when a requested primary font
    /// lacks glyphs for a script.
    pub fn set_fallback_families(&mut self, families: Vec<String>) {
        if self.fallback_families != families {
            self.fallback_families = families;
            self.clear();
        }
    }

    /// Sets default variable-font weight axis (`100..=900`, mapped onto `cosmic_text::Weight`).
    pub fn set_default_weight(&mut self, weight: u16) {
        let clamped = weight.clamp(100, 900);
        if self.default_weight.0 != clamped {
            self.default_weight = Weight(clamped);
            self.clear();
        }
    }

    /// Returns the currently configured fallback family chain.
    #[must_use]
    pub fn fallback_families(&self) -> &[String] {
        &self.fallback_families
    }

    /// Returns the active variable-font weight axis (`100..=900`).
    #[must_use]
    pub const fn default_weight(&self) -> u16 {
        self.default_weight.0
    }

    /// Associates a numeric UI `font_id` with a loaded `fontdb` family name so
    /// [`UiDyslexiaFontProfile::preferred_font_id`] and `UiText::font_id` select that typeface.
    pub fn register_font_family(&mut self, font_id: u64, family_name: impl Into<String>) {
        self.font_families.insert(font_id, family_name.into());
        self.clear();
    }

    /// Updates the readability [`UiDyslexiaFontProfile`] applied to line height, font choice,
    /// and cache invalidation during paragraph shaping.
    pub fn set_dyslexia_profile(&mut self, profile: UiDyslexiaFontProfile) {
        let sanitized = profile.sanitized();
        if self.dyslexia_profile != sanitized {
            self.dyslexia_profile = sanitized;
            self.clear();
        }
    }

    /// Returns the active [`UiDyslexiaFontProfile`].
    #[must_use]
    pub const fn dyslexia_profile(&self) -> UiDyslexiaFontProfile {
        self.dyslexia_profile
    }

    /// Advances the logical frame stamp used for LRU aging.
    pub fn begin_frame(&mut self) {
        self.current_frame = self.current_frame.saturating_add(1);
    }

    /// Clears all cached shaping runs when runtime font files are hot-reloaded.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.lru_order.clear();
        self.stats.len = 0;
    }

    /// Returns cache hit, miss, eviction, and occupancy metrics.
    #[must_use]
    pub const fn stats(&self) -> ShapedTextCacheStats {
        self.stats
    }

    /// Returns cached shaped glyphs for `run`, shaping via `font_system` only on cache miss.
    pub fn get_or_shape(
        &mut self,
        font_system: &mut FontSystem,
        run: &ResolvedUiTextRun,
    ) -> &CachedShapedText {
        let font_size = run.font_size.max(1.0);
        let base_line_height = (font_size * 1.25).max(font_size + 2.0);
        let line_height = if self.dyslexia_profile.enabled {
            (base_line_height * self.dyslexia_profile.line_height_multiplier).max(font_size + 2.0)
        } else {
            base_line_height
        };
        let letter_spacing_em = if self.dyslexia_profile.enabled {
            self.dyslexia_profile.letter_spacing_em
        } else {
            0.0
        };
        let word_spacing_em = if self.dyslexia_profile.enabled {
            self.dyslexia_profile.word_spacing_em
        } else {
            0.0
        };
        let effective_font_id = if self.dyslexia_profile.enabled {
            self.dyslexia_profile
                .preferred_font_id
                .or(Some(
                    crate::unified_renderer::dyslexia_font::DEFAULT_DYSLEXIA_FONT_ID,
                ))
                .or(run.font_id)
        } else {
            run.font_id
        };
        let max_width = run.bounds.width().max(1.0);
        let max_height = run.bounds.height().max(line_height);
        let (effective_rtl, bidi_runs) = resolve_bidi_visual_runs_for_run(run);
        let key = ShapedTextKey {
            text: run.text.clone(),
            font_id: effective_font_id,
            font_size_bits: font_size.to_bits(),
            line_height_bits: line_height.to_bits(),
            max_width_bits: max_width.to_bits(),
            max_height_bits: max_height.to_bits(),
            align: alignment_tag(run.alignment),
            dir: u8::from(effective_rtl),
            wrap: true,
            dyslexia_enabled: self.dyslexia_profile.enabled,
            letter_spacing_bits: letter_spacing_em.to_bits(),
            word_spacing_bits: word_spacing_em.to_bits(),
            weight: self.default_weight.0,
            fallback_hash: crate::unified_renderer::text_plan_ops::fallback_families_hash(
                &self.fallback_families,
            ),
            opentype_hash: crate::unified_renderer::text_plan_ops::opentype_features_hash(
                &self.opentype_features,
            ),
            writing_mode: writing_mode_tag(self.writing_mode),
            inline_widgets_hash: crate::unified_renderer::text_plan_ops::inline_widgets_hash(
                &self.inline_widgets,
            ),
        };

        if self.entries.contains_key(&key) {
            self.stats.hits = self.stats.hits.saturating_add(1);
            if let Some(entry) = self.entries.get_mut(&key) {
                let seq = self.next_lru_seq;
                self.next_lru_seq = self.next_lru_seq.saturating_add(1);
                let old_stamp = (entry.last_used_frame, entry.lru_seq);
                let new_stamp = (self.current_frame, seq);
                entry.last_used_frame = self.current_frame;
                entry.lru_seq = seq;
                if let Some(old_k) = self.lru_order.remove(&old_stamp) {
                    self.lru_order.insert(new_stamp, old_k);
                }
            }
            return &self.entries.get(&key).expect("verified key").value;
        }

        self.stats.misses = self.stats.misses.saturating_add(1);
        self.evict_if_full();

        let cosmic_align = map_alignment_rtl(run.alignment, effective_rtl);
        self.scratch_buffer
            .set_metrics(Metrics::new(font_size, line_height));
        self.scratch_buffer.set_wrap(Wrap::Word);
        self.scratch_buffer
            .set_size(Some(max_width), Some(max_height));
        if self.dyslexia_profile.enabled && self.dyslexia_profile.preferred_font_id.is_none() {
            crate::unified_renderer::dyslexia_font::ensure_dyslexia_font_loaded(
                font_system,
                &mut self.font_families,
                &mut self.dyslexia_font_loaded,
            );
        }
        let family_name: Option<String> = effective_font_id
            .and_then(|id| self.font_families.get(&id))
            .filter(|name| family_exists_in_db(font_system, name))
            .or_else(|| {
                self.fallback_families
                    .iter()
                    .find(|name| family_exists_in_db(font_system, name))
                    .or_else(|| self.fallback_families.first())
            })
            .cloned();
        let family = family_name
            .as_deref()
            .map_or(Family::SansSerif, Family::Name);
        let mut attrs = Attrs::new()
            .family(family)
            .weight(self.default_weight)
            .font_features(build_cosmic_font_features(&self.opentype_features));
        if letter_spacing_em > 0.0 {
            attrs = attrs.letter_spacing(letter_spacing_em);
        }
        self.scratch_buffer
            .set_text(&run.text, &attrs, Shaping::Advanced, Some(cosmic_align));
        self.scratch_buffer.shape_until_scroll(font_system, false);

        let extra_space_px = word_spacing_em * font_size;
        let dyslexia_lh_mult = if self.dyslexia_profile.enabled {
            self.dyslexia_profile.line_height_multiplier.max(1.0)
        } else {
            1.0
        };
        let needs_advanced = text_needs_emoji_or_cjk_analysis(&run.text)
            || matches!(
                self.writing_mode,
                UiWritingMode::VerticalRl | UiWritingMode::VerticalLr
            )
            || !self.inline_widgets.is_empty();
        let advanced = needs_advanced.then(|| {
            let measurer = FontSystemTextMeasurer::with_style(
                font_system,
                family_name.as_deref(),
                self.default_weight,
                &self.opentype_features,
                letter_spacing_em,
                word_spacing_em,
                dyslexia_lh_mult,
            );
            analyze_advanced_text_run(
                &run.text,
                &AdvancedTypographySpec {
                    opentype_features: Some(&self.opentype_features),
                    writing_mode: self.writing_mode,
                    max_extent: max_width,
                    font_size,
                    column_gap: font_size * 0.25,
                    inline_widgets: &self.inline_widgets,
                },
                &measurer,
            )
        });
        let has_color_emoji = advanced.as_ref().is_some_and(|m| m.has_color_emoji);
        let mut emoji_ranges = Vec::new();
        if let Some(meta) = &advanced
            && meta.has_color_emoji
        {
            let mut cursor = 0_usize;
            for seg in &meta.emoji_segments {
                let end = cursor + seg.text.len();
                if seg.is_color_emoji {
                    emoji_ranges.push(cursor..end);
                }
                cursor = end;
            }
        }
        let mut glyphs = Vec::new();
        let mut line_count = 0_usize;
        let mut empty_lines = true;
        for layout_run in self.scratch_buffer.layout_runs() {
            empty_lines = false;
            line_count += 1;
            let mut extra_word_x = 0.0_f32;
            for glyph in layout_run.glyphs {
                let char_index = char_index_for_byte(&run.text, glyph.start);
                let tail = run.text.get(glyph.start..).unwrap_or("");
                let is_inline_slot = tail.starts_with(INLINE_SLOT_CHAR);
                let is_color_emoji = has_color_emoji
                    && emoji_ranges
                        .iter()
                        .any(|range| range.contains(&glyph.start));
                glyphs.push(CachedShapedGlyph {
                    font_id: glyph.font_id,
                    font_weight: glyph.font_weight,
                    glyph_id: glyph.glyph_id,
                    font_size: glyph.font_size,
                    cache_key_flags: glyph.cache_key_flags,
                    byte_start: glyph.start,
                    char_index,
                    x: glyph.x + extra_word_x,
                    y: glyph.y,
                    x_offset: glyph.x_offset,
                    y_offset: glyph.y_offset,
                    line_y: layout_run.line_y,
                    is_inline_slot,
                    is_color_emoji,
                });
                if extra_space_px > 0.0 && tail.chars().next().is_some_and(char::is_whitespace) {
                    extra_word_x += extra_space_px;
                }
            }
        }
        if let Some(meta) = &advanced {
            if !meta.vertical_placements.is_empty() {
                for g in &mut glyphs {
                    if let Some(vp) = meta.vertical_placements.get(g.char_index) {
                        g.x = vp.x;
                        g.y = 0.0;
                        g.line_y = vp.y;
                    }
                }
                line_count = meta
                    .vertical_placements
                    .iter()
                    .map(|p| p.column + 1)
                    .max()
                    .unwrap_or(line_count);
            } else if line_count <= 1 && meta.uax14_lines.len() > 1 {
                let mut line_start_x = vec![0.0_f32; meta.uax14_lines.len()];
                for (i, line_str) in meta.uax14_lines.iter().enumerate() {
                    if let Some(prev_bytes) = meta.uax14_lines.get(..i) {
                        let start_byte: usize = prev_bytes.iter().map(String::len).sum();
                        if let Some(first_g) = glyphs.iter().find(|g| g.byte_start >= start_byte) {
                            line_start_x[i] = first_g.x;
                        } else if !line_str.is_empty() {
                            line_start_x[i] = (i as f32) * max_width;
                        }
                    }
                }
                for g in &mut glyphs {
                    if let Some(line_idx) =
                        uax14_line_for_byte(&meta.uax14_lines, &run.text, g.byte_start)
                        && line_idx > 0
                    {
                        g.x -= line_start_x[line_idx];
                        g.line_y += (line_idx as f32) * line_height;
                    }
                }
                line_count = meta.uax14_lines.len();
            }
        }
        let _ = patch_missing_glyphs_with_fallbacks(
            font_system,
            &self.fallback_families,
            &run.text,
            &FallbackShapeSpec {
                font_size,
                line_height,
                weight: self.default_weight,
                features: &self.opentype_features,
                align: Some(cosmic_align),
                max_width,
                max_height,
            },
            &mut glyphs,
        );
        apply_inline_widget_glyph_spacing(&mut glyphs, &self.inline_widgets);
        super::text_bidi_order::apply_bidi_visual_run_order(&mut glyphs, &bidi_runs);
        let block_height = (line_count as f32) * line_height;
        let seq = self.next_lru_seq;
        self.next_lru_seq = self.next_lru_seq.saturating_add(1);
        self.lru_order
            .insert((self.current_frame, seq), key.clone());
        self.entries.insert(
            key.clone(),
            StoredShapedText {
                value: CachedShapedText {
                    glyphs,
                    block_height,
                    empty_lines,
                    has_color_emoji,
                    bidi_runs,
                    advanced,
                },
                last_used_frame: self.current_frame,
                lru_seq: seq,
            },
        );
        self.stats.len = self.entries.len();
        &self.entries.get(&key).expect("inserted key").value
    }

    fn evict_if_full(&mut self) {
        while self.entries.len() >= self.max_entries {
            let Some((&stamp, _)) = self.lru_order.iter().next() else {
                break;
            };
            if let Some(old_key) = self.lru_order.remove(&stamp) {
                self.entries.remove(&old_key);
                self.stats.evictions = self.stats.evictions.saturating_add(1);
            }
        }
        self.stats.len = self.entries.len();
    }
}

const fn alignment_tag(align: UiTextAlignment) -> u8 {
    match align {
        UiTextAlignment::Left => 0,
        UiTextAlignment::Center => 1,
        UiTextAlignment::Right => 2,
    }
}

const fn writing_mode_tag(mode: UiWritingMode) -> u8 {
    match mode {
        UiWritingMode::HorizontalLtr => 0,
        UiWritingMode::HorizontalRtl => 1,
        UiWritingMode::VerticalRl => 2,
        UiWritingMode::VerticalLr => 3,
    }
}

fn resolve_bidi_visual_runs_for_run(run: &ResolvedUiTextRun) -> (bool, Vec<BidiVisualRun>) {
    let base_hint = match run.direction {
        UiLayoutDirection::Rtl => UiTextDirection::Rtl,
        UiLayoutDirection::Ltr => UiTextDirection::Ltr,
        UiLayoutDirection::Inherit => UiTextDirection::Auto,
    };
    let (dir, runs) = resolve_bidi_visual_runs(&run.text, base_hint);
    (dir == UiTextDirection::Rtl, runs)
}

#[cfg(test)]
fn resolve_is_rtl(run: &ResolvedUiTextRun) -> bool {
    resolve_bidi_visual_runs_for_run(run).0
}

fn family_exists_in_db(font_system: &FontSystem, family_name: &str) -> bool {
    font_system.db().faces().any(|face| {
        face.families
            .iter()
            .any(|(f, _)| f.eq_ignore_ascii_case(family_name))
    })
}

fn uax14_line_for_byte(lines: &[String], text: &str, byte_start: usize) -> Option<usize> {
    let mut cursor = 0usize;
    for (idx, line) in lines.iter().enumerate() {
        let next = cursor.saturating_add(line.len());
        if byte_start < next || idx + 1 == lines.len() || cursor >= text.len() {
            return Some(idx);
        }
        cursor = next;
    }
    None
}

const fn map_alignment_rtl(align: UiTextAlignment, is_rtl: bool) -> Align {
    match align {
        UiTextAlignment::Left if is_rtl => Align::Right,
        UiTextAlignment::Left => Align::Left,
        UiTextAlignment::Center => Align::Center,
        UiTextAlignment::Right => Align::Right,
    }
}

fn char_index_for_byte(text: &str, byte_idx: usize) -> usize {
    let clamped = byte_idx.min(text.len());
    let safe_end = text
        .char_indices()
        .take_while(|&(idx, _)| idx <= clamped)
        .last()
        .map_or(0, |(idx, _)| if idx == clamped { clamped } else { idx });
    text.get(..safe_end)
        .map_or(0, |slice| slice.chars().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{UiLayoutDirection, UiRect, UiTextEffects};
    use cosmic_text::fontdb;
    use std::sync::Arc;

    fn sample_run(text: &str, size: f32) -> ResolvedUiTextRun {
        ResolvedUiTextRun {
            bounds: UiRect::new(0.0, 0.0, 200.0, 60.0),
            text: text.to_string(),
            font_size: size,
            font_id: None,
            measured_size: [60.0, size],
            line_count: 1,
            color: [1.0; 4],
            shadow_color: None,
            alignment: UiTextAlignment::Left,
            direction: UiLayoutDirection::Ltr,
            truncated_with_ellipsis: false,
            glyph_offsets: Vec::new(),
            glyph_alphas: Vec::new(),
            inline_icons: Vec::new(),
            effects: UiTextEffects::default(),
            links: Vec::new(),
        }
    }

    #[test]
    fn shaped_text_cache_hits_identical_runs_and_evicts_lru_on_overflow() {
        let font_bytes: &[u8] =
            include_bytes!("../../../../../irisui/irisui-text/assets/fonts/NotoSans-Regular.ttf");
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(Arc::new(font_bytes)));
        let mut fs = FontSystem::new_with_locale_and_db("en-US".to_string(), db);
        let mut cache = ShapedTextCache::new(&mut fs, 2);

        let a = sample_run("HP: 100", 16.0);
        let b = sample_run("Score: 50", 16.0);
        let c = sample_run("Level 2", 16.0);

        let _ = cache.get_or_shape(&mut fs, &a);
        let _ = cache.get_or_shape(&mut fs, &a);
        assert_eq!(cache.stats().misses, 1);
        assert_eq!(cache.stats().hits, 1);

        cache.begin_frame();
        let _ = cache.get_or_shape(&mut fs, &b);
        cache.begin_frame();
        let _ = cache.get_or_shape(&mut fs, &a);
        cache.begin_frame();
        let _ = cache.get_or_shape(&mut fs, &c);
        assert_eq!(cache.stats().evictions, 1);
        assert_eq!(cache.stats().len, 2);
    }

    #[test]
    fn resolve_is_rtl_respects_base_direction_on_mixed_bidi_runs() {
        let mut mixed_ltr = sample_run("Score: مرحبا", 16.0);
        mixed_ltr.direction = UiLayoutDirection::Ltr;
        assert!(!resolve_is_rtl(&mixed_ltr));

        let mut mixed_auto_rtl = sample_run("مرحبا Score", 16.0);
        mixed_auto_rtl.direction = UiLayoutDirection::Inherit;
        assert!(resolve_is_rtl(&mixed_auto_rtl));

        let mut mixed_auto_ltr = sample_run("Score: مرحبا", 16.0);
        mixed_auto_ltr.direction = UiLayoutDirection::Inherit;
        assert!(!resolve_is_rtl(&mixed_auto_ltr));

        let mut explicit_rtl = sample_run("Hello", 16.0);
        explicit_rtl.direction = UiLayoutDirection::Rtl;
        assert!(resolve_is_rtl(&explicit_rtl));

        let mut empty_ltr = sample_run("", 16.0);
        empty_ltr.direction = UiLayoutDirection::Inherit;
        assert!(!resolve_is_rtl(&empty_ltr));
    }

    #[test]
    fn dyslexia_profile_increases_shaped_line_height_and_invalidates_cache() {
        let font_bytes: &[u8] =
            include_bytes!("../../../../../irisui/irisui-text/assets/fonts/NotoSans-Regular.ttf");
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(Arc::new(font_bytes)));
        let mut fs = FontSystem::new_with_locale_and_db("en-US".to_string(), db);
        let mut cache = ShapedTextCache::new(&mut fs, 8);
        let run = sample_run("Readability check", 16.0);

        let base_height = cache.get_or_shape(&mut fs, &run).block_height;
        cache.set_dyslexia_profile(UiDyslexiaFontProfile {
            enabled: true,
            letter_spacing_em: 0.15,
            word_spacing_em: 0.2,
            line_height_multiplier: 2.0,
            preferred_font_id: None,
        });
        let expanded_height = cache.get_or_shape(&mut fs, &run).block_height;
        assert!(expanded_height > base_height * 1.8);
    }

    #[test]
    fn dyslexia_word_spacing_and_preferred_font_id_shift_glyph_positions() {
        let font_bytes: &[u8] =
            include_bytes!("../../../../../irisui/irisui-text/assets/fonts/NotoSans-Regular.ttf");
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(Arc::new(font_bytes)));
        let mut fs = FontSystem::new_with_locale_and_db("en-US".to_string(), db);
        let mut cache = ShapedTextCache::new(&mut fs, 8);
        cache.register_font_family(42, "Noto Sans");
        let run = sample_run("alpha beta", 20.0);

        let base_last_x = cache
            .get_or_shape(&mut fs, &run)
            .glyphs
            .last()
            .map_or(0.0, |g| g.x);
        cache.set_dyslexia_profile(UiDyslexiaFontProfile {
            enabled: true,
            letter_spacing_em: 0.0,
            word_spacing_em: 0.5,
            line_height_multiplier: 1.0,
            preferred_font_id: Some(42),
        });
        let spaced_last_x = cache
            .get_or_shape(&mut fs, &run)
            .glyphs
            .last()
            .map_or(0.0, |g| g.x);
        assert!(
            spaced_last_x >= base_last_x + 9.5,
            "expected >= +10px word spacing shift, got {base_last_x} -> {spaced_last_x}"
        );
    }

    #[test]
    fn bidi_visual_runs_fallback_chain_and_variable_weight_are_applied() {
        let mut fs = crate::unified_renderer::text_measurer::create_bundled_font_system();
        let mut cache = ShapedTextCache::new(&mut fs, 8);
        cache.set_fallback_families(vec!["Noto Sans".to_string()]);
        assert_eq!(cache.fallback_families(), &["Noto Sans".to_string()]);

        // Variable weight axis clamps cleanly to [100, 900].
        cache.set_default_weight(50);
        assert_eq!(cache.default_weight(), 100);
        cache.set_default_weight(1200);
        assert_eq!(cache.default_weight(), 900);
        cache.set_default_weight(700);

        let mixed = sample_run("مرحبا Hello 42", 18.0);
        let shaped = cache.get_or_shape(&mut fs, &mixed);
        assert!(
            shaped.bidi_runs.len() >= 2,
            "expected mixed RTL/LTR visual runs, got {:?}",
            shaped.bidi_runs
        );
        assert!(shaped.bidi_runs.iter().any(|r| r.is_rtl));
        assert!(shaped.bidi_runs.iter().any(|r| !r.is_rtl));
    }
}
