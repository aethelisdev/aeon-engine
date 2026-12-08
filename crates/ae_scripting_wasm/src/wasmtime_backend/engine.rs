// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Wasmtime Cranelift engine construction, bounded virtual-memory reservations, compiled module
//! cache, and live [`ScriptBackend`] implementation (`Faz 2B-1` + `Faz 2B-2`).

use super::instance::{WasmtimeInstance, WasmtimeStoreState};
use super::linker::build_wasmtime_linker;
use crate::types::WasmSandboxLimits;
use crate::wasm_sections::WasmDebugNames;
use ae_animator::EventPhase;
use ae_plugin_api::{ScriptLanguageKind, ScriptPropertyValue};
use ae_scripting::{
    HostSignal, ScriptBackend, ScriptHostContext, ScriptInstance, ScriptLifecyclePhase,
    ScriptPropertyDescriptor, ScriptStateSnapshot, SymbolId, SymbolInterner,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use wasmtime::{
    Config, Engine, Linker, Module, OptLevel, StoreLimits, StoreLimitsBuilder, WasmBacktraceDetails,
};

/// Default per-instance virtual memory reservation cap (`64 MiB`) preventing OS `vm.max_map_count`
/// exhaustion when 400+ entities instantiate WebAssembly stores concurrently.
pub const WASMTIME_MEMORY_RESERVATION_BYTES: u64 = 64 * 1024 * 1024;

/// Explicit unmapped linear-memory guard region (`64 KiB`) keeping total VM mappings compact.
pub const WASMTIME_MEMORY_GUARD_SIZE_BYTES: u64 = 64 * 1024;

/// Maximum guest Wasmtime call stack height in bytes (`512 KiB`).
pub const WASMTIME_MAX_WASM_STACK_BYTES: usize = 512 * 1024;

/// Virtual-memory and JIT tuning settings applied when constructing a [`WasmtimeBackend`] engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WasmtimeVirtualMemoryTuning {
    /// Virtual address reservation per linear memory in bytes (`64 MiB` default).
    pub memory_reservation: u64,
    /// Linear memory guard page size in bytes (`64 KiB` default).
    pub memory_guard_size: u64,
    /// Extra virtual reservation appended on memory relocation (`0` default to keep maps bounded).
    pub memory_reservation_for_growth: u64,
    /// Guest execution call stack ceiling in bytes (`512 KiB` default).
    pub max_wasm_stack: usize,
}

impl Default for WasmtimeVirtualMemoryTuning {
    fn default() -> Self {
        Self {
            memory_reservation: WASMTIME_MEMORY_RESERVATION_BYTES,
            memory_guard_size: WASMTIME_MEMORY_GUARD_SIZE_BYTES,
            memory_reservation_for_growth: 0,
            max_wasm_stack: WASMTIME_MAX_WASM_STACK_BYTES,
        }
    }
}

/// Cached Wasmtime compiled [`Module`] and parsed binary `"name"` symbol table.
pub struct CachedWasmtimeModule {
    module: Module,
    debug_names: Arc<WasmDebugNames>,
}

impl CachedWasmtimeModule {
    /// Returns the Cranelift-compiled [`Module`].
    #[must_use]
    pub const fn module(&self) -> &Module {
        &self.module
    }

    /// Returns parsed `"name"` custom-section debug metadata.
    #[must_use]
    pub fn debug_names(&self) -> &Arc<WasmDebugNames> {
        &self.debug_names
    }
}

/// Cranelift JIT WebAssembly runtime backend implementing [`ScriptBackend`] with shared compiled
/// modules and Linux `vm.max_map_count`-safe per-instance stores.
pub struct WasmtimeBackend {
    engine: Engine,
    linker: Linker<WasmtimeStoreState>,
    limits: WasmSandboxLimits,
    vm_tuning: WasmtimeVirtualMemoryTuning,
    modules: HashMap<String, CachedWasmtimeModule>,
}

impl Default for WasmtimeBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl WasmtimeBackend {
    /// Builds a [`WasmtimeBackend`] with default sandbox quotas and `64 MiB`/`64 KiB` virtual memory bounds.
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits_and_tuning(
            WasmSandboxLimits::default(),
            WasmtimeVirtualMemoryTuning::default(),
        )
    }

    /// Builds a [`WasmtimeBackend`] using explicit sandbox quotas and virtual-memory parameters.
    #[must_use]
    pub fn with_limits_and_tuning(
        limits: WasmSandboxLimits,
        vm_tuning: WasmtimeVirtualMemoryTuning,
    ) -> Self {
        let mut config = Config::new();
        config
            .consume_fuel(true)
            .wasm_backtrace_details(WasmBacktraceDetails::Enable)
            .cranelift_opt_level(OptLevel::Speed)
            .memory_reservation(vm_tuning.memory_reservation)
            .memory_guard_size(vm_tuning.memory_guard_size)
            .memory_reservation_for_growth(vm_tuning.memory_reservation_for_growth);
        let _ = config.max_wasm_stack(vm_tuning.max_wasm_stack);

        let engine = Engine::new(&config)
            .unwrap_or_else(|err| panic!("Failed to configure Wasmtime engine: {err}"));
        let linker = build_wasmtime_linker(&engine).unwrap_or_else(|_| Linker::new(&engine));

        Self {
            engine,
            linker,
            limits,
            vm_tuning,
            modules: HashMap::new(),
        }
    }

    /// Returns a reference to the underlying Cranelift [`Engine`].
    #[must_use]
    pub const fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Returns active per-instance sandbox limits.
    #[must_use]
    pub const fn limits(&self) -> &WasmSandboxLimits {
        &self.limits
    }

    /// Returns active virtual memory tuning parameters (`64 MiB` reservation / `64 KiB` guard).
    #[must_use]
    pub const fn vm_tuning(&self) -> &WasmtimeVirtualMemoryTuning {
        &self.vm_tuning
    }

    /// Builds a Wasmtime [`StoreLimits`] enforcing [`Self::limits`] per store.
    #[must_use]
    pub fn build_store_limits(&self) -> StoreLimits {
        StoreLimitsBuilder::new()
            .memory_size(self.limits.max_memory_bytes)
            .table_elements(self.limits.max_table_elements)
            .instances(4)
            .memories(2)
            .tables(4)
            .trap_on_grow_failure(true)
            .build()
    }

    /// Compiles and caches validated WebAssembly binary bytes under `script_path`.
    ///
    /// Preserves any previously cached module if compilation fails during live reload.
    pub fn compile_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String> {
        let module = Module::new(&self.engine, bytes)
            .map_err(|e| format!("Failed to compile Wasmtime module '{script_path}': {e}"))?;
        let debug_names = Arc::new(WasmDebugNames::parse(bytes));
        self.modules.insert(
            script_path.to_owned(),
            CachedWasmtimeModule {
                module,
                debug_names,
            },
        );
        Ok(())
    }

    /// Returns cached compiled module entry for `script_path`, if loaded.
    #[must_use]
    pub fn cached_module(&self, script_path: &str) -> Option<&CachedWasmtimeModule> {
        self.modules.get(script_path)
    }

    /// Returns parsed `"name"` debug info for `script_path`, if loaded.
    #[must_use]
    pub fn debug_names_for(&self, script_path: &str) -> Option<&WasmDebugNames> {
        self.modules
            .get(script_path)
            .map(|m| m.debug_names.as_ref())
    }
}

impl ScriptInstance for WasmtimeInstance {
    fn export_fields(&mut self, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
        Self::export_fields(self, symbols)
    }

    fn import_fields(&mut self, snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) {
        Self::import_fields(self, snapshot, symbols);
    }

    fn apply_overrides(
        &mut self,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        Self::apply_overrides(self, overrides)
    }

    fn read_property(&mut self, prop_name: &str) -> Option<ScriptPropertyValue> {
        Self::read_property(self, prop_name)
    }

    fn wants_lifecycle_phase(&self, phase: ScriptLifecyclePhase) -> bool {
        Self::wants_lifecycle_phase(self, phase)
    }

    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_lifecycle(self, phase, ctx)
    }

    fn invoke_collision(
        &mut self,
        other_bits: u64,
        normal: [f32; 3],
        impulse: f32,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_collision(self, other_bits, normal, impulse, is_enter, ctx)
    }

    fn invoke_trigger(
        &mut self,
        other_bits: u64,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_trigger(self, other_bits, is_enter, ctx)
    }

    fn invoke_signal(
        &mut self,
        signal: &HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_signal(self, signal, ctx)
    }

    fn invoke_timer(
        &mut self,
        timer_sym: SymbolId,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::invoke_timer(self, timer_sym.0, ctx)
    }

    fn invoke_custom_fn(
        &mut self,
        fn_name: &str,
        payload: &[u8],
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        Self::invoke_custom_fn(self, fn_name, payload, ctx)
    }

    fn invoke_animation_event(
        &mut self,
        event_name: &str,
        event_id: u32,
        float_val: f32,
        int_val: i32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::dispatch_animation_event(self, event_name, event_id, float_val, int_val, ctx)
    }

    fn invoke_animation_event_window(
        &mut self,
        event_name: &str,
        event_id: u32,
        phase: EventPhase,
        float_val: f32,
        int_val: i32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::dispatch_animation_event_window(
            self, event_name, event_id, phase, float_val, int_val, ctx,
        )
    }

    fn invoke_animator_state_change(
        &mut self,
        layer_id: u32,
        state_name: &str,
        state_id: u32,
        entering: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        Self::dispatch_animator_state_change(self, layer_id, state_name, state_id, entering, ctx)
    }
}

impl ScriptBackend for WasmtimeBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Wasm
    }

    fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String> {
        self.compile_module(script_path, bytes)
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
            .ok_or_else(|| format!("Wasmtime module '{script_path}' is not loaded"))?;

        let instance = WasmtimeInstance::instantiate(
            &self.engine,
            &self.linker,
            &cached.module,
            Arc::clone(&cached.debug_names),
            script_path.to_owned(),
            entity_bits,
            self.limits,
        )?;
        Ok(Box::new(instance))
    }

    fn describe_properties(&mut self, script_path: &str) -> Vec<ScriptPropertyDescriptor> {
        let Some(cached) = self.modules.get(script_path) else {
            return Vec::new();
        };
        let Ok(mut probe) = WasmtimeInstance::instantiate(
            &self.engine,
            &self.linker,
            &cached.module,
            Arc::clone(&cached.debug_names),
            script_path.to_owned(),
            0,
            self.limits,
        ) else {
            return Vec::new();
        };
        probe.describe_properties()
    }
}