// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Nested `.aeuitemplate` / `.aeprefab` slot placeholders and per-instance property override
//! links enabling non-destructive template updates across instances.

use crate::identity::{AssetGuid, EntityGuid};
use serde::{Deserialize, Serialize};

/// Marks a container entity inside a `.aeuitemplate` as an external child insertion slot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSlot {
    /// Named slot identifier referenced by caller template instances (e.g. `"content"`, `"icon"`).
    pub slot_name: String,
    /// Keeps the slot container visible even when zero children are bound into it.
    pub default_empty_visible: bool,
}

impl Default for UiSlot {
    fn default() -> Self {
        Self {
            slot_name: "content".to_string(),
            default_empty_visible: true,
        }
    }
}

/// Single property-level override diff stored on an instantiated UI template link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiPropertyOverride {
    /// Target child node inside the source template identified by persistent GUID.
    pub target_node_guid: EntityGuid,
    /// Registered component type name containing the overridden field.
    pub component_name: String,
    /// Dotted property path relative to the component root (e.g. `"text"` or `"color.0"`).
    pub field_path: String,
    /// Canonical JSON value overriding the source template default.
    pub json_value: String,
}

/// Links an instantiated UI subtree back to its `.aeuitemplate` source asset, active variant,
/// property-level overrides, and slot bindings so master template edits propagate cleanly.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiPrefabInstanceLink {
    /// Persistent GUID of the source `.aeuitemplate` asset.
    pub template_asset: AssetGuid,
    /// Active variant key inside the template matrix (e.g. `"size=Large,tone=Primary"`).
    pub variant_key: Option<String>,
    /// Per-instance property diffs preserved across master template reloads.
    pub overrides: Vec<UiPropertyOverride>,
    /// Named slot bindings mapping template `slot_name` to injected root [`EntityGuid`].
    pub slot_bindings: Vec<(String, EntityGuid)>,
}
