# `ae_scripting_wasm`

Sandboxed WebAssembly scripting runtime implementing `ae_scripting::ScriptBackend` across safe Rust interpreter (`backend-wasmi`) and optional native JIT targets, exposing a binary ABI for `#![no_std]` Rust game scripts (`aeon_wasm_sdk`).
