// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! AE Plugin API — Shared ECS Components, Identity Types, Registry, and Events.

pub mod components;
pub mod events;
pub mod identity;
pub mod registry;
pub mod resources;
pub mod script_data;

// Re-export everything to maintain a clean, flat public API surface
pub use components::*;
pub use events::*;
pub use identity::*;
pub use registry::{engine_component_registry, register_engine_components};
pub use resources::*;
pub use script_data::{
    MAX_SCRIPT_DATA_LIST_DEPTH, SCRIPT_DATA_EXTENSION, SCRIPT_DATA_FORMAT_VERSION, ScriptDataAsset,
    ScriptDataValidationError, ScriptDataValue,
};
