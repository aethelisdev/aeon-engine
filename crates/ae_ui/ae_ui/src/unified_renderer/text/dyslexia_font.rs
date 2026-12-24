// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bundled SIL-OFL OpenDyslexic Regular font loaded lazily when
//! [`ae_ui_core::UiDyslexiaFontProfile::enabled`] is active without an explicit override.

use cosmic_text::FontSystem;
use std::collections::BTreeMap;

/// Embedded SIL-OFL OpenDyslexic Regular OpenType font bytes.
pub const DEFAULT_DYSLEXIA_FONT_BYTES: &[u8] =
    include_bytes!("../../../assets/fonts/OpenDyslexic-Regular.otf");
/// Stable font identifier assigned to the bundled OpenDyslexic face.
pub const DEFAULT_DYSLEXIA_FONT_ID: u64 = 0xD151_E81A_0001;
/// Family name registered in `cosmic_text::FontSystem` for the bundled OpenDyslexic face.
pub const DEFAULT_DYSLEXIA_FONT_FAMILY: &str = "OpenDyslexic";

/// Lazily loads [`DEFAULT_DYSLEXIA_FONT_BYTES`] into `font_system` and registers
/// [`DEFAULT_DYSLEXIA_FONT_ID`] once.
pub(crate) fn ensure_dyslexia_font_loaded(
    font_system: &mut FontSystem,
    font_families: &mut BTreeMap<u64, String>,
    loaded: &mut bool,
) {
    if *loaded {
        return;
    }
    font_system
        .db_mut()
        .load_font_data(DEFAULT_DYSLEXIA_FONT_BYTES.to_vec());
    font_families
        .entry(DEFAULT_DYSLEXIA_FONT_ID)
        .or_insert_with(|| DEFAULT_DYSLEXIA_FONT_FAMILY.to_owned());
    *loaded = true;
}
