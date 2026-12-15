// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe thread-compatible host bridge connecting `'static` Rhai script callbacks to borrowed
//! [`ae_scripting::ScriptHostContext`] without `unsafe`, `RefCell`, or global state.

mod ops;
mod query_exec;

pub use ops::{
    ActionQueryMode, RhaiCommandSink, RhaiDeferredOp, RhaiHostQuery, RhaiHostQueryResult,
};
pub use query_exec::{RhaiCallTag, RhaiQueryClient, ast_may_use_queries, run_with_host_bridge};
