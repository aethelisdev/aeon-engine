// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical `"aeon"` C-ABI import binder for Wasmi `Linker<WasmiStoreState>`.
//!
//! Coordinates transform/physics bindings ([`super::linker_transforms`]) and gameplay/component
//! bindings ([`super::linker_gameplay`]) cleanly under strict SRP file limits.

use super::instance::WasmiStoreState;
use super::trap_trace::HostQueryYield;
use super::{linker_animator, linker_gameplay, linker_transforms};
use crate::abi_contract::{AEON_IMPORT_MODULE, EXPORT_MEMORY};
use crate::host_dispatch::{HostWorldQuery, Vec3CommandKind};
use wasmi::{Caller, Engine, Error, Extern, Linker, Memory};

pub(super) fn caller_memory(caller: &Caller<'_, WasmiStoreState>) -> Result<Memory, Error> {
    if let Some(mem) = caller.data().memory {
        return Ok(mem);
    }
    caller
        .get_export(EXPORT_MEMORY)
        .and_then(Extern::into_memory)
        .ok_or_else(|| Error::new("WASM module must export linear memory 'memory'"))
}

pub(super) fn yield_query(query: HostWorldQuery) -> Error {
    Error::host(HostQueryYield(query))
}

pub(super) fn bind_vec3_mut(
    linker: &mut Linker<WasmiStoreState>,
    name: &str,
    kind: Vec3CommandKind,
) -> Result<(), String> {
    linker
        .func_wrap(
            AEON_IMPORT_MODULE,
            name,
            move |mut caller: Caller<'_, WasmiStoreState>,
                  entity_bits: u64,
                  x: f32,
                  y: f32,
                  z: f32| {
                caller
                    .data_mut()
                    .host
                    .queue_vec3_cmd(kind, entity_bits, [x, y, z]);
            },
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Registers every `"aeon"` C-ABI import function on a fresh `Linker<WasmiStoreState>`.
pub fn build_wasmi_linker(engine: &Engine) -> Result<Linker<WasmiStoreState>, String> {
    let mut linker = Linker::new(engine);
    linker_transforms::bind(&mut linker)?;
    linker_gameplay::bind(&mut linker)?;
    linker_animator::bind(&mut linker)?;
    Ok(linker)
}

#[cfg(test)]
mod tests {
    use super::build_wasmi_linker;
    use crate::abi_contract::EXPORT_MEMORY;
    use crate::host_dispatch::HostStateBuffer;
    use crate::types::{WASM_TICK_ALL, WasmSandboxLimits};
    use crate::wasmi_backend::instance::WasmiStoreState;
    use ae_scripting::SymbolId;
    use wasmi::{Config, Engine, Module, Store, StoreLimitsBuilder};

    fn test_store(engine: &Engine) -> Store<WasmiStoreState> {
        let limits = WasmSandboxLimits::default();
        let store_limits = StoreLimitsBuilder::new()
            .memory_size(limits.max_memory_bytes)
            .table_elements(limits.max_table_elements)
            .build();
        Store::new(
            engine,
            WasmiStoreState {
                limits,
                host: HostStateBuffer::default(),
                store_limits,
                tick_mask: WASM_TICK_ALL,
                memory: None,
            },
        )
    }

    #[test]
    fn test_caller_memory_uses_store_cache_and_rejects_missing_memory_export() {
        let engine = Engine::new(&Config::default());
        let linker = build_wasmi_linker(&engine).expect("linker builds");

        // Positive: module exports memory; host ae_intern reads guest string via cached Memory handle.
        let wat_with_mem = r#"
            (module
              (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
              (memory (export "memory") 1)
              (data (i32.const 16) "cached_mem")
              (func (export "run") (result i32)
                (call $intern (i32.const 16) (i32.const 10))))
        "#;
        let bytes = wat::parse_str(wat_with_mem).expect("valid wat");
        let module = Module::new(&engine, &bytes[..]).expect("valid module");
        let mut store = test_store(&engine);
        let expected_sym = store.data_mut().host.symbols.intern("cached_mem");
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .expect("instantiate");
        store.data_mut().memory = instance.get_memory(&store, EXPORT_MEMORY);
        let run = instance
            .get_typed_func::<(), i32>(&store, "run")
            .expect("run export");
        let sym = run.call(&mut store, ()).expect("ae_intern call succeeds");
        assert_eq!(SymbolId(sym as u32), expected_sym);
        assert_eq!(
            store.data().host.symbols.resolve(SymbolId(sym as u32)),
            Some("cached_mem")
        );

        // Negative boundary: module omits linear memory export -> clean trap instead of panic/UB.
        let wat_no_mem = r#"
            (module
              (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
              (func (export "run") (result i32)
                (call $intern (i32.const 0) (i32.const 4))))
        "#;
        let bytes_no_mem = wat::parse_str(wat_no_mem).expect("valid wat");
        let module_no_mem = Module::new(&engine, &bytes_no_mem[..]).expect("valid module");
        let mut store_no_mem = test_store(&engine);
        let inst_no_mem = linker
            .instantiate_and_start(&mut store_no_mem, &module_no_mem)
            .expect("instantiate");
        let run_no_mem = inst_no_mem
            .get_typed_func::<(), i32>(&store_no_mem, "run")
            .expect("run export");
        let err = run_no_mem
            .call(&mut store_no_mem, ())
            .expect_err("missing memory must fail cleanly");
        assert!(
            err.to_string().contains("memory"),
            "unexpected error: {err}"
        );
    }
}