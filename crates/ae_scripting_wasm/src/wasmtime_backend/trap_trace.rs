// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Wasmtime native trap, `WasmBacktrace`, and `"name"` custom section error diagnostics.

use crate::host_dispatch::HostWorldQuery;
use crate::types::WasmTrapReport;
use crate::wasm_sections::WasmDebugNames;
use core::fmt::{self, Display};
use wasmtime::{Trap, WasmBacktrace};

/// Error signal carrying a synchronous [`HostWorldQuery`] out of an async Wasmtime fiber.
#[derive(Debug, Clone, Copy)]
pub struct WasmtimeQueryYield(pub HostWorldQuery);

impl Display for WasmtimeQueryYield {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "wasmtime host world query yield")
    }
}

impl core::error::Error for WasmtimeQueryYield {}

/// Converts a Wasmtime runtime/trap error into a structured [`WasmTrapReport`] combining native
/// [`WasmBacktrace`] call frames with parsed binary `"name"` debug symbols.
#[must_use]
pub fn format_wasmtime_trap(
    err: &wasmtime::Error,
    debug_names: &WasmDebugNames,
    script_path: &str,
    entry_export: &str,
) -> WasmTrapReport {
    let root_text = err.root_cause().to_string();
    let trap_label = match err.downcast_ref::<Trap>() {
        Some(Trap::OutOfFuel) => "execution fuel budget exhausted (possible infinite loop)",
        Some(Trap::MemoryOutOfBounds) => "linear memory access out of bounds",
        Some(Trap::TableOutOfBounds) => "indirect table access out of bounds",
        Some(Trap::StackOverflow) => "call stack recursion limit exceeded",
        Some(Trap::IntegerDivisionByZero) => "integer division by zero",
        Some(Trap::IntegerOverflow) => "signed integer division overflow",
        Some(Trap::BadConversionToInteger) => "invalid float-to-integer conversion",
        Some(Trap::UnreachableCodeReached) => "unreachable / panic instruction executed",
        Some(Trap::IndirectCallToNull) => "indirect call through uninitialized function slot",
        Some(Trap::BadSignature) => "indirect call signature mismatch",
        Some(Trap::Interrupt) => "execution interrupted",
        _ => root_text.as_str(),
    };

    let mut trace_frames = Vec::new();
    if let Some(bt) = err.downcast_ref::<WasmBacktrace>() {
        for frame in bt.frames() {
            let idx = frame.func_index();
            let resolved = frame.func_name().or_else(|| debug_names.function_name(idx));
            let label = match resolved {
                Some(name) => format!("{name} (#{idx})"),
                None => format!("func#{idx}"),
            };
            trace_frames.push(label);
        }
    }

    if trace_frames.is_empty() {
        trace_frames = debug_names.resolve_trace_or_fallback(entry_export, &root_text);
    }

    WasmTrapReport::build(
        script_path,
        entry_export,
        trap_label,
        debug_names.module_name.clone(),
        trace_frames,
    )
}
