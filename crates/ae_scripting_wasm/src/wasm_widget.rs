// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sandboxed composable WebAssembly widget host ([`WasmWidgetHost`]) supporting live atomic
//! hot-reload with schema-versioned state preservation.
//!
//! Restricts dynamic guest widgets strictly to declarative [`UiTemplatePatch`] primitive
//! composition plus `on_event`, `save_state`, and `restore_state` hooks — zero arbitrary draw
//! or measure FFI callbacks are exposed.

use crate::abi_contract::{
    DEFAULT_SCRATCH_OFFSET, EXPORT_HOST_SCRATCH_PTR, EXPORT_MEMORY, HOST_SCRATCH_CAPACITY,
    read_guest_bytes, write_guest_bytes,
};
use crate::types::WasmSandboxLimits;
use ae_ui_core::reflection::UiWidgetStateEnvelope;
use ae_ui_core::template_patch::{UiTemplatePatch, UiTemplatePatchError};
use std::fmt;
use wasmi::{
    Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder, TypedFunc,
};

/// Guest export returning a JSON-encoded [`UiTemplatePatch`] (`(out_ptr: i32, out_cap: i32) -> i32`).
pub const EXPORT_UI_WIDGET_RENDER_PATCH: &str = "ae_ui_widget_render_patch";
/// Guest export handling an interaction event and emitting an updated [`UiTemplatePatch`]
/// (`(event_code: u32, payload_ptr: i32, payload_len: i32, out_ptr: i32, out_cap: i32) -> i32`).
pub const EXPORT_UI_WIDGET_ON_EVENT: &str = "ae_ui_widget_on_event";
/// Guest export serializing schema-versioned [`UiWidgetStateEnvelope`] JSON
/// (`(out_ptr: i32, out_cap: i32) -> i32`).
pub const EXPORT_UI_WIDGET_SAVE_STATE: &str = "ae_ui_widget_save_state";
/// Guest export restoring a schema-versioned [`UiWidgetStateEnvelope`] JSON payload
/// (`(in_ptr: i32, in_len: i32) -> i32`, returning `0` on success).
pub const EXPORT_UI_WIDGET_RESTORE_STATE: &str = "ae_ui_widget_restore_state";

/// Errors produced while loading, dispatching, validating, or hot-reloading a [`WasmWidgetHost`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WasmWidgetError {
    /// WebAssembly module compilation, instantiation, or trap error.
    WasmRuntime(String),
    /// Required composition export or linear memory was missing from the module.
    MissingExport(&'static str),
    /// Guest buffer access went out of linear memory bounds or overflowed scratch capacity.
    GuestMemory(&'static str),
    /// Guest returned invalid UTF-8 bytes.
    InvalidUtf8(String),
    /// Guest returned a negative status code from a state/patch export.
    GuestRejected {
        /// Export name returning the failure code.
        export: &'static str,
        /// Signed status code returned by guest code.
        code: i32,
    },
    /// Returned [`UiTemplatePatch`] failed schema or primitive allow-list validation.
    InvalidPatch(UiTemplatePatchError),
    /// Saved or restored [`UiWidgetStateEnvelope`] JSON decoding failed.
    InvalidStateJson(String),
    /// Saved state schema version did not match the replacement module's restored schema.
    SchemaVersionMismatch {
        /// Schema version carried by the saved state snapshot.
        saved: u32,
        /// Schema version accepted/reported by the replacement module.
        module: u32,
    },
}

impl fmt::Display for WasmWidgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WasmRuntime(msg) => write!(f, "WASM widget runtime error: {msg}"),
            Self::MissingExport(name) => write!(f, "WASM widget missing required export '{name}'"),
            Self::GuestMemory(msg) => write!(f, "WASM widget memory error: {msg}"),
            Self::InvalidUtf8(msg) => write!(f, "WASM widget invalid UTF-8: {msg}"),
            Self::GuestRejected { export, code } => {
                write!(
                    f,
                    "WASM widget export '{export}' rejected call with code {code}"
                )
            }
            Self::InvalidPatch(err) => write!(f, "WASM widget invalid patch: {err}"),
            Self::InvalidStateJson(msg) => write!(f, "WASM widget invalid state JSON: {msg}"),
            Self::SchemaVersionMismatch { saved, module } => {
                write!(
                    f,
                    "WASM widget schema version mismatch (saved {saved}, module {module})"
                )
            }
        }
    }
}

impl std::error::Error for WasmWidgetError {}

struct WidgetInstance {
    store: Store<StoreLimits>,
    memory: Memory,
    scratch_ptr: i32,
    render_patch_fn: TypedFunc<(i32, i32), i32>,
    on_event_fn: TypedFunc<(u32, i32, i32, i32, i32), i32>,
    save_state_fn: TypedFunc<(i32, i32), i32>,
    restore_state_fn: TypedFunc<(i32, i32), i32>,
}

impl WidgetInstance {
    fn instantiate(
        engine: &Engine,
        wasm_bytes: &[u8],
        limits: &WasmSandboxLimits,
    ) -> Result<Self, WasmWidgetError> {
        let module = Module::new(engine, wasm_bytes)
            .map_err(|e| WasmWidgetError::WasmRuntime(e.to_string()))?;
        let store_limits = StoreLimitsBuilder::new()
            .memory_size(limits.max_memory_bytes)
            .table_elements(limits.max_table_elements)
            .build();
        let mut store = Store::new(engine, store_limits);
        store.limiter(|lim| lim);
        store
            .set_fuel(limits.max_fuel_per_call)
            .map_err(|e| WasmWidgetError::WasmRuntime(e.to_string()))?;

        // Zero host draw/measure imports are registered on this linker.
        let linker = Linker::new(engine);
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| WasmWidgetError::WasmRuntime(e.to_string()))?;

        let memory = instance
            .get_memory(&store, EXPORT_MEMORY)
            .ok_or(WasmWidgetError::MissingExport(EXPORT_MEMORY))?;
        let scratch_ptr = instance
            .get_typed_func::<(), i32>(&store, EXPORT_HOST_SCRATCH_PTR)
            .ok()
            .and_then(|f| f.call(&mut store, ()).ok())
            .unwrap_or(DEFAULT_SCRATCH_OFFSET as i32);

        let render_patch_fn = instance
            .get_typed_func(&store, EXPORT_UI_WIDGET_RENDER_PATCH)
            .map_err(|_| WasmWidgetError::MissingExport(EXPORT_UI_WIDGET_RENDER_PATCH))?;
        let on_event_fn = instance
            .get_typed_func(&store, EXPORT_UI_WIDGET_ON_EVENT)
            .map_err(|_| WasmWidgetError::MissingExport(EXPORT_UI_WIDGET_ON_EVENT))?;
        let save_state_fn = instance
            .get_typed_func(&store, EXPORT_UI_WIDGET_SAVE_STATE)
            .map_err(|_| WasmWidgetError::MissingExport(EXPORT_UI_WIDGET_SAVE_STATE))?;
        let restore_state_fn = instance
            .get_typed_func(&store, EXPORT_UI_WIDGET_RESTORE_STATE)
            .map_err(|_| WasmWidgetError::MissingExport(EXPORT_UI_WIDGET_RESTORE_STATE))?;

        Ok(Self {
            store,
            memory,
            scratch_ptr,
            render_patch_fn,
            on_event_fn,
            save_state_fn,
            restore_state_fn,
        })
    }

    fn refuel(&mut self, fuel: u64) -> Result<(), WasmWidgetError> {
        self.store
            .set_fuel(fuel)
            .map_err(|e| WasmWidgetError::WasmRuntime(e.to_string()))
    }

    fn read_utf8(&self, ptr: i32, len: i32) -> Result<String, WasmWidgetError> {
        let bytes = read_guest_bytes(
            self.memory.data(&self.store),
            ptr,
            len,
            HOST_SCRATCH_CAPACITY,
        )
        .map_err(WasmWidgetError::GuestMemory)?;
        std::str::from_utf8(bytes)
            .map(str::to_owned)
            .map_err(|e| WasmWidgetError::InvalidUtf8(e.to_string()))
    }

    fn write_bytes(&mut self, ptr: i32, bytes: &[u8]) -> Result<(), WasmWidgetError> {
        if bytes.len() > HOST_SCRATCH_CAPACITY {
            return Err(WasmWidgetError::GuestMemory(
                "payload exceeds scratch capacity",
            ));
        }
        write_guest_bytes(self.memory.data_mut(&mut self.store), ptr, bytes)
            .map_err(WasmWidgetError::GuestMemory)
    }

    fn call_render_patch(
        &mut self,
        fuel: u64,
        allowed_primitives: &[&str],
    ) -> Result<UiTemplatePatch, WasmWidgetError> {
        self.refuel(fuel)?;
        let out_ptr = self.scratch_ptr;
        let len = self
            .render_patch_fn
            .call(&mut self.store, (out_ptr, HOST_SCRATCH_CAPACITY as i32))
            .map_err(|e| WasmWidgetError::WasmRuntime(e.to_string()))?;
        if len < 0 {
            return Err(WasmWidgetError::GuestRejected {
                export: EXPORT_UI_WIDGET_RENDER_PATCH,
                code: len,
            });
        }
        let json = self.read_utf8(out_ptr, len)?;
        UiTemplatePatch::from_json_checked(&json, allowed_primitives)
            .map_err(WasmWidgetError::InvalidPatch)
    }

    fn call_on_event(
        &mut self,
        fuel: u64,
        event_code: u32,
        payload: &str,
        allowed_primitives: &[&str],
    ) -> Result<UiTemplatePatch, WasmWidgetError> {
        let payload_bytes = payload.as_bytes();
        let half = HOST_SCRATCH_CAPACITY / 2;
        if payload_bytes.len() > half {
            return Err(WasmWidgetError::GuestMemory(
                "event payload exceeds half scratch buffer",
            ));
        }
        let in_ptr = self.scratch_ptr;
        let out_ptr = self
            .scratch_ptr
            .checked_add(half as i32)
            .ok_or(WasmWidgetError::GuestMemory("scratch pointer overflow"))?;
        self.write_bytes(in_ptr, payload_bytes)?;
        self.refuel(fuel)?;
        let len = self
            .on_event_fn
            .call(
                &mut self.store,
                (
                    event_code,
                    in_ptr,
                    payload_bytes.len() as i32,
                    out_ptr,
                    half as i32,
                ),
            )
            .map_err(|e| WasmWidgetError::WasmRuntime(e.to_string()))?;
        if len < 0 {
            return Err(WasmWidgetError::GuestRejected {
                export: EXPORT_UI_WIDGET_ON_EVENT,
                code: len,
            });
        }
        let json = self.read_utf8(out_ptr, len)?;
        UiTemplatePatch::from_json_checked(&json, allowed_primitives)
            .map_err(WasmWidgetError::InvalidPatch)
    }

    fn call_save_state(&mut self, fuel: u64) -> Result<UiWidgetStateEnvelope, WasmWidgetError> {
        self.refuel(fuel)?;
        let out_ptr = self.scratch_ptr;
        let len = self
            .save_state_fn
            .call(&mut self.store, (out_ptr, HOST_SCRATCH_CAPACITY as i32))
            .map_err(|e| WasmWidgetError::WasmRuntime(e.to_string()))?;
        if len < 0 {
            return Err(WasmWidgetError::GuestRejected {
                export: EXPORT_UI_WIDGET_SAVE_STATE,
                code: len,
            });
        }
        let json = self.read_utf8(out_ptr, len)?;
        serde_json::from_str(&json).map_err(|e| WasmWidgetError::InvalidStateJson(e.to_string()))
    }

    fn call_restore_state(
        &mut self,
        fuel: u64,
        envelope: &UiWidgetStateEnvelope,
    ) -> Result<(), WasmWidgetError> {
        let json = serde_json::to_string(envelope)
            .map_err(|e| WasmWidgetError::InvalidStateJson(e.to_string()))?;
        let in_ptr = self.scratch_ptr;
        self.write_bytes(in_ptr, json.as_bytes())?;
        self.refuel(fuel)?;
        let status = self
            .restore_state_fn
            .call(&mut self.store, (in_ptr, json.len() as i32))
            .map_err(|e| WasmWidgetError::WasmRuntime(e.to_string()))?;
        if status < 0 {
            return Err(WasmWidgetError::GuestRejected {
                export: EXPORT_UI_WIDGET_RESTORE_STATE,
                code: status,
            });
        }
        Ok(())
    }
}

/// Host controller executing a sandboxed composable WASM widget with atomic hot-reload.
pub struct WasmWidgetHost {
    engine: Engine,
    limits: WasmSandboxLimits,
    allowed_primitives: Vec<&'static str>,
    active: WidgetInstance,
    module_revision: u32,
}

impl WasmWidgetHost {
    /// Compiles and initializes a sandboxed composable WASM widget module.
    pub fn load(
        wasm_bytes: &[u8],
        allowed_primitives: Vec<&'static str>,
        limits: WasmSandboxLimits,
    ) -> Result<Self, WasmWidgetError> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let active = WidgetInstance::instantiate(&engine, wasm_bytes, &limits)?;
        Ok(Self {
            engine,
            limits,
            allowed_primitives,
            active,
            module_revision: 1,
        })
    }

    /// Returns the monotonically incremented revision counter incremented after successful reloads.
    #[must_use]
    pub const fn module_revision(&self) -> u32 {
        self.module_revision
    }

    /// Requests the current declarative [`UiTemplatePatch`] from the guest widget.
    pub fn render_patch(&mut self) -> Result<UiTemplatePatch, WasmWidgetError> {
        self.active
            .call_render_patch(self.limits.max_fuel_per_call, &self.allowed_primitives)
    }

    /// Forwards an interaction event to the guest widget and returns its validated patch update.
    pub fn on_event(
        &mut self,
        event_code: u32,
        payload: &str,
    ) -> Result<UiTemplatePatch, WasmWidgetError> {
        self.active.call_on_event(
            self.limits.max_fuel_per_call,
            event_code,
            payload,
            &self.allowed_primitives,
        )
    }

    /// Captures the guest widget's current schema-versioned state snapshot.
    pub fn save_state(&mut self) -> Result<UiWidgetStateEnvelope, WasmWidgetError> {
        self.active.call_save_state(self.limits.max_fuel_per_call)
    }

    /// Restores a previously captured schema-versioned state snapshot into the active guest.
    pub fn restore_state(
        &mut self,
        envelope: &UiWidgetStateEnvelope,
    ) -> Result<(), WasmWidgetError> {
        self.active
            .call_restore_state(self.limits.max_fuel_per_call, envelope)
    }

    /// Atomically reloads the guest module while preserving its [`UiWidgetStateEnvelope`].
    ///
    /// On compilation, export, restore, schema-mismatch, or patch validation failure, the prior
    /// live instance remains active and unmodified.
    pub fn reload_module(
        &mut self,
        new_wasm_bytes: &[u8],
    ) -> Result<UiTemplatePatch, WasmWidgetError> {
        let saved = self.save_state()?;
        let mut candidate =
            WidgetInstance::instantiate(&self.engine, new_wasm_bytes, &self.limits)?;
        candidate.call_restore_state(self.limits.max_fuel_per_call, &saved)?;
        let restored = candidate.call_save_state(self.limits.max_fuel_per_call)?;
        if restored.schema_version != saved.schema_version {
            return Err(WasmWidgetError::SchemaVersionMismatch {
                saved: saved.schema_version,
                module: restored.schema_version,
            });
        }
        let patch =
            candidate.call_render_patch(self.limits.max_fuel_per_call, &self.allowed_primitives)?;
        self.active = candidate;
        self.module_revision = self.module_revision.saturating_add(1);
        Ok(patch)
    }
}
