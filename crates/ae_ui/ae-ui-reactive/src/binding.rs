// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless MVVM data binding core (`UiViewModel`, `UiObservableCollection`, `UiPropertyPath`,
//! chained `UiValueConverter`, safe expression evaluator, `UiBindingEngine`, and `BindingDiagnostic`).
//!
//! Enforces equality guards and a strict `MAX_PROPAGATION_PASSES = 4` circuit breaker to
//! prevent infinite `TwoWay` propagation cycles.

pub mod asset;
pub mod converter;
pub mod diagnostics;
pub mod expr;
pub mod path;
pub mod runtime;
pub mod viewmodel;

pub use asset::{UiBindingAsset, UiBindingAssetRow, binding_mode_from_str, binding_mode_label};
pub use converter::{UiConverterChain, UiValueConverter};
pub use diagnostics::{
    BindingDiagnostic, BindingDiagnosticKind, BindingDiagnosticSeverity, MAX_PROPAGATION_PASSES,
    UiBindingError,
};
pub use expr::{UiBinaryOp, UiBindingExpr, UiExprNode, UiUnaryOp};
pub use path::{UiPathSegment, UiPropertyPath};
pub use runtime::{
    UiBinding, UiBindingEngine, UiBindingMode, UiBindingStepReport, UiBindingTarget,
};
pub use viewmodel::{
    UiCollectionDelta, UiObservableCollection, UiObservableItem, UiViewModel, UiViewModelValue,
    UiViewModelWriteOutcome,
};
