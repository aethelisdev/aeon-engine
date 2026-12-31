// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated per-entity Wasmi `Store` + `Instance` execution wrapper, `FrameContextSlab`
//! single-copy sync, cached `TypedFunc` dispatch, and field snapshot/override exchange.

use super::trap_trace::{HostQueryYield, format_out_of_fuel_trap, format_wasmi_trap};
use crate::abi_contract::{
    DEFAULT_SCRATCH_OFFSET, EXPORT_APPLY_PROPERTY, EXPORT_DESCRIBE_PROPERTIES,
    EXPORT_DESERIALIZE_FIELDS, EXPORT_FRAME_CONTEXT_PTR, EXPORT_HOST_SCRATCH_PTR, EXPORT_MEMORY,
    EXPORT_ON_ANIMATION_EVENT, EXPORT_ON_ANIMATION_EVENT_WINDOW, EXPORT_ON_COLLISION_ENTER,
    EXPORT_ON_COLLISION_EXIT, EXPORT_ON_COLLISION_STAY, EXPORT_ON_CUSTOM_CALL, EXPORT_ON_DESTROY,
    EXPORT_ON_FIXED_UPDATE, EXPORT_ON_JOINT_BROKEN_2D, EXPORT_ON_LATE_UPDATE, EXPORT_ON_SIGNAL,
    EXPORT_ON_START, EXPORT_ON_STATE_ENTER, EXPORT_ON_STATE_EXIT, EXPORT_ON_TIMER,
    EXPORT_ON_TRIGGER_ENTER, EXPORT_ON_TRIGGER_EXIT, EXPORT_ON_TRIGGER_STAY, EXPORT_ON_UPDATE,
    EXPORT_ON_VALIDATE, EXPORT_READ_PROPERTY, EXPORT_SERIALIZE_FIELDS, HOST_SCRATCH_CAPACITY,
    decode_property_descriptors, decode_property_value, decode_state_snapshot,
    encode_property_assignment, encode_state_snapshot, lifecycle_export_name, read_guest_bytes,
    write_guest_bytes,
};
use crate::host_dispatch::buffers::frame_slab_bytes;
use crate::host_dispatch::{
    HostQueryResult, HostStateBuffer, populate_frame_slab, resolve_world_query,
};
use crate::types::{
    WASM_TICK_ALL, WASM_TICK_FIXED_UPDATE, WASM_TICK_LATE_UPDATE, WASM_TICK_UPDATE,
    WasmSandboxLimits,
};
use crate::wasm_sections::WasmDebugNames;
use ae_plugin_api::ScriptPropertyValue;
use ae_scripting::{
    HostSignal, ScriptHostContext, ScriptLifecyclePhase, ScriptPropertyDescriptor,
    ScriptStateSnapshot, SymbolInterner,
};
use std::collections::BTreeMap;
use std::sync::Arc;
use wasmi::{
    Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
    TypedResumableCall, Val, WasmParams, WasmResults,
};

/// Host-data struct stored inside each isolated `wasmi::Store<WasmiStoreState>`.
pub struct WasmiStoreState {
    /// Active sandbox security and memory quotas.
    pub limits: WasmSandboxLimits,
    /// Host command/log/symbol buffers swapped in and out per invocation.
    pub host: HostStateBuffer,
    /// Wasmi linear memory and table growth limiter.
    pub store_limits: StoreLimits,
    /// Per-instance bitmask controlling `Update`/`FixedUpdate`/`LateUpdate` dispatch.
    pub tick_mask: u8,
    /// Cached exported linear `"memory"` handle populated right after instantiation so
    /// runtime host imports bypass `Caller::get_export` lookups.
    pub memory: Option<Memory>,
}

type CollisionEnterFunc = TypedFunc<(u64, u64, f32, f32, f32, f32), ()>;
type JointBroken2DFunc = TypedFunc<(u64, u64, u64, f32, f32), ()>;
type SignalFunc = TypedFunc<(u64, u64, u32, f32, f32, f32, f32), ()>;
type CustomCallFunc = TypedFunc<(u64, i32, i32, i32, i32), i32>;
type AnimEventFunc = TypedFunc<(u64, u32, i32, i32, f32, i32), ()>;
type AnimEventWindowFunc = TypedFunc<(u64, u32, u32, i32, i32, f32, i32), ()>;
type StateChangeFunc = TypedFunc<(u64, u32, u32, i32, i32), ()>;

#[derive(Clone)]
pub(super) struct CachedExports {
    on_validate: Option<TypedFunc<u64, ()>>,
    on_start: Option<TypedFunc<u64, ()>>,
    on_fixed_update: Option<TypedFunc<(u64, f32), ()>>,
    on_update: Option<TypedFunc<(u64, f32), ()>>,
    on_late_update: Option<TypedFunc<(u64, f32), ()>>,
    on_destroy: Option<TypedFunc<u64, ()>>,
    on_collision_enter: Option<CollisionEnterFunc>,
    on_collision_stay: Option<CollisionEnterFunc>,
    on_collision_exit: Option<TypedFunc<(u64, u64), ()>>,
    on_trigger_enter: Option<TypedFunc<(u64, u64), ()>>,
    on_trigger_stay: Option<TypedFunc<(u64, u64), ()>>,
    on_trigger_exit: Option<TypedFunc<(u64, u64), ()>>,
    pub(super) on_joint_broken_2d: Option<JointBroken2DFunc>,
    on_signal: Option<SignalFunc>,
    on_timer: Option<TypedFunc<(u64, u32), ()>>,
    on_custom_call: Option<CustomCallFunc>,
    pub(super) on_animation_event: Option<AnimEventFunc>,
    pub(super) on_animation_event_window: Option<AnimEventWindowFunc>,
    pub(super) on_state_enter: Option<StateChangeFunc>,
    pub(super) on_state_exit: Option<StateChangeFunc>,
    pub(super) ui: CachedUiExports,
    pub(super) scene: CachedSceneExports,
    describe_properties: Option<TypedFunc<(i32, i32), i32>>,
    serialize_fields: Option<TypedFunc<(i32, i32), i32>>,
    deserialize_fields: Option<TypedFunc<(i32, i32), ()>>,
    apply_property: Option<TypedFunc<(i32, i32), i32>>,
    read_property: Option<TypedFunc<(i32, i32, i32, i32), i32>>,
}

impl CachedExports {
    fn resolve(instance: &Instance, store: &Store<WasmiStoreState>) -> Self {
        Self {
            on_validate: instance.get_typed_func(store, EXPORT_ON_VALIDATE).ok(),
            on_start: instance.get_typed_func(store, EXPORT_ON_START).ok(),
            on_fixed_update: instance.get_typed_func(store, EXPORT_ON_FIXED_UPDATE).ok(),
            on_update: instance.get_typed_func(store, EXPORT_ON_UPDATE).ok(),
            on_late_update: instance.get_typed_func(store, EXPORT_ON_LATE_UPDATE).ok(),
            on_destroy: instance.get_typed_func(store, EXPORT_ON_DESTROY).ok(),
            on_collision_enter: instance
                .get_typed_func(store, EXPORT_ON_COLLISION_ENTER)
                .ok(),
            on_collision_stay: instance
                .get_typed_func(store, EXPORT_ON_COLLISION_STAY)
                .ok(),
            on_collision_exit: instance
                .get_typed_func(store, EXPORT_ON_COLLISION_EXIT)
                .ok(),
            on_trigger_enter: instance.get_typed_func(store, EXPORT_ON_TRIGGER_ENTER).ok(),
            on_trigger_stay: instance.get_typed_func(store, EXPORT_ON_TRIGGER_STAY).ok(),
            on_trigger_exit: instance.get_typed_func(store, EXPORT_ON_TRIGGER_EXIT).ok(),
            on_joint_broken_2d: instance
                .get_typed_func(store, EXPORT_ON_JOINT_BROKEN_2D)
                .ok(),
            on_signal: instance.get_typed_func(store, EXPORT_ON_SIGNAL).ok(),
            on_timer: instance.get_typed_func(store, EXPORT_ON_TIMER).ok(),
            on_custom_call: instance.get_typed_func(store, EXPORT_ON_CUSTOM_CALL).ok(),
            on_animation_event: instance
                .get_typed_func(store, EXPORT_ON_ANIMATION_EVENT)
                .ok(),
            on_animation_event_window: instance
                .get_typed_func(store, EXPORT_ON_ANIMATION_EVENT_WINDOW)
                .ok(),
            on_state_enter: instance.get_typed_func(store, EXPORT_ON_STATE_ENTER).ok(),
            on_state_exit: instance.get_typed_func(store, EXPORT_ON_STATE_EXIT).ok(),
            ui: CachedUiExports::resolve(instance, store),
            scene: CachedSceneExports::resolve(instance, store),
            describe_properties: instance
                .get_typed_func(store, EXPORT_DESCRIBE_PROPERTIES)
                .ok(),
            serialize_fields: instance.get_typed_func(store, EXPORT_SERIALIZE_FIELDS).ok(),
            deserialize_fields: instance
                .get_typed_func(store, EXPORT_DESERIALIZE_FIELDS)
                .ok(),
            apply_property: instance.get_typed_func(store, EXPORT_APPLY_PROPERTY).ok(),
            read_property: instance.get_typed_func(store, EXPORT_READ_PROPERTY).ok(),
        }
    }
}

/// Self-contained WASM module instance bound to a single entity script attachment.
///
/// Owns an isolated `Store<WasmiStoreState>`, linear memory bounds limiter, cached export handles,
/// and optional guest `FrameContextSlab` target address.
pub struct WasmiInstance {
    script_path: String,
    pub(super) entity_bits: u64,
    debug_names: Arc<WasmDebugNames>,
    store: Store<WasmiStoreState>,
    instance: Instance,
    memory: Option<Memory>,
    frame_ctx_ptr: Option<i32>,
    scratch_ptr: Option<i32>,
    pub(super) exports: CachedExports,
}

impl WasmiInstance {
    /// Instantiates `module` cleanly into a fresh fuel-bounded `Store<WasmiStoreState>`.
    pub fn instantiate(
        engine: &Engine,
        linker: &Linker<WasmiStoreState>,
        module: &Module,
        debug_names: Arc<WasmDebugNames>,
        script_path: String,
        entity_bits: u64,
        limits: WasmSandboxLimits,
    ) -> Result<Self, String> {
        let store_limits = StoreLimitsBuilder::new()
            .memory_size(limits.max_memory_bytes)
            .table_elements(limits.max_table_elements)
            .instances(4)
            .memories(2)
            .tables(4)
            .trap_on_grow_failure(true)
            .build();

        let state = WasmiStoreState {
            limits,
            host: HostStateBuffer::default(),
            store_limits,
            tick_mask: WASM_TICK_ALL,
            memory: None,
        };
        let mut store = Store::new(engine, state);
        store.limiter(|s| &mut s.store_limits);
        store
            .set_fuel(limits.max_fuel_per_call)
            .map_err(|e| format!("Failed to initialize fuel for '{script_path}': {e}"))?;

        let instance = linker
            .instantiate_and_start(&mut store, module)
            .map_err(|e| format_wasmi_trap(&e, &debug_names, &script_path, "<start>").summary)?;

        let memory = instance.get_memory(&store, EXPORT_MEMORY);
        store.data_mut().memory = memory;
        let frame_ctx_ptr = instance
            .get_typed_func::<(), i32>(&store, EXPORT_FRAME_CONTEXT_PTR)
            .ok()
            .and_then(|f| f.call(&mut store, ()).ok())
            .filter(|&ptr| ptr >= 0);

        let scratch_ptr = instance
            .get_typed_func::<(), i32>(&store, EXPORT_HOST_SCRATCH_PTR)
            .ok()
            .and_then(|f| f.call(&mut store, ()).ok())
            .filter(|&ptr| ptr >= 0);

        let exports = CachedExports::resolve(&instance, &store);
        Ok(Self {
            script_path,
            entity_bits,
            debug_names,
            store,
            instance,
            memory,
            frame_ctx_ptr,
            scratch_ptr,
            exports,
        })
    }

    /// Queries exported reflected properties from `ae_describe_properties`, if present.
    pub fn describe_properties(&mut self) -> Vec<ScriptPropertyDescriptor> {
        let Some(func) = self.exports.describe_properties else {
            return Vec::new();
        };
        let Some((ptr, cap)) = self.resolve_scratch_region() else {
            return Vec::new();
        };
        if self
            .store
            .set_fuel(self.store.data().limits.max_fuel_per_call)
            .is_err()
        {
            return Vec::new();
        }
        let Ok(written) = func.call(&mut self.store, (ptr, cap)) else {
            return Vec::new();
        };
        let Some(mem) = self.memory else {
            return Vec::new();
        };
        let Ok(bytes) = read_guest_bytes(
            mem.data(&self.store),
            ptr,
            written,
            self.store.data().limits.max_string_bytes,
        ) else {
            return Vec::new();
        };
        decode_property_descriptors(bytes)
    }

    /// Exports mutable schema fields via `ae_serialize_fields` into [`ScriptStateSnapshot`].
    pub fn export_fields(&mut self, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
        let Some(func) = self.exports.serialize_fields else {
            return ScriptStateSnapshot::new();
        };
        let Some((ptr, cap)) = self.resolve_scratch_region() else {
            return ScriptStateSnapshot::new();
        };
        if self
            .store
            .set_fuel(self.store.data().limits.max_fuel_per_call)
            .is_err()
        {
            return ScriptStateSnapshot::new();
        }
        let Ok(written) = func.call(&mut self.store, (ptr, cap)) else {
            return ScriptStateSnapshot::new();
        };
        if written <= 0 {
            return ScriptStateSnapshot::new();
        }
        let Some(mem) = self.memory else {
            return ScriptStateSnapshot::new();
        };
        let Ok(bytes) = read_guest_bytes(
            mem.data(&self.store),
            ptr,
            written,
            self.store.data().limits.max_string_bytes,
        ) else {
            return ScriptStateSnapshot::new();
        };
        decode_state_snapshot(bytes, symbols).unwrap_or_default()
    }

    /// Restores schema-matched fields via `ae_deserialize_fields` after hot-reload.
    pub fn import_fields(&mut self, snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) {
        let Some(func) = self.exports.deserialize_fields else {
            return;
        };
        let bytes = encode_state_snapshot(snapshot, symbols);
        let Some(ptr) = self.write_to_scratch(&bytes) else {
            return;
        };
        let len = i32::try_from(bytes.len()).unwrap_or(0);
        if self
            .store
            .set_fuel(self.store.data().limits.max_fuel_per_call)
            .is_ok()
        {
            let _ = func.call(&mut self.store, (ptr, len));
        }
    }

    /// Applies Inspector property overrides onto this instance via `ae_apply_property`.
    pub fn apply_overrides(
        &mut self,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        let Some(func) = self.exports.apply_property else {
            return Ok(());
        };
        for (name, val) in overrides {
            let wire = encode_property_assignment(name, val);
            let Some(ptr) = self.write_to_scratch(&wire) else {
                continue;
            };
            let len = i32::try_from(wire.len()).unwrap_or(0);
            self.store
                .set_fuel(self.store.data().limits.max_fuel_per_call)
                .map_err(|e| e.to_string())?;
            func.call(&mut self.store, (ptr, len)).map_err(|e| {
                format_wasmi_trap(
                    &e,
                    &self.debug_names,
                    &self.script_path,
                    EXPORT_APPLY_PROPERTY,
                )
                .summary
            })?;
        }
        Ok(())
    }

    /// Reads a live named property from guest via `ae_read_property`, if exported.
    pub fn read_property(&mut self, prop_name: &str) -> Option<ScriptPropertyValue> {
        let func = self.exports.read_property?;
        let (scratch_ptr, scratch_cap) = self.resolve_scratch_region()?;
        let name_bytes = prop_name.as_bytes();
        let half = (scratch_cap as usize) / 2;
        if name_bytes.len() > half {
            return None;
        }
        let out_ptr = scratch_ptr.checked_add(name_bytes.len() as i32)?;
        let out_cap = scratch_cap.checked_sub(name_bytes.len() as i32)?;
        let mem = self.memory?;
        write_guest_bytes(mem.data_mut(&mut self.store), scratch_ptr, name_bytes).ok()?;
        self.store
            .set_fuel(self.store.data().limits.max_fuel_per_call)
            .ok()?;
        let written = func
            .call(
                &mut self.store,
                (scratch_ptr, name_bytes.len() as i32, out_ptr, out_cap),
            )
            .ok()?;
        if written <= 0 {
            return None;
        }
        let payload = read_guest_bytes(
            mem.data(&self.store),
            out_ptr,
            written,
            self.store.data().limits.max_string_bytes,
        )
        .ok()?;
        decode_property_value(payload)
    }

    /// Returns `true` when `phase` is both exported by the module and enabled in `tick_mask`.
    pub fn wants_lifecycle_phase(&self, phase: ScriptLifecyclePhase) -> bool {
        let mask = self.store.data().tick_mask;
        match phase {
            ScriptLifecyclePhase::Validate => self.exports.on_validate.is_some(),
            ScriptLifecyclePhase::Start => self.exports.on_start.is_some(),
            ScriptLifecyclePhase::FixedUpdate => {
                self.exports.on_fixed_update.is_some() && (mask & WASM_TICK_FIXED_UPDATE) != 0
            }
            ScriptLifecyclePhase::Update => {
                self.exports.on_update.is_some() && (mask & WASM_TICK_UPDATE) != 0
            }
            ScriptLifecyclePhase::LateUpdate => {
                self.exports.on_late_update.is_some() && (mask & WASM_TICK_LATE_UPDATE) != 0
            }
            ScriptLifecyclePhase::Destroy => self.exports.on_destroy.is_some(),
        }
    }

    /// Invokes a standard engine lifecycle callback on this WASM instance.
    pub fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let entry_name = lifecycle_export_name(phase);
        match phase {
            ScriptLifecyclePhase::Validate => {
                if let Some(f) = self.exports.on_validate {
                    self.run_resumable(f, self.entity_bits, ctx, entry_name)?;
                }
            }
            ScriptLifecyclePhase::Start => {
                if let Some(f) = self.exports.on_start {
                    self.run_resumable(f, self.entity_bits, ctx, entry_name)?;
                }
            }
            ScriptLifecyclePhase::FixedUpdate => {
                if let Some(f) = self.exports.on_fixed_update {
                    self.run_resumable(
                        f,
                        (self.entity_bits, ctx.read.delta_time),
                        ctx,
                        entry_name,
                    )?;
                }
            }
            ScriptLifecyclePhase::Update => {
                if let Some(f) = self.exports.on_update {
                    self.run_resumable(
                        f,
                        (self.entity_bits, ctx.read.delta_time),
                        ctx,
                        entry_name,
                    )?;
                }
            }
            ScriptLifecyclePhase::LateUpdate => {
                if let Some(f) = self.exports.on_late_update {
                    self.run_resumable(
                        f,
                        (self.entity_bits, ctx.read.delta_time),
                        ctx,
                        entry_name,
                    )?;
                }
            }
            ScriptLifecyclePhase::Destroy => {
                if let Some(f) = self.exports.on_destroy {
                    self.run_resumable(f, self.entity_bits, ctx, entry_name)?;
                }
            }
        }
        Ok(())
    }

    crate::impl_wasm_physics_2d_hooks!(deref);

    /// Invokes `ae_on_signal` when exported by this WASM module.
    pub fn invoke_signal(
        &mut self,
        signal: &HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if let Some(f) = self.exports.on_signal {
            self.run_resumable(
                f,
                (
                    self.entity_bits,
                    signal.sender_bits,
                    signal.signal_sym.0,
                    signal.payload[0],
                    signal.payload[1],
                    signal.payload[2],
                    signal.payload[3],
                ),
                ctx,
                EXPORT_ON_SIGNAL,
            )?;
        }
        Ok(())
    }

    /// Invokes `ae_on_timer` when exported by this WASM module.
    pub fn invoke_timer(
        &mut self,
        timer_sym: u32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if let Some(f) = self.exports.on_timer {
            self.run_resumable(f, (self.entity_bits, timer_sym), ctx, EXPORT_ON_TIMER)?;
        }
        Ok(())
    }

    /// Invokes custom script call via `ae_on_custom_call` or fallback direct exported function `fn_name() -> ()`.
    pub fn invoke_custom_fn(
        &mut self,
        fn_name: &str,
        payload: &[u8],
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        if let Some(f) = self.exports.on_custom_call {
            let Some((scratch_ptr, scratch_cap)) = self.resolve_scratch_region() else {
                return Err(format!(
                    "Insufficient guest scratch buffer for ae_on_custom_call('{fn_name}')"
                ));
            };
            let fn_bytes = fn_name.as_bytes();
            let total = fn_bytes.len().saturating_add(payload.len());
            if total > scratch_cap as usize {
                return Err(format!(
                    "Custom call '{fn_name}' exceeds guest scratch capacity ({total} > {scratch_cap})"
                ));
            }
            let payload_ptr = scratch_ptr.saturating_add(fn_bytes.len() as i32);
            if let Some(mem) = self.memory {
                let bytes_mut = mem.data_mut(&mut self.store);
                write_guest_bytes(bytes_mut, scratch_ptr, fn_bytes).map_err(str::to_string)?;
                write_guest_bytes(bytes_mut, payload_ptr, payload).map_err(str::to_string)?;
            }
            let _ = self.run_resumable(
                f,
                (
                    self.entity_bits,
                    scratch_ptr,
                    fn_bytes.len() as i32,
                    payload_ptr,
                    payload.len() as i32,
                ),
                ctx,
                EXPORT_ON_CUSTOM_CALL,
            )?;
            return Ok(Vec::new());
        }

        if let Ok(direct_with_entity) = self
            .instance
            .get_typed_func::<u64, ()>(&self.store, fn_name)
        {
            self.run_resumable(direct_with_entity, self.entity_bits, ctx, fn_name)?;
            return Ok(Vec::new());
        }
        if let Ok(direct_void) = self.instance.get_typed_func::<(), ()>(&self.store, fn_name) {
            self.run_resumable(direct_void, (), ctx, fn_name)?;
        }
        Ok(Vec::new())
    }

    pub(super) fn run_resumable<Params, Results>(
        &mut self,
        func: TypedFunc<Params, Results>,
        params: Params,
        ctx: &mut ScriptHostContext<'_>,
        entry_export: &str,
    ) -> Result<Results, String>
    where
        Params: WasmParams,
        Results: WasmResults,
    {
        self.inject_frame_slab(ctx);
        let fuel_limit = self.store.data().limits.max_fuel_per_call;
        self.store
            .set_fuel(fuel_limit)
            .map_err(|e| format!("Failed setting fuel for '{entry_export}': {e}"))?;

        self.store.data_mut().host.swap_from_ctx(ctx);
        let outcome = self.execute_resumable_loop(func, params, ctx, entry_export, fuel_limit);
        self.store.data_mut().host.swap_back_to_ctx(ctx);
        outcome
    }

    fn execute_resumable_loop<Params, Results>(
        &mut self,
        func: TypedFunc<Params, Results>,
        params: Params,
        ctx: &ScriptHostContext<'_>,
        entry_export: &str,
        fuel_limit: u64,
    ) -> Result<Results, String>
    where
        Params: WasmParams,
        Results: WasmResults,
    {
        let mut call_state = match func.call_resumable(&mut self.store, params) {
            Ok(state) => state,
            Err(err) => {
                return Err(format_wasmi_trap(
                    &err,
                    &self.debug_names,
                    &self.script_path,
                    entry_export,
                )
                .summary);
            }
        };

        let mut empty_mem: [u8; 0] = [];
        loop {
            match call_state {
                TypedResumableCall::Finished(result) => return Ok(result),
                TypedResumableCall::OutOfFuel(_) => {
                    return Err(format_out_of_fuel_trap(
                        &self.debug_names,
                        &self.script_path,
                        entry_export,
                        fuel_limit,
                    )
                    .summary);
                }
                TypedResumableCall::HostTrap(trap) => {
                    let Some(&HostQueryYield(query)) =
                        trap.host_error().downcast_ref::<HostQueryYield>()
                    else {
                        return Err(format_wasmi_trap(
                            trap.host_error(),
                            &self.debug_names,
                            &self.script_path,
                            entry_export,
                        )
                        .summary);
                    };

                    let query_result = match self.memory {
                        Some(mem) => {
                            let (bytes, state) = mem.data_and_store_mut(&mut self.store);
                            resolve_world_query(
                                query,
                                bytes,
                                &ctx.read,
                                &mut state.host,
                                &state.limits,
                            )
                        }
                        None => {
                            let state = self.store.data_mut();
                            resolve_world_query(
                                query,
                                &mut empty_mem,
                                &ctx.read,
                                &mut state.host,
                                &state.limits,
                            )
                        }
                    };

                    let resume_vals = host_query_result_to_vals(query_result);
                    call_state = match trap.resume(&mut self.store, resume_vals.as_slice()) {
                        Ok(next) => next,
                        Err(err) => {
                            return Err(format_wasmi_trap(
                                &err,
                                &self.debug_names,
                                &self.script_path,
                                entry_export,
                            )
                            .summary);
                        }
                    };
                }
            }
        }
    }

    fn inject_frame_slab(&mut self, ctx: &ScriptHostContext<'_>) {
        let Some(ptr) = self.frame_ctx_ptr else {
            return;
        };
        let Some(mem) = self.memory else {
            return;
        };
        let slab = populate_frame_slab(&ctx.read, &self.store.data().limits.slab_axes);
        let _ = write_guest_bytes(mem.data_mut(&mut self.store), ptr, frame_slab_bytes(&slab));
    }

    fn resolve_scratch_region(&self) -> Option<(i32, i32)> {
        let mem = self.memory?;
        let total = mem.data(&self.store).len();
        if let Some(ptr) = self.scratch_ptr {
            let start = usize::try_from(ptr).ok()?;
            let avail = total.checked_sub(start)?.min(HOST_SCRATCH_CAPACITY);
            return (avail > 0).then_some((ptr, avail as i32));
        }
        let fallback_start = DEFAULT_SCRATCH_OFFSET as usize;
        if total >= fallback_start + HOST_SCRATCH_CAPACITY {
            return Some((DEFAULT_SCRATCH_OFFSET as i32, HOST_SCRATCH_CAPACITY as i32));
        }
        (total > fallback_start).then_some((
            DEFAULT_SCRATCH_OFFSET as i32,
            (total - fallback_start) as i32,
        ))
    }

    pub(super) fn write_to_scratch(&mut self, data: &[u8]) -> Option<i32> {
        let (ptr, cap) = self.resolve_scratch_region()?;
        if data.len() > cap as usize {
            return None;
        }
        let mem = self.memory?;
        write_guest_bytes(mem.data_mut(&mut self.store), ptr, data).ok()?;
        Some(ptr)
    }
}

enum ResumeVals {
    Zero,
    One([Val; 1]),
}

impl ResumeVals {
    fn as_slice(&self) -> &[Val] {
        match self {
            Self::Zero => &[],
            Self::One(arr) => arr,
        }
    }
}

fn host_query_result_to_vals(res: HostQueryResult) -> ResumeVals {
    match res {
        HostQueryResult::None => ResumeVals::Zero,
        HostQueryResult::I32(v) => ResumeVals::One([Val::I32(v)]),
        HostQueryResult::U32(v) => ResumeVals::One([Val::I32(v as i32)]),
        HostQueryResult::I64(v) => ResumeVals::One([Val::I64(v)]),
        HostQueryResult::U64(v) => ResumeVals::One([Val::I64(v as i64)]),
        HostQueryResult::F32(v) => ResumeVals::One([Val::F32(v.into())]),
        HostQueryResult::F64(v) => ResumeVals::One([Val::F64(v.into())]),
    }
}

crate::define_wasm_ui_exports!(TypedFunc, Instance, Store<WasmiStoreState>, wasmi);
crate::define_wasm_scene_exports!(TypedFunc, Instance, Store<WasmiStoreState>, wasmi);

crate::impl_wasm_animator_hooks!(
    instance: WasmiInstance,
    func_ref: copy,
    entity_bits: |this| this.entity_bits,
    write_scratch: |this, bytes| this.write_to_scratch(bytes),
    get_event: |this| this.exports.on_animation_event,
    get_window: |this| this.exports.on_animation_event_window,
    get_enter: |this| this.exports.on_state_enter,
    get_exit: |this| this.exports.on_state_exit,
    get_joint_broken_2d: |this| this.exports.on_joint_broken_2d,
    run_resumable: |this, func, params, ctx, export| this.run_resumable(func, params, ctx, export)
);

crate::impl_wasm_ui_hooks!(
    instance: WasmiInstance,
    func_ref: copy,
    entity_bits: |this| this.entity_bits,
    write_scratch: |this, bytes| this.write_to_scratch(bytes),
    ui_exports: |this| this.exports.ui,
    run_resumable: |this, func, params, ctx, export| this.run_resumable(func, params, ctx, export)
);

crate::impl_wasm_scene_hooks!(
    instance: WasmiInstance,
    func_ref: copy,
    entity_bits: |this| this.entity_bits,
    write_scratch: |this, bytes| this.write_to_scratch(bytes),
    scene_exports: |this| this.exports.scene,
    run_resumable: |this, func, params, ctx, export| this.run_resumable(func, params, ctx, export)
);
