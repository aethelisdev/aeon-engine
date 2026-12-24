// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Re-exports offline UI baking utilities from `ae-ui-core` and adds `.aeuiloc` subset helpers.

pub use ae_ui_core::bake::{
    FontSubsetSpec, PackedUiAtlas, UiAtlasInput, UiAtlasManifest, UiAtlasRegion,
    bake_alpha_hit_mask_bytes, collect_font_subset_from_texts, pack_static_ui_atlas,
};
use ae_ui_reactive::localization::UiLocaleAsset;

/// Extracts a deterministic [`FontSubsetSpec`] spanning all translation values in `locales`.
#[must_use]
pub fn collect_font_subset_from_locales(
    locales: &[&UiLocaleAsset],
    always_include_ascii: bool,
) -> FontSubsetSpec {
    collect_font_subset_from_texts(
        locales
            .iter()
            .flat_map(|loc| loc.entries.values().map(String::as_str)),
        always_include_ascii,
    )
}
