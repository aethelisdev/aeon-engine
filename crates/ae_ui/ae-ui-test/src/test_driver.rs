// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Minimal headless verification driver (`UiTestDriver`) and deterministic adversarial fuzz
//! harness verifying layout stability, RTL mirroring, Rich Text fitting, and hit-test invariants.

pub mod driver;
pub mod dsl;
pub mod fuzz;

#[cfg(test)]
mod tests;

pub use driver::{UiLayoutInvariantViolation, UiTestDriver};
pub use dsl::{UiDslA11ySnapshot, UiDslFlowOp, is_rtl_mirrored};
pub use fuzz::{
    DeterministicPrng, UiFuzzConfig, UiFuzzReport, run_layout_fuzz_suite,
    run_primitives_fuzz_suite, run_rich_text_fuzz_suite,
};
