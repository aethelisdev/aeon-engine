// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuibind` MVVM binding table asset shared by `ae_assets`, `ae_uidesign`,
//! `ae_app` VFS loading, and `ae_editor_app` live runtime synchronization.

use super::converter::UiConverterChain;
use super::diagnostics::UiBindingError;
use super::path::UiPropertyPath;
use super::runtime::{UiBinding, UiBindingEngine, UiBindingMode, UiBindingTarget};
use ae_ecs::Entity;
use ae_plugin_api::{UiAssetHeader, UiAssetKind};
use serde::{Deserialize, Serialize};

const VIRTUAL_LIST_TARGET_TAG: &str = "VirtualListCollection";

fn default_binding_header() -> UiAssetHeader {
    UiAssetHeader::new(UiAssetKind::Binding)
}

const fn default_true() -> bool {
    true
}

/// Canonical string label persisted inside `.aeuibind` rows for a [`UiBindingMode`].
#[must_use]
pub const fn binding_mode_label(mode: UiBindingMode) -> &'static str {
    match mode {
        UiBindingMode::OneTime => "OneTime",
        UiBindingMode::OneWay => "OneWay",
        UiBindingMode::TwoWay => "TwoWay",
        UiBindingMode::OneWayToSource => "ToSource",
    }
}

/// Parses a persisted `.aeuibind` mode string back into [`UiBindingMode`].
pub fn binding_mode_from_str(raw: &str) -> Result<UiBindingMode, UiBindingError> {
    match raw.trim() {
        "OneTime" => Ok(UiBindingMode::OneTime),
        "OneWay" => Ok(UiBindingMode::OneWay),
        "TwoWay" => Ok(UiBindingMode::TwoWay),
        "ToSource" | "OneWayToSource" => Ok(UiBindingMode::OneWayToSource),
        other => Err(UiBindingError::ConversionError {
            detail: format!("Invalid binding mode '{other}'"),
        }),
    }
}

/// Single persisted binding rule inside a [`UiBindingAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiBindingAssetRow {
    /// Owning ViewModel identifier registered in [`UiBindingEngine`].
    pub view_model: String,
    /// Dot/bracket source property path inside `view_model`.
    pub source_path: String,
    /// Direction label (`"OneTime"`, `"OneWay"`, `"TwoWay"`, `"ToSource"`).
    pub mode: String,
    /// Ordered converter pipeline applied during binding evaluation.
    #[serde(default)]
    pub converters: UiConverterChain,
    /// Raw ECS entity bits for the target widget or virtual list host.
    pub target_entity_bits: u64,
    /// Reflected target widget type name, or `"VirtualListCollection"`.
    pub widget_type: String,
    /// Target reflected property key (empty for `"VirtualListCollection"`).
    #[serde(default)]
    pub property: String,
    /// Whether this binding evaluates during runtime updates.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl UiBindingAssetRow {
    /// Builds a serializable row from a live [`UiBinding`].
    #[must_use]
    pub fn from_binding(binding: &UiBinding) -> Self {
        let (entity, widget_type, property) = match &binding.target {
            UiBindingTarget::WidgetProperty {
                entity,
                widget_type,
                property,
            } => (*entity, widget_type.clone(), property.clone()),
            UiBindingTarget::VirtualListCollection { entity } => {
                (*entity, VIRTUAL_LIST_TARGET_TAG.to_owned(), String::new())
            }
        };
        Self {
            view_model: binding.view_model.clone(),
            source_path: binding.source_path.to_string(),
            mode: binding_mode_label(binding.mode).to_owned(),
            converters: binding.converters.clone(),
            target_entity_bits: entity.to_bits().get(),
            widget_type,
            property,
            enabled: binding.enabled,
        }
    }

    /// Validates row syntax and decodes `(source_path, mode, target)`.
    fn decode_parts(
        &self,
    ) -> Result<(UiPropertyPath, UiBindingMode, Option<UiBindingTarget>), UiBindingError> {
        if self.view_model.trim().is_empty() {
            return Err(UiBindingError::ConversionError {
                detail: "Binding view_model cannot be empty".to_owned(),
            });
        }
        let path = UiPropertyPath::parse(&self.source_path)?;
        let mode = binding_mode_from_str(&self.mode)?;
        let Some(entity) = Entity::from_bits(self.target_entity_bits) else {
            return Ok((path, mode, None));
        };
        let target = if self.widget_type == VIRTUAL_LIST_TARGET_TAG {
            UiBindingTarget::VirtualListCollection { entity }
        } else {
            UiBindingTarget::WidgetProperty {
                entity,
                widget_type: self.widget_type.clone(),
                property: self.property.clone(),
            }
        };
        Ok((path, mode, Some(target)))
    }
}

/// Versioned `.aeuibind` MVVM binding document persisted as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiBindingAsset {
    /// Canonical asset version header (`UiAssetKind::Binding`).
    #[serde(default = "default_binding_header")]
    pub header: UiAssetHeader,
    /// Ordered binding rules stored in this document.
    #[serde(default)]
    pub bindings: Vec<UiBindingAssetRow>,
}

impl Default for UiBindingAsset {
    fn default() -> Self {
        Self::new()
    }
}

impl UiBindingAsset {
    /// Creates an empty version-current `.aeuibind` document.
    #[must_use]
    pub fn new() -> Self {
        Self {
            header: default_binding_header(),
            bindings: Vec::new(),
        }
    }

    /// Snapshots a slice of live [`UiBinding`] entries into a serializable asset.
    #[must_use]
    pub fn from_bindings(bindings: &[UiBinding]) -> Self {
        Self {
            header: default_binding_header(),
            bindings: bindings
                .iter()
                .map(UiBindingAssetRow::from_binding)
                .collect(),
        }
    }

    /// Validates asset header kind/version and every row's syntax.
    pub fn validate(&self) -> Result<(), String> {
        self.header
            .validate(Some(UiAssetKind::Binding))
            .map_err(|err| format!("Invalid .aeuibind header: {err}"))?;
        for row in &self.bindings {
            row.decode_parts().map_err(|err| err.to_string())?;
        }
        Ok(())
    }

    /// Encodes this binding table into pretty canonical JSON.
    pub fn to_pretty_json(&self) -> Result<String, String> {
        self.validate()?;
        serde_json::to_string_pretty(self).map_err(|err| err.to_string())
    }

    /// Parses and validates a `.aeuibind` JSON payload.
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        let parsed: Self = serde_json::from_str(raw).map_err(|err| err.to_string())?;
        parsed.validate()?;
        Ok(parsed)
    }

    /// Converts all valid rows into standalone [`UiBinding`] entries (assigning sequential IDs).
    pub fn to_bindings(&self) -> Result<Vec<UiBinding>, UiBindingError> {
        let mut out = Vec::with_capacity(self.bindings.len());
        let mut next_id = 1u64;
        for row in &self.bindings {
            let (path, mode, Some(target)) = row.decode_parts()? else {
                continue;
            };
            let mut binding = UiBinding::new(next_id, row.view_model.clone(), path, mode, target)
                .with_converters(row.converters.clone());
            binding.enabled = row.enabled;
            next_id = next_id.saturating_add(1);
            out.push(binding);
        }
        Ok(out)
    }

    /// Registers referenced ViewModels if absent and appends all valid rows into `engine`.
    ///
    /// Returns the number of binding rows registered.
    pub fn apply_to_engine(&self, engine: &mut UiBindingEngine) -> Result<usize, UiBindingError> {
        let mut added = 0usize;
        for row in &self.bindings {
            let (path, mode, Some(target)) = row.decode_parts()? else {
                continue;
            };
            let _ = engine.get_or_create_view_model_mut(&row.view_model);
            let id = engine.add_binding(
                row.view_model.clone(),
                path,
                mode,
                target,
                row.converters.clone(),
            );
            if !row.enabled {
                let _ = engine.set_binding_enabled(id, false);
            }
            added += 1;
        }
        Ok(added)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ecs::World;

    #[test]
    fn binding_asset_roundtrips_and_rejects_invalid_headers_and_rows() {
        let mut world = World::new();
        let ent = world.spawn((1u32,));

        let mut engine = UiBindingEngine::new();
        let id = engine.add_binding(
            "HudVM",
            UiPropertyPath::parse("player.hp").expect("path"),
            UiBindingMode::TwoWay,
            UiBindingTarget::WidgetProperty {
                entity: ent,
                widget_type: "UiText".to_owned(),
                property: "text".to_owned(),
            },
            UiConverterChain::empty(),
        );
        assert!(engine.set_binding_enabled(id, false));

        let asset = UiBindingAsset::from_bindings(engine.bindings());
        let json = asset.to_pretty_json().expect("serialize");
        let parsed = UiBindingAsset::from_json_str(&json).expect("deserialize");
        assert_eq!(parsed, asset);

        let mut target_engine = UiBindingEngine::new();
        assert_eq!(
            parsed.apply_to_engine(&mut target_engine).expect("apply"),
            1
        );
        assert!(target_engine.view_model("HudVM").is_some());
        assert!(!target_engine.bindings()[0].enabled);

        // Negative cases: mismatched header kind, empty source path, unknown mode.
        let mut bad_header = asset.clone();
        bad_header.header = UiAssetHeader::new(UiAssetKind::Theme);
        assert!(bad_header.validate().is_err());

        let mut bad_path = asset.clone();
        bad_path.bindings[0].source_path = "   ".to_owned();
        assert!(bad_path.validate().is_err());

        let mut bad_mode = asset;
        bad_mode.bindings[0].mode = "InvalidMode".to_owned();
        assert!(bad_mode.validate().is_err());
    }
}
