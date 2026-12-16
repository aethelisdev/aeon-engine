// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure UI widget contracts decoupled from concrete widget implementations: [`UiWidget`],
//! [`UiSemantics`], [`UiSemanticRole`], [`UiSemanticChecked`], [`UiWidgetContext`], and
//! [`UiResolvedWidgetStyle`].

pub mod semantics;
pub mod style_resolved;
pub mod trait_def;

pub use semantics::{UiSemanticChecked, UiSemanticRole, UiSemantics, UiWidgetContext};
pub use style_resolved::UiResolvedWidgetStyle;
pub use trait_def::{UiWidget, UiWidgetAdapter};
