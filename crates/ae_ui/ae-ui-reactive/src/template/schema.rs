// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuitemplate` asset schema ([`UiTemplateAsset`]), typed exposed parameter
//! declarations ([`UiExposedPropDef`]), and node snapshots ([`UiTemplateNodeSnapshot`]).

use super::variant::{UiExposedPropValue, UiTemplateError, UiVariantSet};
use ae_plugin_api::{AssetGuid, EntityGuid, UiAssetHeader, UiAssetKind, UiExposedPropKind, UiSlot};
use ae_ui_core::reflection::UiPropertyValue;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Target inside [`UiTemplateAsset::nodes`] updated whenever an exposed parameter is applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiExposedPropBindingTarget {
    /// Persistent entity GUID inside the template hierarchy.
    pub target_node_guid: EntityGuid,
    /// Target reflected component name (`"UiText"`, `"UiPanel"`, etc.).
    pub component_name: String,
    /// Target property field key (`"text"`, `"background_color"`, etc.).
    pub property_name: String,
    /// Optional `<Slot>` name bound when `kind == UiExposedPropKind::Slot`.
    #[serde(default)]
    pub slot_name: Option<String>,
}

/// Public typed parameter exported on the boundary of a `.aeuitemplate` component asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiExposedPropDef {
    /// Programmatic parameter identifier (`"label"`, `"accent_color"`, `"icon_slot"`).
    pub name: String,
    /// Designer Inspector label.
    pub display_name: String,
    /// Runtime value type discriminator (`Text`/`Bool`/`Int`/`Float`/`Color`/`Enum`/`Asset`/`Slot`).
    pub kind: UiExposedPropKind,
    /// Master template default value (used when neither variant nor instance overrides it).
    pub default_value: UiExposedPropValue,
    /// Allowed variants when [`Self::kind`] is [`UiExposedPropKind::Enum`].
    #[serde(default)]
    pub enum_variants: Vec<String>,
    /// Internal component fields driven automatically by this exposed parameter.
    #[serde(default)]
    pub targets: Vec<UiExposedPropBindingTarget>,
}

/// Snapshot of one hierarchy node stored inside a versioned text `.aeuitemplate` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTemplateNodeSnapshot {
    /// Persistent GUID identifying this node across template edits and instance override diffs.
    pub guid: EntityGuid,
    /// Parent template node GUID (`None` for template root).
    #[serde(default)]
    pub parent_guid: Option<EntityGuid>,
    /// Human-readable node label shown in UI Outliner.
    pub name: String,
    /// Marks this node as a named `<Slot>` insertion point when `Some(...)`.
    #[serde(default)]
    pub slot: Option<UiSlot>,
    /// Reflected component defaults keyed by `(component_name -> { property_name -> value })`.
    #[serde(default)]
    pub components: BTreeMap<String, BTreeMap<String, UiPropertyValue>>,
}

impl UiTemplateNodeSnapshot {
    /// Creates a new template node snapshot with zero default component overrides.
    #[must_use]
    pub fn new(guid: EntityGuid, parent_guid: Option<EntityGuid>, name: impl Into<String>) -> Self {
        Self {
            guid,
            parent_guid,
            name: name.into(),
            slot: None,
            components: BTreeMap::new(),
        }
    }

    /// Assigns a reflected default property onto `component_name.property_name`.
    pub fn set_component_prop(
        &mut self,
        component_name: impl Into<String>,
        property_name: impl Into<String>,
        value: UiPropertyValue,
    ) {
        self.components
            .entry(component_name.into())
            .or_default()
            .insert(property_name.into(), value);
    }
}

/// Canonical versioned `.aeuitemplate` reusable component asset with exposed props and variants.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTemplateAsset {
    /// Schema revision & asset kind envelope (`UiAssetKind::Template`).
    pub header: UiAssetHeader,
    /// Persistent asset GUID referenced by [`UiPrefabInstanceLink::template_asset`](ae_plugin_api::UiPrefabInstanceLink::template_asset).
    pub asset_guid: AssetGuid,
    /// Template display name (e.g. `"PrimaryButton"`).
    pub name: String,
    /// Master edit revision counter incremented when template defaults or variants change.
    pub revision: u64,
    /// Persistent GUID of the root node inside [`Self::nodes`].
    pub root_node_guid: EntityGuid,
    /// Template node hierarchy snapshots.
    pub nodes: Vec<UiTemplateNodeSnapshot>,
    /// Typed parameters exposed cleanly to instances and Designer Inspector.
    #[serde(default)]
    pub exposed_props: Vec<UiExposedPropDef>,
    /// Multi-axis variant matrix (`Size x State x ...`) and conditional patch rules.
    #[serde(default)]
    pub variant_set: UiVariantSet,
}

impl UiTemplateAsset {
    /// Creates a blank `.aeuitemplate` stamped with [`UiAssetHeader::new(UiAssetKind::Template)`].
    #[must_use]
    pub fn new(
        asset_guid: AssetGuid,
        name: impl Into<String>,
        root_node_guid: EntityGuid,
        root_name: impl Into<String>,
    ) -> Self {
        Self {
            header: UiAssetHeader::new(UiAssetKind::Template),
            asset_guid,
            name: name.into(),
            revision: 1,
            root_node_guid,
            nodes: vec![UiTemplateNodeSnapshot::new(root_node_guid, None, root_name)],
            exposed_props: Vec::new(),
            variant_set: UiVariantSet::default(),
        }
    }

    /// Validates header version/kind, node GUID uniqueness, root presence, exposed prop invariants,
    /// and variant axis defaults.
    pub fn validate(&self) -> Result<(), UiTemplateError> {
        self.header.validate(Some(UiAssetKind::Template))?;

        let mut seen_guids = BTreeSet::new();
        for node in &self.nodes {
            if !seen_guids.insert(node.guid) {
                return Err(UiTemplateError::DuplicateNodeGuid { guid: node.guid });
            }
            for (comp, props) in &node.components {
                for (prop_name, val) in props {
                    if !val.is_finite_valid() {
                        return Err(UiTemplateError::NonFiniteValue {
                            context: format!("{comp}.{prop_name}"),
                        });
                    }
                }
            }
        }
        if !seen_guids.contains(&self.root_node_guid) {
            return Err(UiTemplateError::MissingRootNode {
                root_guid: self.root_node_guid,
            });
        }

        let mut seen_props = BTreeSet::new();
        for prop in &self.exposed_props {
            validate_exposed_prop_def(prop, &mut seen_props)?;
        }

        for axis in &self.variant_set.axes {
            if !axis.options.iter().any(|opt| opt == &axis.default_option) {
                return Err(UiTemplateError::InvalidVariantSelection {
                    axis: axis.name.clone(),
                    option: axis.default_option.clone(),
                });
            }
        }

        Ok(())
    }

    /// Serializes this `.aeuitemplate` into canonical pretty-printed git-diff-friendly JSON.
    pub fn to_pretty_json(&self) -> Result<String, UiTemplateError> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|err| UiTemplateError::SerializationError {
            detail: err.to_string(),
        })
    }

    /// Parses and validates a `.aeuitemplate` JSON text document.
    pub fn from_json_str(json: &str) -> Result<Self, UiTemplateError> {
        let asset: Self =
            serde_json::from_str(json).map_err(|err| UiTemplateError::SerializationError {
                detail: err.to_string(),
            })?;
        asset.validate()?;
        Ok(asset)
    }

    /// Finds an [`UiExposedPropDef`] by name.
    #[must_use]
    pub fn find_exposed_prop(&self, name: &str) -> Option<&UiExposedPropDef> {
        self.exposed_props.iter().find(|p| p.name == name)
    }
}

fn validate_exposed_prop_def<'a>(
    prop: &'a UiExposedPropDef,
    seen_props: &mut BTreeSet<&'a str>,
) -> Result<(), UiTemplateError> {
    if prop.name.trim().is_empty() {
        return Err(UiTemplateError::InvalidExposedProp {
            prop_name: prop.name.clone(),
            reason: "exposed property name cannot be empty",
        });
    }
    if !seen_props.insert(prop.name.as_str()) {
        return Err(UiTemplateError::InvalidExposedProp {
            prop_name: prop.name.clone(),
            reason: "duplicate exposed property name",
        });
    }
    if prop.default_value.kind() != prop.kind {
        return Err(UiTemplateError::ExposedPropKindMismatch {
            prop_name: prop.name.clone(),
            expected: prop.kind,
            found: prop.default_value.kind(),
        });
    }
    if !prop.default_value.is_finite_valid() {
        return Err(UiTemplateError::NonFiniteValue {
            context: format!("exposed_prop '{}'", prop.name),
        });
    }
    if let UiExposedPropValue::Enum(variant) = &prop.default_value
        && !prop.enum_variants.iter().any(|v| v == variant)
    {
        return Err(UiTemplateError::InvalidEnumOption {
            prop_name: prop.name.clone(),
            variant: variant.clone(),
        });
    }
    Ok(())
}
