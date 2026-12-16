// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuiloc` String Table assets (`UiLocaleAsset`), positional parameter
//! formatting (`{0}`, `{1}`), fallback locale chains, and reactive [`UiLocalizedText`] hot reload.

pub mod runtime;
pub mod table;

#[cfg(test)]
mod tests;

pub use runtime::{UiLocaleApplyReport, UiLocalizationManager};
pub use table::{UiLocaleAsset, UiLocaleError, UiLocalizedText, format_localized_template};
