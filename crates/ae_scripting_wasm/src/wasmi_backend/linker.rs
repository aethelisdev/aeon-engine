// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical `"aeon"` C-ABI import binder for Wasmi `Linker<WasmiStoreState>`.
//!
//! Coordinates transform/physics bindings ([`super::linker_transforms`]) and gameplay/component
//! bindings ([`super::linker_gameplay`]) cleanly under strict SRP file limits.

use super::instance::WasmiStoreState;
use super::trap_trace::HostQueryYield;
use super::{linker_gameplay, linker_transforms};
use crate::abi_contract::{AEON_IMPORT_MODULE, EXPORT_MEMORY};
use crate::host_dispatch::{HostWorldQuery, Vec3CommandKind};
use wasmi::{Caller, Engine, Error, Extern, Linker, Memory};

pub(super) fn caller_memory<T>(caller: &Caller<'_, T>) -> Result<Memory, Error> {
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
    Ok(linker)
}