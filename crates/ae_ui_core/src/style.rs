// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stylesheet selector matching (`type`, `.class`, `#id`, descendant/child combinators,
//! `:hover`..`:rtl`), specificity cascade, `UiStyleRef` local override masks, `StyleSourceTrace`,
//! and `.aeuitheme` design token hot-reloading.

pub mod cascade;
pub mod selector;
pub mod theme;

#[cfg(test)]
mod tests;

pub use cascade::{
    StyleRuleOrigin, StyleSourceTrace, UiInteractionState, UiStyleApplyReport, UiStyleDeclValue,
    UiStyleEngine, UiStyleOverrideMask, UiStyleProperty, UiStyleRef, UiStyleRule, UiStyleRuleDecl,
    UiStyleSheetAsset,
};
pub use selector::{
    UiCombinator, UiCompoundSelector, UiPseudoClass, UiSelector, UiSelectorError, UiSpecificity,
};
pub use theme::{UiThemeAsset, UiThemeError, UiThemeMode, UiTokenValue};
