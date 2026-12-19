// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic serialized `LayoutTree` + `ResolvedUiDrawStream` golden snapshot comparator
//! and `UiInputRecording` / `InputReplay` verification harness (`U2.4`).
//!
//! Zero GPU or windowing dependencies; offscreen WGPU pixel golden comparison plugs into the
//! same snapshot contracts at `U4.1a`.

mod diff;
pub mod replay;
pub mod snapshot;
#[cfg(test)]
mod tests;

pub use replay::{
    CURRENT_INPUT_RECORDING_VERSION, InputReplay, UiInputRecorder, UiInputRecording,
    UiRecordedInputEvent, UiRecordedInputKind, UiReplayError, UiReplayStepReport,
};
pub use snapshot::{
    CURRENT_GOLDEN_SNAPSHOT_VERSION, LayoutTreeNodeSnapshot, LayoutTreeSnapshot, UiGoldenDiff,
    UiGoldenError, UiGoldenMismatch, UiGoldenMismatchKind, UiGoldenSnapshot,
    compare_golden_snapshots, compute_golden_digest_fnv1a,
};
