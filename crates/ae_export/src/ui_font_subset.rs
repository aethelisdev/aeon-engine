// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure-Rust binary OpenType/TrueType font subsetting preserving a `Unicode` `cmap` table so
//! subsetted fonts emitted during export load directly in runtime shapers.

use allsorts::binary::read::ReadScope;
use allsorts::font::{Font, MatchingPresentation};
use allsorts::font_data::FontData;
use allsorts::subset::{CmapTarget, SubsetProfile, subset};
use std::collections::BTreeSet;

/// Produces a standalone minimal OpenType/TrueType font containing only `.notdef` (`0`) plus
/// glyphs mapped from `codepoints`, preserving a valid `Unicode` `cmap` table.
pub fn subset_font_bytes(font_bytes: &[u8], codepoints: &[u32]) -> Result<Vec<u8>, String> {
    if font_bytes.is_empty() {
        return Err("Font input buffer is empty".to_owned());
    }
    let scope = ReadScope::new(font_bytes);
    let font_file = scope
        .read::<FontData<'_>>()
        .map_err(|err| format!("Failed to parse font container: {err}"))?;
    let provider = font_file
        .table_provider(0)
        .map_err(|err| format!("Failed to open font face 0: {err}"))?;
    let mut font =
        Font::new(provider).map_err(|err| format!("Failed to inspect font tables: {err}"))?;

    let mut glyph_ids = BTreeSet::new();
    glyph_ids.insert(0u16);
    for &cp in codepoints {
        if let Some(ch) = char::from_u32(cp) {
            let (gid, _) = font.lookup_glyph_index(ch, MatchingPresentation::NotRequired, None);
            if gid != 0 {
                glyph_ids.insert(gid);
            }
        }
    }
    let gids: Vec<u16> = glyph_ids.into_iter().collect();
    let provider_out = font_file
        .table_provider(0)
        .map_err(|err| format!("Failed to reopen font tables: {err}"))?;
    subset(
        &provider_out,
        &gids,
        &SubsetProfile::Minimal,
        CmapTarget::Unicode,
    )
    .map_err(|err| format!("Font subsetting failed: {err}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_subset_font_bytes_shrinks_opendyslexic_and_preserves_unicode_cmap() {
        let src = include_bytes!("../../ae_ui/ae_ui/assets/fonts/OpenDyslexic-Regular.otf");
        let codepoints: Vec<u32> = "Hello Aeon!".chars().map(u32::from).collect();
        let out = subset_font_bytes(src, &codepoints).expect("subset OpenDyslexic");
        assert!(!out.is_empty());
        assert!(out.len() < src.len(), "subset must be smaller than source");

        let scope = ReadScope::new(&out);
        let parsed = scope.read::<FontData<'_>>().expect("parse subsetted font");
        let provider = parsed.table_provider(0).expect("table provider");
        let mut font = Font::new(provider).expect("Font::new");
        let (gid_h, _) = font.lookup_glyph_index('H', MatchingPresentation::NotRequired, None);
        assert_ne!(gid_h, 0);

        // Negative case: empty buffer fails cleanly instead of panicking.
        assert!(subset_font_bytes(&[], &codepoints).is_err());
    }
}
