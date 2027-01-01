// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Real `cosmic-text` [`UiTextMeasurer`] implementation shared with [`crate::unified_renderer::glyph_cache`]
//! font initialization, replacing `MonospaceMockTextMeasurer` in runtime layout passes.
//!
//! Uses `std::sync::Mutex` (never `RefCell`) so [`CosmicTextMeasurer`] satisfies `Send + Sync`
//! safely without exposing borrow-guard wrappers.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use ae_ui_core::UiDyslexiaFontProfile;
use ae_ui_core::traits::{UiMeasuredText, UiTextMeasureRequest, UiTextMeasurer};
use cosmic_text::{Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight, Wrap, fontdb};

const BUNDLED_SANS_FONT: &[u8] =
    include_bytes!("../../../../../irisui/irisui-text/assets/fonts/NotoSans-Regular.ttf");
const MAX_MEASURE_CACHE_ENTRIES: usize = 512;

static SYSTEM_FONT_FACES: std::sync::OnceLock<Vec<fontdb::FaceInfo>> = std::sync::OnceLock::new();

fn cached_system_font_faces() -> &'static [fontdb::FaceInfo] {
    SYSTEM_FONT_FACES
        .get_or_init(|| {
            let mut scratch = fontdb::Database::new();
            scratch.load_system_fonts();
            scratch.faces().cloned().collect()
        })
        .as_slice()
}

/// Starts scanning OS system font directories once on a background thread so UI startup
/// does not block on filesystem traversal while subsequent fallback loads reuse the cache.
pub fn preload_system_fonts_in_background() {
    if SYSTEM_FONT_FACES.get().is_some() {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("ae-system-font-scan".to_string())
        .spawn(|| {
            let _ = cached_system_font_faces();
        });
}

/// Non-blocking variant of [`load_system_fonts_into_db`].
///
/// Returns `None` while [`preload_system_fonts_in_background`] has not finished populating the
/// global cache yet so callers on the render thread never stall waiting for OS font scanning.
pub fn try_load_system_fonts_into_db(db: &mut fontdb::Database) -> Option<usize> {
    let faces = SYSTEM_FONT_FACES.get()?;
    let before = db.faces().count();
    for face in faces {
        db.push_face_info(face.clone());
    }
    Some(db.faces().count().saturating_sub(before))
}

/// Loads cached OS system font metadata into `db` for missing-glyph fallback after bundled faces.
///
/// The OS font directory tree is scanned at most once per process; subsequent databases reuse
/// the cached `FaceInfo` slice without touching disk again. Returns the number of added faces.
pub fn load_system_fonts_into_db(db: &mut fontdb::Database) -> usize {
    let before = db.faces().count();
    for face in cached_system_font_faces() {
        db.push_face_info(face.clone());
    }
    db.faces().count().saturating_sub(before)
}

/// Scans an explicit directory into `db`, returning the number of newly loaded font faces.
///
/// Missing or non-directory paths safely return `0` without disturbing existing bundled faces.
pub fn load_fonts_from_dir(db: &mut fontdb::Database, dir: &std::path::Path) -> usize {
    if !dir.is_dir() {
        return 0;
    }
    let before = db.faces().count();
    db.load_fonts_dir(dir);
    db.faces().count().saturating_sub(before)
}

/// Creates a `cosmic_text::FontSystem` seeded with the bundled sans-serif font bytes.
///
/// Shared SSOT between [`CosmicTextMeasurer`] and [`crate::unified_renderer::glyph_cache::UiGlyphAtlasCache`].
#[must_use]
pub(crate) fn create_bundled_font_system() -> FontSystem {
    let mut db = fontdb::Database::new();
    db.load_font_source(fontdb::Source::Binary(Arc::new(BUNDLED_SANS_FONT)));
    let family = db
        .faces()
        .next()
        .and_then(|f| f.families.first())
        .map(|(name, _)| name.clone());
    if let Some(family) = family {
        db.set_sans_serif_family(family);
    }
    FontSystem::new_with_locale_and_db("en-US".to_string(), db)
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct MeasureKey {
    text: String,
    font_id: Option<u64>,
    font_size_bits: u32,
    max_width_bits: Option<u32>,
    dyslexia_enabled: bool,
    line_height_mult_bits: u32,
    letter_spacing_bits: u32,
    word_spacing_bits: u32,
    weight: u16,
}

struct CosmicMeasurerState {
    font_system: FontSystem,
    scratch: Buffer,
    cache: HashMap<MeasureKey, UiMeasuredText>,
    font_families: BTreeMap<u64, String>,
    dyslexia_profile: UiDyslexiaFontProfile,
    default_weight: Weight,
    system_fonts_loaded: bool,
}

/// Thread-safe `cosmic-text` backed [`UiTextMeasurer`] with bounded measurement memoization.
pub struct CosmicTextMeasurer {
    inner: Mutex<CosmicMeasurerState>,
}

impl Default for CosmicTextMeasurer {
    fn default() -> Self {
        Self::new()
    }
}

impl CosmicTextMeasurer {
    /// Initializes a measurer backed by the bundled UI sans-serif font.
    #[must_use]
    pub fn new() -> Self {
        let mut font_system = create_bundled_font_system();
        let scratch = Buffer::new(&mut font_system, Metrics::new(16.0, 20.0));
        Self {
            inner: Mutex::new(CosmicMeasurerState {
                font_system,
                scratch,
                cache: HashMap::with_capacity(64),
                font_families: BTreeMap::new(),
                dyslexia_profile: UiDyslexiaFontProfile::default(),
                default_weight: Weight::NORMAL,
                system_fonts_loaded: false,
            }),
        }
    }

    /// Non-blocking variant of [`Self::load_system_fonts`].
    ///
    /// Returns `None` if the background OS font scan has not completed yet, keeping `state`
    /// unmarked so a later frame attaches fallback faces once ready.
    pub fn try_load_system_fonts(&self) -> Option<usize> {
        let Ok(mut state) = self.inner.lock() else {
            return Some(0);
        };
        if state.system_fonts_loaded {
            return Some(0);
        }
        let added = try_load_system_fonts_into_db(state.font_system.db_mut())?;
        state.system_fonts_loaded = true;
        if added > 0 {
            state.cache.clear();
        }
        Some(added)
    }

    /// Scans OS font directories into the underlying `fontdb` database once per measurer.
    pub fn load_system_fonts(&self) -> usize {
        let Ok(mut state) = self.inner.lock() else {
            return 0;
        };
        if state.system_fonts_loaded {
            return 0;
        }
        let added = load_system_fonts_into_db(state.font_system.db_mut());
        state.system_fonts_loaded = true;
        if added > 0 {
            state.cache.clear();
        }
        added
    }

    /// Loads additional TTF/OTF bytes and optionally registers the typeface family under `font_id`.
    pub fn load_font_bytes(&self, font_id: Option<u64>, bytes: Vec<u8>) -> Option<String> {
        let Ok(mut state) = self.inner.lock() else {
            return None;
        };
        let db = state.font_system.db_mut();
        let before: std::collections::HashSet<_> = db.faces().map(|f| f.id).collect();
        db.load_font_data(bytes);
        let family_name = db
            .faces()
            .find(|f| !before.contains(&f.id))
            .and_then(|f| f.families.first().map(|(name, _)| name.clone()));
        if let (Some(id), Some(name)) = (font_id, family_name.as_ref()) {
            state.font_families.insert(id, name.clone());
        }
        state.cache.clear();
        family_name
    }

    /// Updates dyslexia readability metrics affecting measured line height and letter spacing.
    pub fn set_dyslexia_profile(&self, profile: UiDyslexiaFontProfile) {
        let sanitized = profile.sanitized();
        if let Ok(mut state) = self.inner.lock()
            && state.dyslexia_profile != sanitized
        {
            state.dyslexia_profile = sanitized;
            state.cache.clear();
        }
    }

    /// Sets default font weight (`100..=900`) used for variable font measurement.
    pub fn set_default_weight(&self, weight: u16) {
        let clamped = weight.clamp(100, 900);
        if let Ok(mut state) = self.inner.lock()
            && state.default_weight.0 != clamped
        {
            state.default_weight = Weight(clamped);
            state.cache.clear();
        }
    }

    /// Returns the number of cached measurement entries.
    #[must_use]
    pub fn cache_len(&self) -> usize {
        self.inner.lock().map_or(0, |s| s.cache.len())
    }
}

impl UiTextMeasurer for CosmicTextMeasurer {
    fn measure_text(&self, request: &UiTextMeasureRequest<'_>) -> UiMeasuredText {
        if request.text.is_empty() {
            return UiMeasuredText::default();
        }
        let font_size = if request.font_size.is_finite() {
            request.font_size.max(1.0)
        } else {
            1.0
        };
        let req_lh_scale = if request.line_height_scale.is_finite() {
            request.line_height_scale.max(0.5)
        } else {
            1.2
        };
        let max_width = request
            .max_width
            .filter(|w| w.is_finite() && *w > 0.0)
            .map(|w| w.max(1.0));

        let Ok(mut state) = self.inner.lock() else {
            return UiMeasuredText::default();
        };
        let dyslexia = state.dyslexia_profile;
        let line_mult = if dyslexia.enabled {
            dyslexia.line_height_multiplier.max(1.0) * req_lh_scale
        } else {
            req_lh_scale
        };
        let letter_spacing = if dyslexia.enabled {
            dyslexia.letter_spacing_em.max(0.0)
        } else {
            0.0
        };
        let word_spacing = if dyslexia.enabled {
            dyslexia.word_spacing_em.max(0.0)
        } else {
            0.0
        };
        let req_font = (request.font_id != 0).then_some(request.font_id);
        let effective_font_id = if dyslexia.enabled {
            dyslexia.preferred_font_id.or(req_font)
        } else {
            req_font
        };
        let key = MeasureKey {
            text: request.text.to_string(),
            font_id: effective_font_id,
            font_size_bits: font_size.to_bits(),
            max_width_bits: max_width.map(f32::to_bits),
            dyslexia_enabled: dyslexia.enabled,
            line_height_mult_bits: line_mult.to_bits(),
            letter_spacing_bits: letter_spacing.to_bits(),
            word_spacing_bits: word_spacing.to_bits(),
            weight: state.default_weight.0,
        };
        if let Some(&cached) = state.cache.get(&key) {
            return cached;
        }

        let line_height = (font_size * line_mult).max(font_size + 2.0);
        let CosmicMeasurerState {
            font_system,
            scratch,
            cache,
            font_families,
            default_weight,
            ..
        } = &mut *state;
        let family = effective_font_id
            .and_then(|id| font_families.get(&id))
            .map_or(Family::SansSerif, |name| Family::Name(name.as_str()));
        let mut attrs = Attrs::new().family(family).weight(*default_weight);
        if letter_spacing > 0.0 {
            attrs = attrs.letter_spacing(letter_spacing);
        }
        scratch.set_metrics(Metrics::new(font_size, line_height));
        scratch.set_wrap(if max_width.is_some() {
            Wrap::Word
        } else {
            Wrap::None
        });
        scratch.set_size(max_width, None);
        scratch.set_text(request.text, &attrs, Shaping::Advanced, None);
        scratch.shape_until_scroll(font_system, false);

        let mut measured_w = 0.0_f32;
        let mut lines = 0_u32;
        for run in scratch.layout_runs() {
            lines = lines.saturating_add(1);
            if run.line_w.is_finite() {
                measured_w = measured_w.max(run.line_w);
            }
        }
        let space_count = if word_spacing > 0.0 {
            request.text.chars().filter(|c| c.is_whitespace()).count() as f32
        } else {
            0.0
        };
        let extra_word_w = space_count * word_spacing * font_size;
        let line_count = lines.max(1);
        let res = UiMeasuredText {
            width: (measured_w + extra_word_w).max(0.0),
            height: (line_count as f32) * line_height,
            line_count,
            first_line_baseline: font_size,
        };
        if cache.len() >= MAX_MEASURE_CACHE_ENTRIES {
            cache.clear();
        }
        cache.insert(key, res);
        res
    }
}

/// Zero-`RefCell` scoped [`UiTextMeasurer`] adapter wrapping a caller-owned `&mut FontSystem`
/// with full font-family, weight, dyslexia spacing, and `OpenType` feature fidelity so UAX #14
/// line wrapping matches shaped GPU metrics.
pub(crate) struct FontSystemTextMeasurer<'a> {
    font_system: Mutex<&'a mut FontSystem>,
    scratch: Mutex<Buffer>,
    family_name: Option<String>,
    weight: Weight,
    font_features: cosmic_text::FontFeatures,
    letter_spacing_em: f32,
    word_spacing_em: f32,
    line_height_multiplier: f32,
}

impl<'a> FontSystemTextMeasurer<'a> {
    pub(crate) fn with_style(
        font_system: &'a mut FontSystem,
        family_name: Option<&str>,
        weight: Weight,
        opentype_features: &ae_ui_core::UiOpenTypeFeatureSet,
        letter_spacing_em: f32,
        word_spacing_em: f32,
        line_height_multiplier: f32,
    ) -> Self {
        let scratch = Buffer::new(font_system, Metrics::new(16.0, 20.0));
        Self {
            font_system: Mutex::new(font_system),
            scratch: Mutex::new(scratch),
            family_name: family_name.map(str::to_owned),
            weight,
            font_features: crate::unified_renderer::text_advanced_shape::build_cosmic_font_features(
                opentype_features,
            ),
            letter_spacing_em: if letter_spacing_em.is_finite() {
                letter_spacing_em.max(0.0)
            } else {
                0.0
            },
            word_spacing_em: if word_spacing_em.is_finite() {
                word_spacing_em.max(0.0)
            } else {
                0.0
            },
            line_height_multiplier: if line_height_multiplier.is_finite() {
                line_height_multiplier.max(1.0)
            } else {
                1.0
            },
        }
    }
}

impl UiTextMeasurer for FontSystemTextMeasurer<'_> {
    fn measure_text(&self, request: &UiTextMeasureRequest) -> UiMeasuredText {
        let font_size = if request.font_size.is_finite() {
            request.font_size.max(1.0)
        } else {
            1.0
        };
        let line_mult = if request.line_height_scale.is_finite() {
            request.line_height_scale.max(0.5) * self.line_height_multiplier
        } else {
            1.2 * self.line_height_multiplier
        };
        let line_height = (font_size * line_mult).max(font_size + 2.0);
        let max_width = request
            .max_width
            .filter(|w| w.is_finite() && *w > 0.0)
            .map(|w| w.max(1.0));
        let (Ok(mut fs), Ok(mut buf)) = (self.font_system.lock(), self.scratch.lock()) else {
            return UiMeasuredText::default();
        };
        let family = self
            .family_name
            .as_deref()
            .map_or(Family::SansSerif, Family::Name);
        let mut attrs = Attrs::new()
            .family(family)
            .weight(self.weight)
            .font_features(self.font_features.clone());
        if self.letter_spacing_em > 0.0 {
            attrs = attrs.letter_spacing(self.letter_spacing_em);
        }
        buf.set_metrics(Metrics::new(font_size, line_height));
        buf.set_wrap(if max_width.is_some() {
            Wrap::Word
        } else {
            Wrap::None
        });
        buf.set_size(max_width, None);
        buf.set_text(request.text, &attrs, Shaping::Advanced, None);
        buf.shape_until_scroll(&mut fs, false);
        let mut w = 0.0_f32;
        let mut lines = 0_u32;
        for run in buf.layout_runs() {
            lines = lines.saturating_add(1);
            if run.line_w.is_finite() {
                w = w.max(run.line_w);
            }
        }
        let extra_word_w = if self.word_spacing_em > 0.0 {
            (request.text.chars().filter(|c| c.is_whitespace()).count() as f32)
                * self.word_spacing_em
                * font_size
        } else {
            0.0
        };
        UiMeasuredText {
            width: (w + extra_word_w).max(0.0),
            height: (lines.max(1) as f32) * line_height,
            line_count: lines.max(1),
            first_line_baseline: font_size,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosmic_measurer_produces_proportional_widths_wraps_and_caches() {
        let measurer = CosmicTextMeasurer::new();
        let narrow = measurer.measure_text(&UiTextMeasureRequest::new("iiiiii", 16.0, None));
        let wide = measurer.measure_text(&UiTextMeasureRequest::new("WWWWWW", 16.0, None));
        assert!(wide.width > narrow.width, "proportional font shaping");
        assert_eq!(measurer.cache_len(), 2);

        // Wrapping produces > 1 lines under tight width.
        let wrapped = measurer.measure_text(&UiTextMeasureRequest::new(
            "Hello world from Aeon Engine UI",
            16.0,
            Some(64.0),
        ));
        assert!(wrapped.line_count > 1);

        // Empty and NaN inputs degrade safely without panicking.
        let empty = measurer.measure_text(&UiTextMeasureRequest::new("", 16.0, None));
        assert_eq!(empty.width, 0.0);
        let nan_size =
            measurer.measure_text(&UiTextMeasureRequest::new("Hi", f32::NAN, Some(f32::NAN)));
        assert!(nan_size.width.is_finite() && nan_size.height.is_finite());

        // Enabling word_spacing_em invalidates cache and expands multi-word measured width cleanly.
        let base_words =
            measurer.measure_text(&UiTextMeasureRequest::new("one two three", 20.0, None));
        measurer.set_dyslexia_profile(UiDyslexiaFontProfile {
            enabled: true,
            letter_spacing_em: 0.0,
            word_spacing_em: 0.5,
            ..UiDyslexiaFontProfile::default()
        });
        let spaced_words =
            measurer.measure_text(&UiTextMeasureRequest::new("one two three", 20.0, None));
        assert!((spaced_words.width - (base_words.width + 20.0)).abs() < 1e-2);
    }

    #[test]
    fn load_fonts_from_dir_rejects_missing_and_file_paths_safely() {
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(Arc::new(BUNDLED_SANS_FONT)));
        let bundled_faces = db.faces().count();
        assert!(bundled_faces >= 1);

        let missing = std::path::Path::new("/nonexistent_aeon_font_dir_9f8e7d6c");
        assert_eq!(load_fonts_from_dir(&mut db, missing), 0);
        let not_a_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        assert_eq!(load_fonts_from_dir(&mut db, &not_a_dir), 0);
        assert_eq!(db.faces().count(), bundled_faces);
    }

    #[test]
    fn bundled_font_system_pins_sans_serif_family_against_os_fonts() {
        let mut fs = create_bundled_font_system();
        let bundled_family = fs
            .db()
            .faces()
            .next()
            .and_then(|f| f.families.first())
            .map(|(name, _)| name.clone())
            .expect("bundled font must declare a family name");
        assert_eq!(
            fs.db().family_name(&Family::SansSerif),
            bundled_family.as_str()
        );
        // Appending a fake system font named "Arial" (matching Windows default) must not shadow it.
        fs.db_mut().push_face_info(fontdb::FaceInfo {
            id: fontdb::ID::dummy(),
            source: fontdb::Source::Binary(Arc::new(BUNDLED_SANS_FONT)),
            index: 0,
            families: vec![("Arial".to_string(), fontdb::Language::English_UnitedStates)],
            post_script_name: "Arial".to_string(),
            style: fontdb::Style::Normal,
            weight: fontdb::Weight::NORMAL,
            stretch: fontdb::Stretch::Normal,
            monospaced: false,
        });
        assert_eq!(
            fs.db().family_name(&Family::SansSerif),
            bundled_family.as_str()
        );
    }

    #[test]
    fn load_system_fonts_preserves_bundled_shaping_and_fallback_db() {
        let mut db = fontdb::Database::new();
        db.load_font_source(fontdb::Source::Binary(Arc::new(BUNDLED_SANS_FONT)));
        let bundled_faces = db.faces().count();
        let added = load_system_fonts_into_db(&mut db);
        assert_eq!(db.faces().count(), bundled_faces + added);

        let measurer = CosmicTextMeasurer::new();
        let before = measurer.measure_text(&UiTextMeasureRequest::new("Aeon 123", 16.0, None));
        let first_added = measurer.load_system_fonts();
        let second_added = measurer.load_system_fonts();
        assert_eq!(first_added, added);
        assert_eq!(
            second_added, 0,
            "repeated load_system_fonts calls must be idempotent"
        );
        let after = measurer.measure_text(&UiTextMeasureRequest::new("Aeon 123", 16.0, None));
        assert!(after.width > 0.0 && after.width.is_finite());
        assert!(
            (after.width - before.width).abs() < 1e-2,
            "bundled ASCII face must remain active (before={before:?}, after={after:?})"
        );
    }
}
