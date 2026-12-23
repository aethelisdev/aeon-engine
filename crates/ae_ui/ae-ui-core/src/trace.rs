// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Diagnostic inspector trace types (`UiInspectorTrace`, `UiHitTestProbe`) recording
//! node invalidation causes and pointer hit-test resolution paths.

pub mod cpu_profiler;
pub mod inspector;

#[cfg(test)]
mod tests;

pub use cpu_profiler::{UiCpuProfiler, UiWidgetCostPhase, UiWidgetCpuCost};
pub use inspector::{UiHitTestProbe, UiHitTestRejectReason, UiInspectorTrace};
