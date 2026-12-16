// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Nested `.aeuitemplate` / `.aeprefab` slot placeholders, typed exposed parameter overrides,
//! variant selections, and per-instance property override links enabling non-destructive
//! template updates across instances.

use crate::identity::{AssetGuid, EntityGuid};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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

/// Typed kind classification for parameters exposed by a `.aeuitemplate` asset.
///
/// Matches the 8 canonical parameter kinds across templates, Designer Inspector, and variant sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiExposedPropKind {
    /// UTF-8 string parameter.
    #[default]
    Text,
    /// Boolean toggle parameter.
    Bool,
    /// Signed 64-bit integer parameter.
    Int,
    /// Single-precision scalar parameter.
    Float,
    /// Linear RGBA color `[r, g, b, a]` parameter.
    Color,
    /// Named enum option selected from the parameter's declared variant list.
    Enum,
    /// Persistent asset reference ([`AssetGuid`]).
    Asset,
    /// External child subtree root ([`EntityGuid`]) attached into a named [`UiSlot`].
    Slot,
}

/// Per-instance override for one typed exposed `.aeuitemplate` parameter (`prop_name`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiExposedPropOverride {
    /// Name matching a parameter inside the source template's `exposed_props` list.
    pub prop_name: String,
    /// Parameter value type discriminator.
    pub kind: UiExposedPropKind,
    /// Canonical JSON representation of the overridden parameter value.
    pub json_value: String,
}

/// Single property-level override diff stored on an instantiated UI template link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiPropertyOverride {
    /// Target child node inside the source template identified by persistent GUID.
    pub target_node_guid: EntityGuid,
    /// Registered component type name containing the overridden field.
    pub component_name: String,
    /// Dotted property path relative to the component root (e.g. `"text"` or `"background_color"`).
    pub field_path: String,
    /// Canonical JSON value overriding the source template default.
    pub json_value: String,
}

/// Links an instantiated UI subtree back to its `.aeuitemplate` source asset, active variant axes,
/// exposed-parameter overrides, property-level diffs, and slot bindings so master template edits
/// propagate cleanly to non-overridden fields.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiPrefabInstanceLink {
    /// Persistent GUID of the source `.aeuitemplate` asset.
    pub template_asset: AssetGuid,
    /// Optional composite variant key string (e.g. `"Size=Large,State=Hover"`).
    #[serde(default)]
    pub variant_key: Option<String>,
    /// Explicit per-axis variant selections overriding individual axes (e.g. `{"Size": "Large"}`).
    #[serde(default)]
    pub variant_axes: BTreeMap<String, String>,
    /// Per-instance overrides for typed parameters exposed by the `.aeuitemplate` header.
    #[serde(default)]
    pub exposed_overrides: Vec<UiExposedPropOverride>,
    /// Per-instance property diffs preserved across master template reloads.
    #[serde(default)]
    pub overrides: Vec<UiPropertyOverride>,
    /// Named slot bindings mapping template `slot_name` to injected root [`EntityGuid`].
    #[serde(default)]
    pub slot_bindings: Vec<(String, EntityGuid)>,
    /// Master template revision number last applied onto this instance.
    #[serde(default)]
    pub applied_template_revision: u64,
}

impl UiPrefabInstanceLink {
    /// Creates an instance link pointing at `template_asset` with zero local overrides.
    #[must_use]
    pub fn new(template_asset: AssetGuid) -> Self {
        Self {
            template_asset,
            ..Self::default()
        }
    }

    /// Sets a single variant axis choice (e.g. `("Size", "Large")`) on this instance.
    pub fn set_variant_axis(&mut self, axis: impl Into<String>, value: impl Into<String>) {
        self.variant_axes.insert(axis.into(), value.into());
    }

    /// Inserts or updates a typed exposed-parameter override keyed by [`UiExposedPropOverride::prop_name`].
    pub fn set_exposed_override(&mut self, entry: UiExposedPropOverride) {
        if let Some(existing) = self
            .exposed_overrides
            .iter_mut()
            .find(|item| item.prop_name == entry.prop_name)
        {
            *existing = entry;
        } else {
            self.exposed_overrides.push(entry);
        }
    }

    /// Removes an exposed-parameter override by name, returning `true` when an entry was removed.
    pub fn clear_exposed_override(&mut self, prop_name: &str) -> bool {
        let before = self.exposed_overrides.len();
        self.exposed_overrides
            .retain(|item| item.prop_name != prop_name);
        self.exposed_overrides.len() != before
    }

    /// Returns `true` if `prop_name` is overridden on this instance.
    #[must_use]
    pub fn has_exposed_override(&self, prop_name: &str) -> bool {
        self.exposed_overrides
            .iter()
            .any(|item| item.prop_name == prop_name)
    }

    /// Inserts or updates a node-level [`UiPropertyOverride`] keyed by `(target_node_guid, component_name, field_path)`.
    pub fn set_property_override(&mut self, entry: UiPropertyOverride) {
        if let Some(existing) = self.overrides.iter_mut().find(|item| {
            item.target_node_guid == entry.target_node_guid
                && item.component_name == entry.component_name
                && item.field_path == entry.field_path
        }) {
            *existing = entry;
        } else {
            self.overrides.push(entry);
        }
    }

    /// Clears a node-level override entry, returning `true` when found and removed.
    pub fn clear_property_override(
        &mut self,
        target_node_guid: EntityGuid,
        component_name: &str,
        field_path: &str,
    ) -> bool {
        let before = self.overrides.len();
        self.overrides.retain(|item| {
            !(item.target_node_guid == target_node_guid
                && item.component_name == component_name
                && item.field_path == field_path)
        });
        self.overrides.len() != before
    }

    /// Returns `true` if `(target_node_guid, component_name, field_path)` has an instance override.
    #[must_use]
    pub fn has_property_override(
        &self,
        target_node_guid: EntityGuid,
        component_name: &str,
        field_path: &str,
    ) -> bool {
        self.overrides.iter().any(|item| {
            item.target_node_guid == target_node_guid
                && item.component_name == component_name
                && item.field_path == field_path
        })
    }

    /// Binds an external entity root to named template slot `slot_name`.
    pub fn bind_slot(&mut self, slot_name: impl Into<String>, root_guid: EntityGuid) {
        let name = slot_name.into();
        if let Some(existing) = self.slot_bindings.iter_mut().find(|(s, _)| *s == name) {
            existing.1 = root_guid;
        } else {
            self.slot_bindings.push((name, root_guid));
        }
    }

    /// Unbinds `slot_name`, returning `true` if a binding existed.
    pub fn unbind_slot(&mut self, slot_name: &str) -> bool {
        let before = self.slot_bindings.len();
        self.slot_bindings.retain(|(s, _)| s != slot_name);
        self.slot_bindings.len() != before
    }
}
