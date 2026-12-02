// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Resumable host query signal error and WebAssembly trap diagnostic formatting for Wasmi.

use crate::host_dispatch::HostWorldQuery;
use crate::types::WasmTrapReport;
use crate::wasm_sections::WasmDebugNames;
use core::fmt::{self, Display};
use wasmi::TrapCode;
use wasmi::errors::HostError;

/// Internal `HostError` marker carrying a synchronous [`HostWorldQuery`] across
/// `wasmi::TypedFunc::call_resumable` back to the host execution stack cleanly.
#[derive(Debug, Clone, Copy)]
pub struct HostQueryYield(pub HostWorldQuery);

impl Display for HostQueryYield {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "host world query yield")
    }
}

impl HostError for HostQueryYield {}

/// Converts a Wasmi trap or validation error into a human-readable [`WasmTrapReport`] enriched
/// with function symbols extracted from the module `"name"` custom section.
#[must_use]
pub fn format_wasmi_trap(
    err: &wasmi::Error,
    debug_names: &WasmDebugNames,
    script_path: &str,
    entry_export: &str,
) -> WasmTrapReport {
    let raw = err.to_string();
    let trap_label = match err.as_trap_code() {
        Some(TrapCode::OutOfFuel) => "execution fuel budget exhausted (possible infinite loop)",
        Some(TrapCode::MemoryOutOfBounds) => "linear memory access out of bounds",
        Some(TrapCode::TableOutOfBounds) => "indirect table access out of bounds",
        Some(TrapCode::StackOverflow) => "call stack recursion limit exceeded",
        Some(TrapCode::IntegerDivisionByZero) => "integer division by zero",
        Some(TrapCode::UnreachableCodeReached) => "unreachable / panic instruction executed",
        Some(TrapCode::IndirectCallToNull) => "indirect call through uninitialized function slot",
        Some(TrapCode::BadSignature) => "indirect call signature mismatch",
        _ => raw.as_str(),
    };

    let trace_frames = debug_names.resolve_trace_or_fallback(entry_export, &raw);
    let trace_joined = trace_frames.join(" <- ");
    let summary = format!(
        "WASM trap in '{script_path}' ({entry_export}): {trap_label} [trace: {trace_joined}]"
    );
    WasmTrapReport {
        summary,
        entry_export: entry_export.to_string(),
        module_name: debug_names.module_name.clone(),
        trace_frames,
    }
}

/// Builds an explicit [`WasmTrapReport`] when a resumable Wasmi invocation runs out of fuel.
#[must_use]
pub fn format_out_of_fuel_trap(
    debug_names: &WasmDebugNames,
    script_path: &str,
    entry_export: &str,
    fuel_limit: u64,
) -> WasmTrapReport {
    let trace_frames = debug_names.resolve_trace_or_fallback(entry_export, "");
    let trace_joined = trace_frames.join(" <- ");
    let summary = format!(
        "WASM trap in '{script_path}' ({entry_export}): exceeded fuel budget ({fuel_limit} ops) [trace: {trace_joined}]"
    );
    WasmTrapReport {
        summary,
        entry_export: entry_export.to_string(),
        module_name: debug_names.module_name.clone(),
        trace_frames,
    }
}