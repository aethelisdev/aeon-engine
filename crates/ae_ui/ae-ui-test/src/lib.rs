// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic headless verification harness (`golden`, `test_driver`) providing layout/draw
//! snapshot diffing, `InputReplay`, and seeded fuzzing suites.

pub mod golden;
pub mod test_driver;

pub use golden::{
    CURRENT_GOLDEN_SNAPSHOT_VERSION, CURRENT_INPUT_RECORDING_VERSION, InputReplay,
    LayoutTreeNodeSnapshot, LayoutTreeSnapshot, UiGoldenDiff, UiGoldenError, UiGoldenMismatch,
    UiGoldenMismatchKind, UiGoldenSnapshot, UiInputRecorder, UiInputRecording,
    UiRecordedInputEvent, UiRecordedInputKind, UiReplayError, UiReplayStepReport,
    compare_golden_snapshots, compute_golden_digest_fnv1a,
};
pub use test_driver::{
    DeterministicPrng, UiFuzzConfig, UiFuzzReport, UiLayoutInvariantViolation, UiTestDriver,
    is_rtl_mirrored, run_layout_fuzz_suite, run_primitives_fuzz_suite, run_rich_text_fuzz_suite,
};
