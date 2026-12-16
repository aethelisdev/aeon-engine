// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Binding diagnostics, circuit-breaker constant (`MAX_PROPAGATION_PASSES = 4`), and error
//! enumerations shared by [`UiBindingEngine`](super::UiBindingEngine) and `Trigger -> Action` graphs.

use ae_ecs::Entity;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Hard upper bound on per-frame bidirectional binding propagation iterations before cutting cycles.
///
/// Shared by `U2.1b` MVVM bindings and `U3.2c` `ValueChanged -> SetViewModelProp` rules.
pub const MAX_PROPAGATION_PASSES: u32 = 4;

/// Severity classification attached to [`BindingDiagnostic`] entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BindingDiagnosticSeverity {
    /// Informational trace event.
    Info,
    /// Non-fatal runtime guard triggered (e.g. propagation pass circuit breaker).
    Warning,
    /// Hard binding evaluation error preventing target/source synchronization.
    Error,
}

/// Structured cause identifying why a binding warning or error was recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindingDiagnosticKind {
    /// Propagation failed to converge within [`MAX_PROPAGATION_PASSES`] passes and was halted.
    MaxPropagationPassesExceeded {
        /// Number of propagation passes executed before breaking the cycle.
        passes: u32,
    },
    /// Referenced ViewModel name does not exist in `UiBindingEngine`.
    MissingViewModel {
        /// Name of the missing ViewModel.
        view_model: String,
    },
    /// Property path did not resolve inside the ViewModel.
    MissingPath {
        /// Parent ViewModel name.
        view_model: String,
        /// Unresolved path string.
        path: String,
    },
    /// Value converter or expression failed (e.g. non-invertible TwoWay write or division by zero).
    ConversionFailed {
        /// Human-readable diagnostic description.
        detail: String,
    },
    /// Writing the converted value to the target ECS widget/list failed.
    TargetWriteFailed {
        /// Target entity ID.
        entity: Entity,
        /// Target widget type identifier.
        widget_type: String,
        /// Target property key.
        property: String,
        /// Underlying reflection error message.
        detail: String,
    },
    /// Reading the current value from a `TwoWay` or `OneWayToSource` target failed.
    TargetReadFailed {
        /// Target entity ID.
        entity: Entity,
        /// Target widget type identifier.
        widget_type: String,
        /// Target property key.
        property: String,
        /// Underlying reflection error message.
        detail: String,
    },
    /// Collection target could not sync because source path was not a `UiObservableCollection`.
    CollectionBindingMismatch {
        /// Detailed mismatch description.
        detail: String,
    },
}

/// Diagnostic trace entry surfaced by Live UI Debugger (`U7.1`) and test assertions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindingDiagnostic {
    /// ID of the binding that emitted this diagnostic (`0` for engine-wide pass breakers).
    pub binding_id: u64,
    /// Diagnostic severity.
    pub severity: BindingDiagnosticSeverity,
    /// Categorized cause payload.
    pub kind: BindingDiagnosticKind,
    /// Concise formatted explanation.
    pub message: String,
}

/// Errors emitted while parsing binding paths/expressions or evaluating ViewModel/converter steps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiBindingError {
    /// Malformed [`UiPropertyPath`](super::UiPropertyPath) syntax (empty, trailing `.`, bad index).
    InvalidPath {
        /// Raw input path string.
        input: String,
        /// Reason parsing failed.
        reason: &'static str,
    },
    /// Malformed [`UiBindingExpr`](super::UiBindingExpr) expression syntax.
    InvalidExpression {
        /// Raw expression source.
        source: String,
        /// Reason parsing failed.
        reason: &'static str,
    },
    /// Missing ViewModel key or segment while reading/writing path.
    UnresolvedPath {
        /// Target path string.
        path: String,
        /// Missing segment description.
        detail: String,
    },
    /// Converter or expression failed to evaluate forward or reverse.
    ConversionError {
        /// Failure cause.
        detail: String,
    },
    /// Attempted to write non-finite float (`NaN` / `inf`) into a ViewModel property.
    NonFiniteValue {
        /// Target path string.
        path: String,
    },
}

impl fmt::Display for UiBindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath { input, reason } => {
                write!(f, "invalid UI property path '{input}': {reason}")
            }
            Self::InvalidExpression { source, reason } => {
                write!(f, "invalid binding expression '{source}': {reason}")
            }
            Self::UnresolvedPath { path, detail } => {
                write!(f, "unresolved ViewModel path '{path}': {detail}")
            }
            Self::ConversionError { detail } => write!(f, "binding conversion error: {detail}"),
            Self::NonFiniteValue { path } => {
                write!(f, "rejected non-finite float write for path '{path}'")
            }
        }
    }
}
