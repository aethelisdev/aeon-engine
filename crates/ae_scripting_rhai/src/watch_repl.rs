// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated Watch / REPL expression evaluator (`eval_watch`) over a live entity's `Scope`
//! preserving `ScriptHostContext` access, AST helper functions, and operation/depth quotas
//! without faulting live script attachments on invalid user expressions.

use crate::bridge::{RhaiCommandSink, ast_may_use_queries, run_with_host_bridge};
use ae_scripting::ScriptHostContext;
use rhai::{AST, CallFnOptions, Dynamic, Engine, Scope};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

const WATCH_FN_NAME: &str = "__ae_watch_eval";

/// Borrowed instance runtime references consumed by [`eval_watch_expression`].
pub struct WatchEvalTarget<'a> {
    /// Shared sandboxed Rhai engine.
    pub engine: &'a Engine,
    /// Entity's compiled AST supplying script-local helper functions.
    pub ast: &'a AST,
    /// Isolated mutable entity scope preserved across REPL calls.
    pub scope: &'a mut Scope<'static>,
    /// Shared deferred host command sink.
    pub sink: &'a Arc<Mutex<RhaiCommandSink>>,
    /// Per-instance deterministic callback timer counter.
    pub next_timer_id: &'a Arc<AtomicU64>,
    /// True if the owning script AST already uses synchronous live host queries.
    pub base_uses_queries: bool,
}

/// Evaluates `expr` against an entity's isolated `scope` and compiled `ast` functions inside
/// full sandbox limits, returning formatted result text cleanly without polluting `scope` with
/// temporary `let` bindings.
pub fn eval_watch_expression(
    target: WatchEvalTarget<'_>,
    expr: &str,
    ctx: &mut ScriptHostContext<'_>,
) -> Result<String, String> {
    let trimmed = expr.trim();
    if trimmed.is_empty() {
        return Err("Watch expression cannot be empty".to_owned());
    }

    let wrapped = format!("fn {WATCH_FN_NAME}() {{\n{trimmed}\n}}");
    let watch_ast = target
        .engine
        .compile_with_scope(target.scope, &wrapped)
        .map_err(|err| format!("Watch compile error: {err}"))?;

    let combined = target.ast.clone_functions_only().merge(&watch_ast);

    let uses_queries = target.base_uses_queries || ast_may_use_queries(trimmed);
    let engine = target.engine;
    let scope = target.scope;
    let value = run_with_host_bridge(
        ctx,
        target.sink,
        target.next_timer_id,
        uses_queries,
        move |tag| {
            let options = CallFnOptions::new()
                .eval_ast(false)
                .rewind_scope(true)
                .with_tag(tag);
            engine
                .call_fn_with_options::<Dynamic>(options, scope, &combined, WATCH_FN_NAME, ())
                .map_err(|err| format!("Watch eval error: {err}"))
        },
    )?;

    Ok(format_watch_value(&value))
}

fn format_watch_value(value: &Dynamic) -> String {
    if value.is_unit() {
        return "()".to_owned();
    }
    if let Ok(text) = value.clone().into_string() {
        return format!("{text:?}");
    }
    value.to_string()
}
