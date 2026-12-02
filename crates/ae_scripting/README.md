# ae_scripting

Core safe-Rust scripting host coordinator, deterministic execution scheduler, integer symbol interner, deferred command buffer, and per-file frame telemetry for Aeon Engine.

- **In scope**: `ScriptManager`, `ScriptHostContext`, `SymbolInterner`, `HostScheduler` (`HostTimer`, `HostSignalQueue`, `ExecutionOrder`), schema-resilient `ScriptStateSnapshot`, `ScriptBackend` trait, caller-tracked logging, and single-frame `DebugLineVertex` generation.
- **Out of scope**: Concrete runtime VMs (`ae_scripting_wasm`, `ae_scripting_rhai`) and editor Inspector/Console UI views (`ae_editor_ui`).
