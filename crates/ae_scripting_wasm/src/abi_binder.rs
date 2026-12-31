// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Backend-agnostic `"aeon"` C-ABI import binding macros and shared animator hook helpers shared
//! across `WasmiBackend` and `WasmtimeBackend` without duplicating host bindings.

pub mod animator_hooks;
pub mod line_bindings;
pub mod physics_2d_bindings;
pub mod query_bindings;
pub mod scene_bindings;
pub mod scene_hooks;
pub mod sprite_bindings;
pub mod sync_bindings;
pub mod ui_bindings;
pub mod ui_hooks;

pub use animator_hooks::encode_window_phase;
pub use scene_hooks::encode_scene_error_code;
