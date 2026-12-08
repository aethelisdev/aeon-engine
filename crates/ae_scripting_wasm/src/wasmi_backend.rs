// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Bytecode-interpreted WebAssembly backend (`backend-wasmi`) implementing
//! `ae_scripting::ScriptBackend` cleanly with zero JIT memory overhead.

pub mod animator_hooks;
pub mod engine;
pub mod instance;
pub mod linker;
pub mod linker_animator;
pub mod linker_gameplay;
pub mod linker_transforms;
pub mod trap_trace;

pub use engine::WasmiBackend;