// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified widget contract (`UiWidget`), accessibility semantics (`UiSemantics`), resolved
//! cascade style bag (`UiResolvedWidgetStyle`), and evaluation context (`UiWidgetContext`).

pub mod semantics;
pub mod style_resolved;
pub mod trait_def;

pub use semantics::{UiSemanticChecked, UiSemanticRole, UiSemantics, UiWidgetContext};
pub use style_resolved::UiResolvedWidgetStyle;
pub use trait_def::UiWidget;
