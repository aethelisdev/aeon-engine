// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sandboxed `RhaiBackend` implementing [`ae_scripting::ScriptBackend`] with `Arc<Engine>`,
//! immutable shared compiled `AST` caches, atomic reload preservation on syntax errors,
//! and reflected property descriptor extraction.

use crate::api::register_aeon_api;
use crate::bridge::{RhaiWorkerPool, ast_may_use_queries};
use crate::instance::RhaiInstance;
use crate::properties::{
    PropertyCommentMeta, describe_properties_from_ast, parse_property_metadata,
};
use crate::timers::TIMER_TRAMPOLINE_SOURCE;
use crate::types::RhaiSandboxLimits;
use ae_plugin_api::ScriptLanguageKind;
use ae_scripting::{ScriptBackend, ScriptInstance, ScriptPropertyDescriptor};
use rhai::{AST, Dynamic, Engine, OptimizationLevel, Scope};
use std::collections::HashMap;
use std::sync::Arc;

struct CachedRhaiModule {
    ast: AST,
    metadata: HashMap<String, PropertyCommentMeta>,
    uses_live_queries: bool,
}

/// Embedded Rhai runtime backend implementing [`ScriptBackend`] for `0 ms` source reload
/// prototyping alongside WebAssembly system scripts.
///
/// Shares a single immutable `Arc<rhai::Engine>` configured with operation, call-stack depth,
/// string, array, and map quotas across all entity instances and parallel `std::thread::scope`
/// worker slices cleanly without `unsafe`, `Rc`, or `RefCell`.
pub struct RhaiBackend {
    engine: Arc<Engine>,
    timer_trampoline: AST,
    limits: RhaiSandboxLimits,
    modules: HashMap<String, CachedRhaiModule>,
    worker_pool: Arc<RhaiWorkerPool>,
}

impl Default for RhaiBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl RhaiBackend {
    /// Creates a [`RhaiBackend`] with default execution and allocation quotas.
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(RhaiSandboxLimits::default())
    }

    /// Creates a [`RhaiBackend`] enforcing explicit operation, call depth, and container limits.
    #[must_use]
    pub fn with_limits(limits: RhaiSandboxLimits) -> Self {
        let mut engine = Engine::new();
        engine.set_max_operations(limits.max_operations);
        engine.set_max_call_levels(limits.max_call_levels);
        engine.set_max_expr_depths(limits.max_expr_depth, limits.max_expr_depth);
        engine.set_max_string_size(limits.max_string_bytes);
        engine.set_max_array_size(limits.max_array_size);
        engine.set_max_map_size(limits.max_map_size);
        register_aeon_api(&mut engine);
        let timer_trampoline = engine
            .compile(TIMER_TRAMPOLINE_SOURCE)
            .unwrap_or_else(|_| AST::empty());

        Self {
            engine: Arc::new(engine),
            timer_trampoline,
            limits,
            modules: HashMap::new(),
            worker_pool: Arc::new(RhaiWorkerPool::new()),
        }
    }

    /// Returns the active sandbox resource quotas enforced across all Rhai evaluations.
    #[must_use]
    pub const fn limits(&self) -> &RhaiSandboxLimits {
        &self.limits
    }
}

impl ScriptBackend for RhaiBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Rhai
    }

    fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String> {
        let source = core::str::from_utf8(bytes)
            .map_err(|e| format!("Invalid UTF-8 in Rhai script '{script_path}': {e}"))?;

        let compiled = self
            .engine
            .compile(source)
            .map_err(|e| format!("Failed to compile Rhai script '{script_path}': {e}"))?;
        let compiled = propagate_top_level_constants(&self.engine, compiled);
        let mut ast = compiled.merge(&self.timer_trampoline);
        ast.set_source(script_path);

        let metadata = parse_property_metadata(source);
        let uses_live_queries = ast_may_use_queries(source);
        self.modules.insert(
            script_path.to_owned(),
            CachedRhaiModule {
                ast,
                metadata,
                uses_live_queries,
            },
        );
        Ok(())
    }

    fn instantiate(
        &mut self,
        script_path: &str,
        entity_bits: u64,
        _attachment_id: u64,
    ) -> Result<Box<dyn ScriptInstance>, String> {
        let cached = self
            .modules
            .get(script_path)
            .ok_or_else(|| format!("Rhai script '{script_path}' is not loaded"))?;

        let instance = RhaiInstance::instantiate(
            Arc::clone(&self.engine),
            cached.ast.clone(),
            script_path.to_owned(),
            entity_bits,
            cached.uses_live_queries,
            Arc::clone(&self.worker_pool),
        )?;
        Ok(Box::new(instance))
    }

    fn describe_properties(&mut self, script_path: &str) -> Vec<ScriptPropertyDescriptor> {
        let Some(cached) = self.modules.get(script_path) else {
            return Vec::new();
        };
        describe_properties_from_ast(&self.engine, &cached.ast, &cached.metadata)
    }
}

fn propagate_top_level_constants(engine: &Engine, ast: AST) -> AST {
    let mut probe_scope = Scope::new();
    let _ = engine.eval_ast_with_scope::<Dynamic>(&mut probe_scope, &ast);

    let mut const_scope = Scope::new();
    for (name, is_const, val) in probe_scope.iter_raw() {
        if is_const && !name.starts_with("__") {
            const_scope.push_constant(name, val.clone());
        }
    }
    if const_scope.is_empty() {
        ast
    } else {
        engine.optimize_ast(&const_scope, ast, OptimizationLevel::Simple)
    }
}
