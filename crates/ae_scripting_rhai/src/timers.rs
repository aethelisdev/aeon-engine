// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai ergonomic `after`/`every` closure & named-function timer registry backed by deterministic
//! host simulation timers ([`ae_scripting::HostScheduler`]).
//!
//! Named timers (`after(0.5, "spawn_wave")`) survive hot AST reloads automatically through
//! `HostScheduler`, whereas runtime `FnPtr` closures are scoped cleanly per [`crate::RhaiInstance`]
//! and reclaimed automatically when an AST is replaced.

use rhai::{AST, FnPtr};
use std::collections::HashMap;

/// Helper trampoline functions merged onto every compiled Rhai module AST so closure callbacks
/// execute via `Engine::call_fn_with_options` preserving `tag`, `Scope`, and sandbox quotas.
pub(crate) const TIMER_TRAMPOLINE_SOURCE: &str =
    "fn __ae_timer_cb0(cb) { call(cb) }\nfn __ae_timer_cb1(cb, ent) { call(cb, ent) }\n";

/// Target invocation mode registered alongside a host timer token.
#[derive(Debug, Clone)]
pub enum RhaiTimerTarget {
    /// Runtime closure captured inside the active AST generation.
    Closure(FnPtr),
    /// Named AST function surviving hot AST reloads as long as the symbol remains defined.
    ScriptFn(String),
}

/// Action queued synchronously during script execution to update [`RhaiTimerRegistry`].
#[derive(Debug, Clone)]
pub enum RhaiTimerAction {
    /// Registers or replaces callback metadata bound to `token`.
    Register {
        /// Deterministic host timer identifier string.
        token: String,
        /// Invocation target (`Closure` or reload-safe `ScriptFn`).
        target: RhaiTimerTarget,
        /// Whether timer repeats across intervals.
        repeat: bool,
    },
    /// Unregisters callback metadata bound to `token`.
    Cancel(String),
}

#[derive(Debug, Clone)]
struct ScheduledTimerEntry {
    target: RhaiTimerTarget,
    repeat: bool,
}

/// Per-instance callback registry resolving due `HostScheduler` timer names back into Rhai
/// closures or named AST functions.
#[derive(Debug, Default)]
pub struct RhaiTimerRegistry {
    entries: HashMap<String, ScheduledTimerEntry>,
}

impl RhaiTimerRegistry {
    /// Applies queued callback registration/cancellation deltas after a callback finishes.
    pub fn apply_actions(&mut self, actions: impl IntoIterator<Item = RhaiTimerAction>) {
        for action in actions {
            match action {
                RhaiTimerAction::Register {
                    token,
                    target,
                    repeat,
                } => {
                    self.entries
                        .insert(token, ScheduledTimerEntry { target, repeat });
                }
                RhaiTimerAction::Cancel(token) => {
                    self.entries.remove(&token);
                }
            }
        }
    }

    /// Resolves and consumes/retains the callback entry associated with due timer `name`.
    #[must_use]
    pub fn resolve_due(&mut self, name: &str) -> Option<RhaiTimerTarget> {
        let repeat = self.entries.get(name)?.repeat;
        if repeat {
            self.entries.get(name).map(|e| e.target.clone())
        } else {
            self.entries.remove(name).map(|e| e.target)
        }
    }

    /// Clears all per-instance closure bindings cleanly.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Resolves the helper trampoline function name (`__ae_timer_cb0` vs `__ae_timer_cb1`) matching
/// remaining uncurried parameter arity on `fn_ptr` against `ast`.
#[must_use]
pub(crate) fn trampoline_for_fn_ptr(ast: &AST, fn_ptr: &FnPtr) -> &'static str {
    let curried = fn_ptr.curry().len();
    let wants_entity = ast.iter_functions().any(|meta| {
        meta.name == fn_ptr.fn_name() && meta.params.len().saturating_sub(curried) == 1
    });
    if wants_entity {
        "__ae_timer_cb1"
    } else {
        "__ae_timer_cb0"
    }
}
