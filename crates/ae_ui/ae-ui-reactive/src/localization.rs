// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuiloc` String Table assets (`UiLocaleAsset`), positional parameter
//! formatting (`{0}`, `{1}`), fallback locale chains, and reactive [`UiLocalizedText`] hot reload.

pub mod asset_override;
pub mod bidi;
pub mod icu;
pub mod runtime;
pub mod table;

#[cfg(test)]
mod tests;

pub use asset_override::{LocaleAssetOverride, LocaleAssetOverrideTable};

pub use bidi::{
    BidiVisualRun, UiTextDirection, detect_base_direction, resolve_bidi_visual_runs,
    resolve_paragraph_direction,
};
pub use icu::{
    IcuArg, PluralCategory, format_icu_message, format_locale_currency, format_locale_date,
    format_locale_number, select_plural_category,
};
pub use runtime::{UiLocaleApplyReport, UiLocalizationManager};
pub use table::{UiLocaleAsset, UiLocaleError, UiLocalizedText, format_localized_template};
