// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Type-safe property reflection, metadata descriptors, error handling, and `UiWidgetRegistry`
//! shared by MVVM data binding, style cascade, timeline animation, and Inspector UI.

pub mod descriptor;
pub mod registry;
pub mod value;

#[cfg(test)]
mod tests;

pub use descriptor::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyMetadata,
    get_prop_from_table, set_prop_in_table,
};
pub use registry::{UiWidgetRegistration, UiWidgetRegistry, UiWidgetStateEnvelope};
pub use value::{UiPropertyKind, UiPropertyValue, UiReflectionError};
