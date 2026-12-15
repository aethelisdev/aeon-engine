// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Fault-tolerant compilation diagnostics emitted by [`crate::AnimatorControllerAsset::compile`].

use crate::ids::{StableLayerId, StableMachineId, StableNodeId, StableParamId};
use serde::{Deserialize, Serialize};

/// Severity level assigned to a controller compilation diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiagnosticSeverity {
    /// Non-fatal issue; the state falls back to Bind/Reference Pose or neutral defaults.
    Warning,
    /// Structural error in a node, transition, or condition; the offending element is skipped safely.
    Error,
}

/// Machine-readable diagnostic classification for UI warning badges and hot-reload reporting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DiagnosticCode {
    /// Asset `format_version` is newer than [`crate::ANIMATOR_FORMAT_VERSION`].
    UnsupportedFormatVersion,
    /// Asset contains no layers; runtime produces an empty neutral evaluation.
    EmptyController,
    /// Layer references a missing or invalid root state machine GUID.
    MissingRootStateMachine,
    /// State machine references an entry state GUID that does not exist in its state list.
    MissingEntryState,
    /// State references a logical clip GUID not present in the clip slot table.
    MissingClipSlot,
    /// Transition targets a source or destination state GUID that could not be resolved.
    BrokenTransitionEndpoint,
    /// Condition or state modifier references a parameter GUID that does not exist.
    MissingParameter,
    /// Condition operator is incompatible with the referenced parameter's runtime type.
    ParameterTypeMismatch,
    /// Sub-state machine node references a non-existent or cyclic child machine GUID.
    InvalidSubStateMachine,
    /// 2D blend space contains non-finite coordinates or fewer than 1 valid sample point.
    DegenerateBlendSpace,
    /// Duplicate persistent GUID was detected and deduplicated deterministically.
    DuplicateStableGuid,
    /// Non-finite (`NaN`/`Inf`) timing or weight value was clamped to a safe finite range.
    NonFiniteNumericValue,
}

/// Optional source location pinpointing which asset element triggered a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DiagnosticLocation {
    /// Layer GUID where the issue occurred, if applicable.
    pub layer_guid: Option<StableLayerId>,
    /// State machine GUID where the issue occurred, if applicable.
    pub machine_guid: Option<StableMachineId>,
    /// State or sub-state machine node GUID where the issue occurred, if applicable.
    pub node_guid: Option<StableNodeId>,
    /// Parameter GUID involved in the issue, if applicable.
    pub param_guid: Option<StableParamId>,
}

/// Non-panicking diagnostic entry returned alongside a compiled animator controller.
///
/// The editor surfaces warnings as badges on affected graph nodes and Inspector rows while the
/// runtime continues safely using Bind/Reference Pose fallbacks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompileDiagnostic {
    /// Whether the issue is a warning or a skipped structural error.
    pub severity: DiagnosticSeverity,
    /// Categorized diagnostic code for programmatic handling and UI badges.
    pub code: DiagnosticCode,
    /// Source element GUIDs associated with this diagnostic.
    pub location: DiagnosticLocation,
    /// Concise English engineering message describing the fallback behavior applied.
    pub message: String,
}

impl CompileDiagnostic {
    /// Constructs a warning diagnostic at `location` with `code` and `message`.
    #[must_use]
    pub fn warning(
        code: DiagnosticCode,
        location: DiagnosticLocation,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: DiagnosticSeverity::Warning,
            code,
            location,
            message: message.into(),
        }
    }

    /// Constructs an error diagnostic at `location` with `code` and `message`.
    #[must_use]
    pub fn error(
        code: DiagnosticCode,
        location: DiagnosticLocation,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity: DiagnosticSeverity::Error,
            code,
            location,
            message: message.into(),
        }
    }
}
