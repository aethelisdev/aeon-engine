// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated per-entity Wasmtime `Store` + `Instance` execution wrapper, `FrameContextSlab`
//! single-copy sync, cached `TypedFunc` dispatch, and fiber query poll loop.

use super::linker::WasmtimeQueryExchange;
use super::trap_trace::format_wasmtime_trap;
use crate::abi_contract::{
    DEFAULT_SCRATCH_OFFSET, EXPORT_APPLY_PROPERTY, EXPORT_DESCRIBE_PROPERTIES,
    EXPORT_DESERIALIZE_FIELDS, EXPORT_FRAME_CONTEXT_PTR, EXPORT_HOST_SCRATCH_PTR, EXPORT_MEMORY,
    EXPORT_ON_ANIMATION_EVENT, EXPORT_ON_ANIMATION_EVENT_WINDOW, EXPORT_ON_COLLISION_ENTER,
    EXPORT_ON_COLLISION_EXIT, EXPORT_ON_CUSTOM_CALL, EXPORT_ON_DESTROY, EXPORT_ON_FIXED_UPDATE,
    EXPORT_ON_LATE_UPDATE, EXPORT_ON_SIGNAL, EXPORT_ON_START, EXPORT_ON_STATE_ENTER,
    EXPORT_ON_STATE_EXIT, EXPORT_ON_TIMER, EXPORT_ON_TRIGGER_ENTER, EXPORT_ON_TRIGGER_EXIT,
    EXPORT_ON_UPDATE, EXPORT_ON_VALIDATE, EXPORT_READ_PROPERTY, EXPORT_SERIALIZE_FIELDS,
    HOST_SCRATCH_CAPACITY, decode_property_descriptors, decode_property_value,
    decode_state_snapshot, encode_property_assignment, encode_state_snapshot,
    lifecycle_export_name, read_guest_bytes, write_guest_bytes,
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
    HostSignal, ScriptHostContext, ScriptLifecyclePhase, ScriptPropertyDescriptor, ScriptReadView,
    ScriptStateSnapshot, SymbolInterner,
};
use core::future::Future;
use core::pin::pin;
use core::task::{Context, Poll, Waker};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use wasmtime::{
    Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
    WasmParams, WasmResults,
};

/// Host-data struct stored inside each isolated `wasmtime::Store<WasmtimeStoreState>`.
pub struct WasmtimeStoreState {
    /// Active sandbox security and memory quotas.
    pub limits: WasmSandboxLimits,
    /// Host command/log/symbol buffers swapped in and out per invocation.
    pub host: HostStateBuffer,
    /// Wasmtime linear memory and table growth limiter.
    pub store_limits: StoreLimits,
    /// Shared query staging mailbox coordinating async fiber queries with synchronous resolution.
    pub exchange: Arc<Mutex<WasmtimeQueryExchange>>,
    /// Per-instance bitmask controlling `Update`/`FixedUpdate`/`LateUpdate` dispatch.
    pub tick_mask: u8,
}

type CollisionEnterFunc = TypedFunc<(u64, u64, f32, f32, f32, f32), ()>;
type SignalFunc = TypedFunc<(u64, u64, u32, f32, f32, f32, f32), ()>;
type CustomCallFunc = TypedFunc<(u64, i32, i32, i32, i32), i32>;
type AnimEventFunc = TypedFunc<(u64, u32, i32, i32, f32, i32), ()>;
type AnimEventWindowFunc = TypedFunc<(u64, u32, u32, i32, i32, f32, i32), ()>;
type StateChangeFunc = TypedFunc<(u64, u32, u32, i32, i32), ()>;

pub(super) struct CachedWasmtimeExports {
    on_validate: Option<TypedFunc<u64, ()>>,
    on_start: Option<TypedFunc<u64, ()>>,
    on_fixed_update: Option<TypedFunc<(u64, f32), ()>>,
    on_update: Option<TypedFunc<(u64, f32), ()>>,
    on_late_update: Option<TypedFunc<(u64, f32), ()>>,
    on_destroy: Option<TypedFunc<u64, ()>>,
    on_collision_enter: Option<CollisionEnterFunc>,
    on_collision_exit: Option<TypedFunc<(u64, u64), ()>>,
    on_trigger_enter: Option<TypedFunc<(u64, u64), ()>>,
    on_trigger_exit: Option<TypedFunc<(u64, u64), ()>>,
    on_signal: Option<SignalFunc>,
    on_timer: Option<TypedFunc<(u64, u32), ()>>,
    on_custom_call: Option<CustomCallFunc>,
    pub(super) on_animation_event: Option<AnimEventFunc>,
    pub(super) on_animation_event_window: Option<AnimEventWindowFunc>,
    pub(super) on_state_enter: Option<StateChangeFunc>,
    pub(super) on_state_exit: Option<StateChangeFunc>,
    describe_properties: Option<TypedFunc<(i32, i32), i32>>,
    serialize_fields: Option<TypedFunc<(i32, i32), i32>>,
    deserialize_fields: Option<TypedFunc<(i32, i32), ()>>,
    apply_property: Option<TypedFunc<(i32, i32), i32>>,
    read_property: Option<TypedFunc<(i32, i32, i32, i32), i32>>,
}

impl CachedWasmtimeExports {
    fn resolve(instance: &Instance, store: &mut Store<WasmtimeStoreState>) -> Self {
        Self {
            on_validate: instance
                .get_typed_func(&mut *store, EXPORT_ON_VALIDATE)
                .ok(),
            on_start: instance.get_typed_func(&mut *store, EXPORT_ON_START).ok(),
            on_fixed_update: instance
                .get_typed_func(&mut *store, EXPORT_ON_FIXED_UPDATE)
                .ok(),
            on_update: instance.get_typed_func(&mut *store, EXPORT_ON_UPDATE).ok(),
            on_late_update: instance
                .get_typed_func(&mut *store, EXPORT_ON_LATE_UPDATE)
                .ok(),
            on_destroy: instance.get_typed_func(&mut *store, EXPORT_ON_DESTROY).ok(),
            on_collision_enter: instance
                .get_typed_func(&mut *store, EXPORT_ON_COLLISION_ENTER)
                .ok(),
            on_collision_exit: instance
                .get_typed_func(&mut *store, EXPORT_ON_COLLISION_EXIT)
                .ok(),
            on_trigger_enter: instance
                .get_typed_func(&mut *store, EXPORT_ON_TRIGGER_ENTER)
                .ok(),
            on_trigger_exit: instance
                .get_typed_func(&mut *store, EXPORT_ON_TRIGGER_EXIT)
                .ok(),
            on_signal: instance.get_typed_func(&mut *store, EXPORT_ON_SIGNAL).ok(),
            on_timer: instance.get_typed_func(&mut *store, EXPORT_ON_TIMER).ok(),
            on_custom_call: instance
                .get_typed_func(&mut *store, EXPORT_ON_CUSTOM_CALL)
                .ok(),
            on_animation_event: instance
                .get_typed_func(&mut *store, EXPORT_ON_ANIMATION_EVENT)
                .ok(),
            on_animation_event_window: instance
                .get_typed_func(&mut *store, EXPORT_ON_ANIMATION_EVENT_WINDOW)
                .ok(),
            on_state_enter: instance
                .get_typed_func(&mut *store, EXPORT_ON_STATE_ENTER)
                .ok(),
            on_state_exit: instance
                .get_typed_func(&mut *store, EXPORT_ON_STATE_EXIT)
                .ok(),
            describe_properties: instance
                .get_typed_func(&mut *store, EXPORT_DESCRIBE_PROPERTIES)
                .ok(),
            serialize_fields: instance
                .get_typed_func(&mut *store, EXPORT_SERIALIZE_FIELDS)
                .ok(),
            deserialize_fields: instance
                .get_typed_func(&mut *store, EXPORT_DESERIALIZE_FIELDS)
                .ok(),
            apply_property: instance
                .get_typed_func(&mut *store, EXPORT_APPLY_PROPERTY)
                .ok(),
            read_property: instance
                .get_typed_func(&mut *store, EXPORT_READ_PROPERTY)
                .ok(),
        }
    }
}

pub(super) struct WasmtimeRunner {
    script_path: String,
    pub(super) entity_bits: u64,
    debug_names: Arc<WasmDebugNames>,
    store: Store<WasmtimeStoreState>,
    instance: Instance,
    memory: Option<Memory>,
    frame_ctx_ptr: Option<i32>,
    scratch_ptr: Option<i32>,
    exchange: Arc<Mutex<WasmtimeQueryExchange>>,
}

/// Self-contained Cranelift WASM module instance bound to a single entity script attachment.
///
/// Owns an isolated `Store<WasmtimeStoreState>`, linear memory bounds limiter, cached export handles,
/// optional guest `FrameContextSlab` pointer, and reusable fiber query staging buffer.
pub struct WasmtimeInstance {
    pub(super) runner: WasmtimeRunner,
    pub(super) exports: CachedWasmtimeExports,
}

impl WasmtimeInstance {
    /// Instantiates `module` cleanly into a fresh fuel- and memory-bounded `Store<WasmtimeStoreState>`.
    pub fn instantiate(
        engine: &Engine,
        linker: &Linker<WasmtimeStoreState>,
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

        let exchange = Arc::new(Mutex::new(WasmtimeQueryExchange::default()));
        let state = WasmtimeStoreState {
            limits,
            host: HostStateBuffer::default(),
            store_limits,
            exchange: Arc::clone(&exchange),
            tick_mask: WASM_TICK_ALL,
        };
        let mut store = Store::new(engine, state);
        store.limiter(|s| &mut s.store_limits);
        store
            .set_fuel(limits.max_fuel_per_call)
            .map_err(|e| format!("Failed to initialize fuel for '{script_path}': {e}"))?;

        let instance = poll_future_with_exchange(
            linker.instantiate_async(&mut store, module),
            &exchange,
            None,
        )
        .map_err(|e| format_wasmtime_trap(&e, &debug_names, &script_path, "<start>").summary)?;

        let memory = instance.get_memory(&mut store, EXPORT_MEMORY);
        let frame_ctx_ptr =
            resolve_exported_i32(&instance, &mut store, &exchange, EXPORT_FRAME_CONTEXT_PTR);
        let scratch_ptr =
            resolve_exported_i32(&instance, &mut store, &exchange, EXPORT_HOST_SCRATCH_PTR);
        let exports = CachedWasmtimeExports::resolve(&instance, &mut store);

        Ok(Self {
            runner: WasmtimeRunner {
                script_path,
                entity_bits,
                debug_names,
                store,
                instance,
                memory,
                frame_ctx_ptr,
                scratch_ptr,
                exchange,
            },
            exports,
        })
    }

    /// Queries exported reflected properties from `ae_describe_properties`, if present.
    pub fn describe_properties(&mut self) -> Vec<ScriptPropertyDescriptor> {
        let Some(func) = self.exports.describe_properties.as_ref() else {
            return Vec::new();
        };
        let Some((ptr, cap)) = self.runner.resolve_scratch_region() else {
            return Vec::new();
        };
        let Ok(written) = self.runner.call_without_ctx(func, (ptr, cap)) else {
            return Vec::new();
        };
        let Some(mem) = self.runner.memory else {
            return Vec::new();
        };
        let Ok(bytes) = read_guest_bytes(
            mem.data(&self.runner.store),
            ptr,
            written,
            self.runner.store.data().limits.max_string_bytes,
        ) else {
            return Vec::new();
        };
        decode_property_descriptors(bytes)
    }

    /// Exports mutable schema fields via `ae_serialize_fields` into [`ScriptStateSnapshot`].
    pub fn export_fields(&mut self, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
        let Some(func) = self.exports.serialize_fields.as_ref() else {
            return ScriptStateSnapshot::new();
        };
        let Some((ptr, cap)) = self.runner.resolve_scratch_region() else {
            return ScriptStateSnapshot::new();
        };
        let Ok(written) = self.runner.call_without_ctx(func, (ptr, cap)) else {
            return ScriptStateSnapshot::new();
        };
        if written <= 0 {
            return ScriptStateSnapshot::new();
        }
        let Some(mem) = self.runner.memory else {
            return ScriptStateSnapshot::new();
        };
        let Ok(bytes) = read_guest_bytes(
            mem.data(&self.runner.store),
            ptr,
            written,
            self.runner.store.data().limits.max_string_bytes,
        ) else {
            return ScriptStateSnapshot::new();
        };
        decode_state_snapshot(bytes, symbols).unwrap_or_default()
    }

    /// Restores schema-matched fields via `ae_deserialize_fields` after hot-reload.
    pub fn import_fields(&mut self, snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) {
        let Some(func) = self.exports.deserialize_fields.as_ref() else {
            return;
        };
        let bytes = encode_state_snapshot(snapshot, symbols);
        let Some(ptr) = self.runner.write_to_scratch(&bytes) else {
            return;
        };
        let len = i32::try_from(bytes.len()).unwrap_or(0);
        let _ = self.runner.call_without_ctx(func, (ptr, len));
    }

    /// Applies Inspector property overrides onto this instance via `ae_apply_property`.
    pub fn apply_overrides(
        &mut self,
        overrides: &BTreeMap<String, ScriptPropertyValue>,
    ) -> Result<(), String> {
        let Some(func) = self.exports.apply_property.as_ref() else {
            return Ok(());
        };
        for (name, val) in overrides {
            let wire = encode_property_assignment(name, val);
            let Some(ptr) = self.runner.write_to_scratch(&wire) else {
                continue;
            };
            let len = i32::try_from(wire.len()).unwrap_or(0);
            self.runner
                .call_without_ctx(func, (ptr, len))
                .map_err(|e| {
                    format_wasmtime_trap(
                        &e,
                        &self.runner.debug_names,
                        &self.runner.script_path,
                        EXPORT_APPLY_PROPERTY,
                    )
                    .summary
                })?;
        }
        Ok(())
    }

    /// Reads a live named property from guest via `ae_read_property`, if exported.
    pub fn read_property(&mut self, prop_name: &str) -> Option<ScriptPropertyValue> {
        let func = self.exports.read_property.as_ref()?;
        let (scratch_ptr, scratch_cap) = self.runner.resolve_scratch_region()?;
        let name_bytes = prop_name.as_bytes();
        let half = (scratch_cap as usize) / 2;
        if name_bytes.len() > half {
            return None;
        }
        let out_ptr = scratch_ptr.checked_add(name_bytes.len() as i32)?;
        let out_cap = scratch_cap.checked_sub(name_bytes.len() as i32)?;
        let mem = self.runner.memory?;
        write_guest_bytes(
            mem.data_mut(&mut self.runner.store),
            scratch_ptr,
            name_bytes,
        )
        .ok()?;
        let written = self
            .runner
            .call_without_ctx(
                func,
                (scratch_ptr, name_bytes.len() as i32, out_ptr, out_cap),
            )
            .ok()?;
        if written <= 0 {
            return None;
        }
        let payload = read_guest_bytes(
            mem.data(&self.runner.store),
            out_ptr,
            written,
            self.runner.store.data().limits.max_string_bytes,
        )
        .ok()?;
        decode_property_value(payload)
    }

    /// Returns `true` when `phase` is both exported by the module and enabled in `tick_mask`.
    pub fn wants_lifecycle_phase(&self, phase: ScriptLifecyclePhase) -> bool {
        let mask = self.runner.store.data().tick_mask;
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
        let entity_bits = self.runner.entity_bits;
        match phase {
            ScriptLifecyclePhase::Validate => {
                if let Some(f) = self.exports.on_validate.as_ref() {
                    self.runner.run_resumable(f, entity_bits, ctx, entry_name)?;
                }
            }
            ScriptLifecyclePhase::Start => {
                if let Some(f) = self.exports.on_start.as_ref() {
                    self.runner.run_resumable(f, entity_bits, ctx, entry_name)?;
                }
            }
            ScriptLifecyclePhase::FixedUpdate => {
                if let Some(f) = self.exports.on_fixed_update.as_ref() {
                    self.runner.run_resumable(
                        f,
                        (entity_bits, ctx.read.delta_time),
                        ctx,
                        entry_name,
                    )?;
                }
            }
            ScriptLifecyclePhase::Update => {
                if let Some(f) = self.exports.on_update.as_ref() {
                    self.runner.run_resumable(
                        f,
                        (entity_bits, ctx.read.delta_time),
                        ctx,
                        entry_name,
                    )?;
                }
            }
            ScriptLifecyclePhase::LateUpdate => {
                if let Some(f) = self.exports.on_late_update.as_ref() {
                    self.runner.run_resumable(
                        f,
                        (entity_bits, ctx.read.delta_time),
                        ctx,
                        entry_name,
                    )?;
                }
            }
            ScriptLifecyclePhase::Destroy => {
                if let Some(f) = self.exports.on_destroy.as_ref() {
                    self.runner.run_resumable(f, entity_bits, ctx, entry_name)?;
                }
            }
        }
        Ok(())
    }

    /// Invokes physical collision enter/exit callback when exported by this WASM module.
    pub fn invoke_collision(
        &mut self,
        other_bits: u64,
        normal: [f32; 3],
        impulse: f32,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let entity_bits = self.runner.entity_bits;
        if is_enter {
            if let Some(f) = self.exports.on_collision_enter.as_ref() {
                self.runner.run_resumable(
                    f,
                    (
                        entity_bits,
                        other_bits,
                        normal[0],
                        normal[1],
                        normal[2],
                        impulse,
                    ),
                    ctx,
                    EXPORT_ON_COLLISION_ENTER,
                )?;
            }
        } else if let Some(f) = self.exports.on_collision_exit.as_ref() {
            self.runner.run_resumable(
                f,
                (entity_bits, other_bits),
                ctx,
                EXPORT_ON_COLLISION_EXIT,
            )?;
        }
        Ok(())
    }

    /// Invokes trigger enter/exit callback when exported by this WASM module.
    pub fn invoke_trigger(
        &mut self,
        other_bits: u64,
        is_enter: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let entity_bits = self.runner.entity_bits;
        if is_enter {
            if let Some(f) = self.exports.on_trigger_enter.as_ref() {
                self.runner.run_resumable(
                    f,
                    (entity_bits, other_bits),
                    ctx,
                    EXPORT_ON_TRIGGER_ENTER,
                )?;
            }
        } else if let Some(f) = self.exports.on_trigger_exit.as_ref() {
            self.runner
                .run_resumable(f, (entity_bits, other_bits), ctx, EXPORT_ON_TRIGGER_EXIT)?;
        }
        Ok(())
    }

    /// Invokes `ae_on_signal` when exported by this WASM module.
    pub fn invoke_signal(
        &mut self,
        signal: &HostSignal,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let entity_bits = self.runner.entity_bits;
        if let Some(f) = self.exports.on_signal.as_ref() {
            self.runner.run_resumable(
                f,
                (
                    entity_bits,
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
        let entity_bits = self.runner.entity_bits;
        if let Some(f) = self.exports.on_timer.as_ref() {
            self.runner
                .run_resumable(f, (entity_bits, timer_sym), ctx, EXPORT_ON_TIMER)?;
        }
        Ok(())
    }

    /// Invokes custom script call via `ae_on_custom_call` or fallback direct exported function `fn_name`.
    pub fn invoke_custom_fn(
        &mut self,
        fn_name: &str,
        payload: &[u8],
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<Vec<u8>, String> {
        let entity_bits = self.runner.entity_bits;
        if let Some(f) = self.exports.on_custom_call.as_ref() {
            let Some((scratch_ptr, scratch_cap)) = self.runner.resolve_scratch_region() else {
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
            if let Some(mem) = self.runner.memory {
                let bytes_mut = mem.data_mut(&mut self.runner.store);
                write_guest_bytes(bytes_mut, scratch_ptr, fn_bytes).map_err(str::to_string)?;
                write_guest_bytes(bytes_mut, payload_ptr, payload).map_err(str::to_string)?;
            }
            let _ = self.runner.run_resumable(
                f,
                (
                    entity_bits,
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
            .runner
            .instance
            .get_typed_func::<u64, ()>(&mut self.runner.store, fn_name)
        {
            self.runner
                .run_resumable(&direct_with_entity, entity_bits, ctx, fn_name)?;
            return Ok(Vec::new());
        }
        if let Ok(direct_void) = self
            .runner
            .instance
            .get_typed_func::<(), ()>(&mut self.runner.store, fn_name)
        {
            self.runner.run_resumable(&direct_void, (), ctx, fn_name)?;
        }
        Ok(Vec::new())
    }
}

impl WasmtimeRunner {
    fn call_without_ctx<Params, Results>(
        &mut self,
        func: &TypedFunc<Params, Results>,
        params: Params,
    ) -> Result<Results, wasmtime::Error>
    where
        Params: WasmParams + Sync,
        Results: WasmResults + Sync,
    {
        let fuel_limit = self.store.data().limits.max_fuel_per_call;
        self.store.set_fuel(fuel_limit)?;
        poll_future_with_exchange(
            func.call_async(&mut self.store, params),
            &self.exchange,
            None,
        )
    }

    pub(super) fn run_resumable<Params, Results>(
        &mut self,
        func: &TypedFunc<Params, Results>,
        params: Params,
        ctx: &mut ScriptHostContext<'_>,
        entry_export: &str,
    ) -> Result<Results, String>
    where
        Params: WasmParams + Sync,
        Results: WasmResults + Sync,
    {
        self.inject_frame_slab(ctx);
        let limits = self.store.data().limits;
        self.store
            .set_fuel(limits.max_fuel_per_call)
            .map_err(|e| format!("Failed setting fuel for '{entry_export}': {e}"))?;

        self.store.data_mut().host.swap_from_ctx(ctx);
        let outcome = poll_future_with_exchange(
            func.call_async(&mut self.store, params),
            &self.exchange,
            Some((&ctx.read, &limits)),
        );
        self.store.data_mut().host.swap_back_to_ctx(ctx);

        outcome.map_err(|err| {
            format_wasmtime_trap(&err, &self.debug_names, &self.script_path, entry_export).summary
        })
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

fn resolve_exported_i32(
    instance: &Instance,
    store: &mut Store<WasmtimeStoreState>,
    exchange: &Arc<Mutex<WasmtimeQueryExchange>>,
    export_name: &str,
) -> Option<i32> {
    let func = instance
        .get_typed_func::<(), i32>(&mut *store, export_name)
        .ok()?;
    poll_future_with_exchange(func.call_async(store, ()), exchange, None)
        .ok()
        .filter(|&ptr| ptr >= 0)
}

fn poll_future_with_exchange<F: Future>(
    future: F,
    exchange: &Arc<Mutex<WasmtimeQueryExchange>>,
    query_ctx: Option<(&ScriptReadView<'_>, &WasmSandboxLimits)>,
) -> F::Output {
    let mut pinned = pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(output) => return output,
            Poll::Pending => {
                let mut ex = exchange.lock().unwrap_or_else(|e| e.into_inner());
                let Some(query) = ex.pending_query.take() else {
                    continue;
                };
                let res = match query_ctx {
                    Some((read_ctx, limits)) => {
                        let WasmtimeQueryExchange {
                            staged_bytes, host, ..
                        } = &mut *ex;
                        resolve_world_query(query, staged_bytes, read_ctx, host, limits)
                    }
                    None => HostQueryResult::I32(-1),
                };
                ex.result = res;
            }
        }
    }
}

crate::impl_wasm_animator_hooks!(
    instance: WasmtimeInstance,
    func_ref: clone,
    entity_bits: |this| this.runner.entity_bits,
    write_scratch: |this, bytes| this.runner.write_to_scratch(bytes),
    get_event: |this| this.exports.on_animation_event.clone(),
    get_window: |this| this.exports.on_animation_event_window.clone(),
    get_enter: |this| this.exports.on_state_enter.clone(),
    get_exit: |this| this.exports.on_state_exit.clone(),
    run_resumable: |this, func, params, ctx, export| {
        this.runner.run_resumable(&func, params, ctx, export)
    }
);
