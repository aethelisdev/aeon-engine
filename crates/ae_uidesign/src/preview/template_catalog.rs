// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Typed `.aeuitemplate` catalog managing `ExposedProp` values and multi-axis Variant Set
//! (`Size x State`) matrix previews without duplicating template schema or resolution logic.
//!
//! Delegates validation and resolution strictly to `ae_ui_reactive::template`.

use ae_plugin_api::{
    AssetGuid, EntityGuid, UiExposedPropKind, UiExposedPropOverride, UiPrefabInstanceLink,
};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::template::{
    UiExposedPropBindingTarget, UiExposedPropDef, UiExposedPropValue, UiResolvedTemplateState,
    UiTemplateAsset, UiTemplateError, UiVariantAxis, UiVariantPatchOp, UiVariantRule,
    resolve_template_instance,
};
use std::collections::BTreeMap;

/// Maximum Cartesian combinations expanded by [`UiTemplateCatalogEntry::variant_matrix_combinations`].
pub const MAX_VARIANT_MATRIX_CELLS: usize = 256;

/// One `.aeuitemplate` entry paired with its active variant selections and exposed prop edits.
#[derive(Debug, Clone, PartialEq)]
pub struct UiTemplateCatalogEntry {
    /// Source `.aeuitemplate` asset definition.
    pub asset: UiTemplateAsset,
    /// Active `(axis_name -> option_value)` selection inside `asset.variant_set`.
    pub active_variants: BTreeMap<String, String>,
    /// Active `(prop_name -> typed_value)` overrides applied during preview resolution.
    pub exposed_values: BTreeMap<String, UiExposedPropValue>,
}

impl UiTemplateCatalogEntry {
    /// Creates a catalog entry initialized to each axis's `default_option` and each prop's default.
    #[must_use]
    pub fn from_asset(asset: UiTemplateAsset) -> Self {
        let mut active_variants = BTreeMap::new();
        for axis in &asset.variant_set.axes {
            active_variants.insert(axis.name.clone(), axis.default_option.clone());
        }
        let mut exposed_values = BTreeMap::new();
        for prop in &asset.exposed_props {
            exposed_values.insert(prop.name.clone(), prop.default_value.clone());
        }
        Self {
            asset,
            active_variants,
            exposed_values,
        }
    }

    /// Selects `option` on `axis_name` after verifying axis and option membership.
    ///
    /// # Errors
    /// Returns [`UiTemplateError::InvalidVariantSelection`] if either the axis or option does not
    /// exist inside `self.asset.variant_set`.
    pub fn select_variant(&mut self, axis_name: &str, option: &str) -> Result<(), UiTemplateError> {
        let valid = self
            .asset
            .variant_set
            .axes
            .iter()
            .find(|axis| axis.name == axis_name)
            .is_some_and(|axis| axis.options.iter().any(|opt| opt == option));
        if !valid {
            return Err(UiTemplateError::InvalidVariantSelection {
                axis: axis_name.to_string(),
                option: option.to_string(),
            });
        }
        self.active_variants
            .insert(axis_name.to_string(), option.to_string());
        Ok(())
    }

    /// Sets an exposed parameter preview value after checking existence, kind match, finiteness,
    /// and enum membership.
    ///
    /// # Errors
    /// Returns [`UiTemplateError`] if `prop_name` is missing, malformed, or type-mismatched.
    pub fn set_exposed_value(
        &mut self,
        prop_name: &str,
        value: UiExposedPropValue,
    ) -> Result<(), UiTemplateError> {
        let def = self
            .asset
            .exposed_props
            .iter()
            .find(|p| p.name == prop_name)
            .ok_or_else(|| UiTemplateError::InvalidExposedProp {
                prop_name: prop_name.to_string(),
                reason: "exposed property not declared on template",
            })?;
        if value.kind() != def.kind {
            return Err(UiTemplateError::ExposedPropKindMismatch {
                prop_name: prop_name.to_string(),
                expected: def.kind,
                found: value.kind(),
            });
        }
        if !value.is_finite_valid() {
            return Err(UiTemplateError::NonFiniteValue {
                context: prop_name.to_string(),
            });
        }
        if let UiExposedPropValue::Enum(ref opt) = value
            && !def.enum_variants.iter().any(|v| v == opt)
        {
            return Err(UiTemplateError::InvalidEnumOption {
                prop_name: prop_name.to_string(),
                variant: opt.clone(),
            });
        }
        self.exposed_values.insert(prop_name.to_string(), value);
        Ok(())
    }

    /// Expands the deterministic Cartesian product across all declared variant axes, bounded by
    /// [`MAX_VARIANT_MATRIX_CELLS`].
    #[must_use]
    pub fn variant_matrix_combinations(&self) -> Vec<Vec<(String, String)>> {
        if self.asset.variant_set.axes.is_empty() {
            return Vec::new();
        }
        let mut cells: Vec<Vec<(String, String)>> = vec![Vec::new()];
        for axis in &self.asset.variant_set.axes {
            if axis.options.is_empty() {
                return Vec::new();
            }
            let mut next = Vec::new();
            for existing in &cells {
                for opt in &axis.options {
                    if next.len() >= MAX_VARIANT_MATRIX_CELLS {
                        return next;
                    }
                    let mut combo = existing.clone();
                    combo.push((axis.name.clone(), opt.clone()));
                    next.push(combo);
                }
            }
            cells = next;
        }
        cells
    }

    /// Resolves effective node properties for the active variant and exposed-prop selections by
    /// delegating directly to [`resolve_template_instance`].
    pub fn resolve_preview(&self) -> Result<UiResolvedTemplateState, UiTemplateError> {
        let mut link = UiPrefabInstanceLink::new(self.asset.asset_guid);
        link.variant_axes = self.active_variants.clone();
        for (name, val) in &self.exposed_values {
            link.exposed_overrides.push(UiExposedPropOverride {
                prop_name: name.clone(),
                kind: val.kind(),
                json_value: val.to_json_string()?,
            });
        }
        resolve_template_instance(&self.asset, &link)
    }
}

/// Persistent catalog state holding typed `.aeuitemplate` assets browseable inside the Designer.
#[derive(Debug, Clone, PartialEq)]
pub struct UiTemplateCatalogState {
    /// Registered template catalog entries.
    pub entries: Vec<UiTemplateCatalogEntry>,
    /// Index of the currently selected catalog entry inside [`Self::entries`].
    pub selected_index: Option<usize>,
}

impl Default for UiTemplateCatalogState {
    fn default() -> Self {
        Self::default_seeded()
    }
}

impl UiTemplateCatalogState {
    /// Creates an empty template catalog.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            entries: Vec::new(),
            selected_index: None,
        }
    }

    /// Seeds a typed `PrimaryButton` template featuring `Size (Small/Medium/Large)` x
    /// `State (Normal/Hover/Disabled)` variants and typed `ExposedProp` declarations.
    #[must_use]
    pub fn default_seeded() -> Self {
        let mut state = Self::empty();
        state.add_template(build_demo_button_template());
        state
    }

    /// Appends a template asset to the catalog and selects it if none is currently selected.
    pub fn add_template(&mut self, asset: UiTemplateAsset) {
        self.entries.push(UiTemplateCatalogEntry::from_asset(asset));
        if self.selected_index.is_none() {
            self.selected_index = Some(self.entries.len() - 1);
        }
    }

    /// Returns the active catalog entry, clamping lazily without underflow when empty.
    #[must_use]
    pub fn selected(&self) -> Option<&UiTemplateCatalogEntry> {
        self.selected_index
            .and_then(|idx| self.entries.get(idx))
            .or_else(|| self.entries.first())
    }

    /// Returns a mutable reference to the active catalog entry.
    #[must_use]
    pub fn selected_mut(&mut self) -> Option<&mut UiTemplateCatalogEntry> {
        let idx = self
            .selected_index
            .filter(|&i| i < self.entries.len())
            .or_else(|| (!self.entries.is_empty()).then_some(0))?;
        self.entries.get_mut(idx)
    }

    /// Convenience helper selecting a variant on the active catalog entry.
    pub fn select_variant(&mut self, axis_name: &str, option: &str) -> Result<(), UiTemplateError> {
        let entry =
            self.selected_mut()
                .ok_or_else(|| UiTemplateError::InvalidVariantSelection {
                    axis: axis_name.to_string(),
                    option: option.to_string(),
                })?;
        entry.select_variant(axis_name, option)
    }

    /// Saves the active `.aeuitemplate` catalog entry as pretty JSON to `path`.
    pub fn save_selected_to_path(&self, path: &std::path::Path) -> Result<(), String> {
        let entry = self
            .selected()
            .ok_or_else(|| "No template selected in catalog".to_string())?;
        let json = entry.asset.to_pretty_json().map_err(|e| e.to_string())?;
        crate::editors::io::write_text_file(path, &json)
    }

    /// Loads and validates a `.aeuitemplate` JSON asset from `path`, appending and selecting it.
    pub fn load_from_path(&mut self, path: &std::path::Path) -> Result<(), String> {
        let raw = crate::editors::io::read_text_file(path)?;
        let upgraded = ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
            &raw,
            Some(ae_plugin_api::UiAssetKind::Template),
        )
        .map_err(|e| e.to_string())?;
        let asset = UiTemplateAsset::from_json_str(&upgraded).map_err(|e| e.to_string())?;
        self.add_template(asset);
        self.selected_index = Some(self.entries.len() - 1);
        Ok(())
    }
}

fn build_demo_button_template() -> UiTemplateAsset {
    let root_guid = EntityGuid(0x7000_0001);
    let mut tpl = UiTemplateAsset::new(AssetGuid(0x7A00_0001), "PrimaryButton", root_guid, "Root");
    if let Some(root) = tpl.nodes.first_mut() {
        root.set_component_prop("UiText", "text", UiPropertyValue::Text("Play".to_string()));
        root.set_component_prop("UiText", "font_size", UiPropertyValue::Float(14.0));
        root.set_component_prop(
            "UiPanel",
            "background_color",
            UiPropertyValue::Color([0.16, 0.44, 0.90, 1.0]),
        );
    }
    tpl.exposed_props.push(UiExposedPropDef {
        name: "label".to_string(),
        display_name: "Label".to_string(),
        kind: UiExposedPropKind::Text,
        default_value: UiExposedPropValue::Text("Play".to_string()),
        enum_variants: Vec::new(),
        targets: vec![UiExposedPropBindingTarget {
            target_node_guid: root_guid,
            component_name: "UiText".to_string(),
            property_name: "text".to_string(),
            slot_name: None,
        }],
    });
    tpl.exposed_props.push(UiExposedPropDef {
        name: "interactive".to_string(),
        display_name: "Interactive".to_string(),
        kind: UiExposedPropKind::Bool,
        default_value: UiExposedPropValue::Bool(true),
        enum_variants: Vec::new(),
        targets: Vec::new(),
    });
    tpl.variant_set.axes.push(UiVariantAxis::new(
        "Size",
        vec![
            "Small".to_string(),
            "Medium".to_string(),
            "Large".to_string(),
        ],
        "Medium",
    ));
    tpl.variant_set.axes.push(UiVariantAxis::new(
        "State",
        vec![
            "Normal".to_string(),
            "Hover".to_string(),
            "Disabled".to_string(),
        ],
        "Normal",
    ));
    tpl.variant_set.rules.push(UiVariantRule {
        conditions: BTreeMap::from([("Size".to_string(), "Small".to_string())]),
        priority: 0,
        patches: vec![UiVariantPatchOp::SetNodeProperty {
            target_node_guid: root_guid,
            component_name: "UiText".to_string(),
            property_name: "font_size".to_string(),
            value: UiPropertyValue::Float(11.0),
        }],
    });
    tpl.variant_set.rules.push(UiVariantRule {
        conditions: BTreeMap::from([("Size".to_string(), "Large".to_string())]),
        priority: 0,
        patches: vec![UiVariantPatchOp::SetNodeProperty {
            target_node_guid: root_guid,
            component_name: "UiText".to_string(),
            property_name: "font_size".to_string(),
            value: UiPropertyValue::Float(18.0),
        }],
    });
    tpl.variant_set.rules.push(UiVariantRule {
        conditions: BTreeMap::from([("State".to_string(), "Disabled".to_string())]),
        priority: 0,
        patches: vec![UiVariantPatchOp::SetNodeProperty {
            target_node_guid: root_guid,
            component_name: "UiPanel".to_string(),
            property_name: "background_color".to_string(),
            value: UiPropertyValue::Color([0.32, 0.34, 0.38, 0.70]),
        }],
    });
    tpl
}
