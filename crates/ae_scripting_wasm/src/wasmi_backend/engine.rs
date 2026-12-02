// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`WasmiBackend`] implementing [`ae_scripting::ScriptBackend`] with shared module caching,
//! hot-reload atomic preservation on compile errors, and sandboxed per-instance VMs.

use super::instance::WasmiInstance;
use super::linker::build_wasmi_linker;
use crate::types::WasmSandboxLimits;
use crate::wasm_sections::WasmDebugNames;
use ae_plugin_api::{ScriptLanguageKind, ScriptPropertyValue};
use ae_scripting::{
    BackendInstanceHandle, HostSignal, ScriptBackend, ScriptHostContext, ScriptLifecyclePhase,
    ScriptPropertyDescriptor, ScriptStateSnapshot, SymbolId, SymbolInterner,
};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use wasmi::{Config, Engine, Linker, Module};

struct CachedWasmModule {
    module: Module,
    debug_names: Arc<WasmDebugNames>,
}

/// Bytecode-interpreted WebAssembly runtime backend implementing [`ScriptBackend`].
///
/// Compiles and caches validated [`wasmi::Module`] artifacts keyed by normalized script path
/// and instantiates fuel- and memory-bounded [`WasmiInstance`] stores per entity attachment.
pub struct WasmiBackend {
    engine: Engine,
    linker: Linker<super::instance::WasmiStoreState>,
    limits: WasmSandboxLimits,
    modules: HashMap<String, CachedWasmModule>,
    instances: HashMap<BackendInstanceHandle, WasmiInstance>,
    next_handle_id: u64,
}

impl Default for WasmiBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl WasmiBackend {
    /// Creates a [`WasmiBackend`] with default sandbox resource limits.
    #[must_use]
    pub fn new() -> Self {
        Self::with_limits(WasmSandboxLimits::default())
    }

    /// Creates a [`WasmiBackend`] with explicit fuel, memory, batch, and string quotas.
    #[must_use]
    pub fn with_limits(limits: WasmSandboxLimits) -> Self {
        let mut config = Config::default();
        config.consume_fuel(true);
        config.set_max_recursion_depth(limits.max_stack_recursion);

        let engine = Engine::new(&config);
        let linker = build_wasmi_linker(&engine).unwrap_or_else(|_| Linker::new(&engine));

        Self {
            engine,
            linker,
            limits,
            modules: HashMap::new(),
            instances: HashMap::new(),
            next_handle_id: 1,
        }
    }

    /// Returns the active sandbox limits enforced across all instantiated stores.
    #[must_use]
    pub const fn limits(&self) -> &WasmSandboxLimits {
        &self.limits
    }

    /// Returns extracted `"name"` custom section debug info for cached `script_path`, if any.
    #[must_use]
    pub fn debug_names_for(&self, script_path: &str) -> Option<&WasmDebugNames> {
        self.modules
            .get(script_path)
            .map(|m| m.debug_names.as_ref())
    }

    fn get_instance_mut(
        &mut self,
        handle: BackendInstanceHandle,
    ) -> Result<&mut WasmiInstance, String> {
        self.instances
            .get_mut(&handle)
            .ok_or_else(|| format!("Invalid WASM instance handle {}", handle.0))
    }
}

impl ScriptBackend for WasmiBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Wasm
    }

    fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String> {
        let module = Module::new(&self.engine, bytes)
            .map_err(|e| format!("Failed to compile WASM module '{script_path}': {e}"))?;
        let debug_names = Arc::new(WasmDebugNames::parse(bytes));
        self.modules.insert(
            script_path.to_owned(),
            CachedWasmModule {
                module,
                debug_names,
            },
        );
        Ok(())
    }

    fn instantiate(
        &mut self,
        script_path: &str,
        entity_bits: u64,
        _attachment_id: u64,
    ) -> Result<BackendInstanceHandle, String> {
        let cached = self
            .modules
            .get(script_path)
            .ok_or_else(|| format!("WASM module '{script_path}' is not loaded"))?;

        let instance = WasmiInstance::instantiate(
            &self.engine,
            &self.linker,
            &cached.module,
            Arc::clone(&cached.debug_names),
            script_path.to_owned(),
            entity_bits,
            self.limits,
        )?;

        let handle = BackendInstanceHandle(self.next_handle_id);
        self.next_handle_id = self.next_handle_id.saturating_add(1);
        self.instances.insert(handle, instance);
        Ok(handle)
    }

    fn describe_properties(&mut self, script_path: &str) -> Vec<ScriptPropertyDescriptor> {
        let Some(cached) = self.modules.get(script_path) else {
            return Vec::new();
        };
        let Ok(mut probe) = WasmiInstance::instantiate(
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

    fn export_fields(
        &mut self,
        instance: BackendInstanceHandle,
        symbols: &mut SymbolInterner,
    ) -> ScriptStateSnapshot {
        self.instances
            .get_mut(&instance)
            .map_or_else(ScriptStateSnapshot::new, |inst| inst.export_fields(symbols))
    }

    fn import_fields(
        &mut self,
        instance: BackendInstanceHandle,
        snapshot: &ScriptStateSnapshot,
        symbols: &SymbolInterner,
    ) {
        if let Some(inst) = self.instances.get_mut(&instance) {
            inst.import_fields(snapshot, symbols);
        }
    }

    fn apply_overrides(
        &mut self,
        instance: BackendInstanceHandle,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        self.get_instance_mut(instance)?.apply_overrides(overrides)
    }

    fn read_property(
        &mut self,
        instance: BackendInstanceHandle,
        prop_name: &str,
    ) -> Option<ScriptPropertyValue> {
        self.instances
            .get_mut(&instance)
            .and_then(|inst| inst.read_property(prop_name))
    }

    fn invoke_lifecycle(
        &mut self,
        instance: BackendInstanceHandle,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        self.get_instance_mut(instance)?
            .invoke_lifecycle(phase, ctx)
    }

    fn invoke_collision(
        &mut self,
        instance: BackendInstanceHandle,
        other_bits: u64,
        normal: [f32; 3],
        impulse: f32,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        self.get_instance_mut(instance)?
            .invoke_collision(other_bits, normal, impulse, is_enter, ctx)
    }

    fn invoke_trigger(
        &mut self,
        instance: BackendInstanceHandle,
        other_bits: u64,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        self.get_instance_mut(instance)?
            .invoke_trigger(other_bits, is_enter, ctx)
    }

    fn invoke_signal(
        &mut self,
        instance: BackendInstanceHandle,
        signal: &HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        self.get_instance_mut(instance)?.invoke_signal(signal, ctx)
    }

    fn invoke_timer(
        &mut self,
        instance: BackendInstanceHandle,
        timer_sym: SymbolId,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        self.get_instance_mut(instance)?
            .invoke_timer(timer_sym.0, ctx)
    }

    fn invoke_custom_fn(
        &mut self,
        instance: BackendInstanceHandle,
        fn_name: &str,
        payload: &[u8],
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        self.get_instance_mut(instance)?
            .invoke_custom_fn(fn_name, payload, ctx)
    }

    fn destroy_instance(&mut self, instance: BackendInstanceHandle) {
        self.instances.remove(&instance);
    }
}