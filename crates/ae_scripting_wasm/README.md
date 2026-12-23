# `ae_scripting_wasm`

Sandboxed WebAssembly scripting runtime implementing `ae_scripting::ScriptBackend` across safe Rust interpreter (`backend-wasmi`) and optional native JIT targets, exposing a C-ABI (`transforms`, `gameplay`, `physics_2d`, `sprite`, `animator`, `audio`, `ui`), composable hot-reload UI widgets (`WasmWidgetHost` restricted strictly to `UiTemplatePatch` + schema-versioned `UiWidgetStateEnvelope`), and `#![no_std]` Rust guest SDK (`aeon_wasm_sdk`).
