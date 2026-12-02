// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! AE Plugin API — Shared ECS Components, Identity Types, Registry, and Events.

pub mod components;
pub mod events;
pub mod identity;
pub mod registry;
pub mod resources;

// Re-export everything to maintain a clean, flat public API surface
pub use components::*;
pub use events::*;
pub use identity::*;
pub use registry::{engine_component_registry, register_engine_components};
pub use resources::*;