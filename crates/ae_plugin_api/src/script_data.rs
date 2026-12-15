// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure serializable `.aedata` shared data asset schema types and validation rules.
//!
//! Decouples typed read-only gameplay tables (items, weapon stats, dialogue configs, tuning curves)
//! from filesystem, compression, and scripting runtime specifics so game plugins, assets, worlds,
//! and worker threads share a single canonical representation.

use crate::components::ScriptPropertyValue;
use crate::identity::EntityGuid;
use core::fmt::{self, Display};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Current schema format version stored inside serialized `.aedata` assets.
pub const SCRIPT_DATA_FORMAT_VERSION: u32 = 1;

/// Canonical filename extension (without leading dot) for shared script data assets.
pub const SCRIPT_DATA_EXTENSION: &str = "aedata";

/// Maximum permitted nesting depth for [`ScriptDataValue::List`] values to guard decoders
/// against pathological stack recursion.
pub const MAX_SCRIPT_DATA_LIST_DEPTH: usize = 8;

/// Validation failures returned when constructing, decoding, or mutating a [`ScriptDataAsset`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptDataValidationError {
    /// A `.aedata` asset declared an unsupported future `format_version`.
    UnsupportedVersion {
        /// Version encoded inside the asset payload.
        found: u32,
        /// Highest schema version supported by this engine build.
        max_supported: u32,
    },
    /// Schema name was empty or contained only ASCII whitespace.
    EmptySchemaName,
    /// A field key inside [`ScriptDataAsset::fields`] was empty or whitespace-only.
    EmptyKey,
    /// A floating-point scalar, vector component, or color channel contained `NaN` or `±Infinity`.
    NonFiniteFloat {
        /// Key naming the offending field.
        key: String,
    },
    /// Nested [`ScriptDataValue::List`] recursion exceeded [`MAX_SCRIPT_DATA_LIST_DEPTH`].
    ListDepthExceeded {
        /// Key naming the offending field.
        key: String,
        /// Maximum allowed nesting depth.
        max_depth: usize,
    },
}

impl Display for ScriptDataValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion {
                found,
                max_supported,
            } => write!(
                f,
                "Unsupported .aedata schema version {found} (max supported {max_supported})"
            ),
            Self::EmptySchemaName => write!(f, ".aedata schema_name cannot be empty"),
            Self::EmptyKey => write!(f, ".aedata field key cannot be empty"),
            Self::NonFiniteFloat { key } => {
                write!(f, ".aedata field '{key}' contains non-finite float values")
            }
            Self::ListDepthExceeded { key, max_depth } => write!(
                f,
                ".aedata field '{key}' exceeded maximum list nesting depth ({max_depth})"
            ),
        }
    }
}

impl core::error::Error for ScriptDataValidationError {}

/// Typed, immutable-friendly field value stored inside a [`ScriptDataAsset`] (`.aedata`).
///
/// Superset of Inspector override values ([`ScriptPropertyValue`]) with UTF-8 strings and nested
/// ordered arrays suitable for shared gameplay databases.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ScriptDataValue {
    /// Boolean flag value.
    Bool(bool),
    /// Signed 64-bit integer value.
    Int(i64),
    /// Single-precision floating-point scalar (must be finite).
    Float(f32),
    /// Arbitrary UTF-8 string (item titles, localization keys, tags).
    String(String),
    /// 3D vector (`[x, y, z]`, all components must be finite).
    Vec3([f32; 3]),
    /// RGBA color tuple (`[r, g, b, a]`, all channels must be finite).
    ColorRgba([f32; 4]),
    /// Normalized virtual asset path (model, texture, audio, prefab, shader, or nested `.aedata`).
    AssetPath(String),
    /// Persistent entity GUID reference.
    EntityGuid(EntityGuid),
    /// Homogeneous or heterogeneous nested list of values (bounded to [`MAX_SCRIPT_DATA_LIST_DEPTH`]).
    List(Vec<ScriptDataValue>),
}

impl ScriptDataValue {
    /// Returns the boolean payload if this value is [`Self::Bool`].
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the integer payload if this value is [`Self::Int`].
    #[must_use]
    pub const fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the float payload if this value is [`Self::Float`], promoting [`Self::Int`] lossily
    /// only when strictly matched as [`Self::Float`].
    #[must_use]
    pub const fn as_f32(&self) -> Option<f32> {
        match self {
            Self::Float(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns the string slice if this value is [`Self::String`] or [`Self::AssetPath`].
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) | Self::AssetPath(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns `[x, y, z]` if this value is [`Self::Vec3`].
    #[must_use]
    pub const fn as_vec3(&self) -> Option<[f32; 3]> {
        match self {
            Self::Vec3(v) => Some(*v),
            _ => None,
        }
    }

    /// Returns `[r, g, b, a]` if this value is [`Self::ColorRgba`].
    #[must_use]
    pub const fn as_color_rgba(&self) -> Option<[f32; 4]> {
        match self {
            Self::ColorRgba(c) => Some(*c),
            _ => None,
        }
    }

    /// Returns the virtual asset path slice if this value is [`Self::AssetPath`].
    #[must_use]
    pub fn as_asset_path(&self) -> Option<&str> {
        match self {
            Self::AssetPath(p) => Some(p.as_str()),
            _ => None,
        }
    }

    /// Returns the [`EntityGuid`] if this value is [`Self::EntityGuid`].
    #[must_use]
    pub const fn as_entity_guid(&self) -> Option<EntityGuid> {
        match self {
            Self::EntityGuid(g) => Some(*g),
            _ => None,
        }
    }

    /// Returns the element slice if this value is [`Self::List`].
    #[must_use]
    pub fn as_list(&self) -> Option<&[ScriptDataValue]> {
        match self {
            Self::List(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    /// Converts compatible primitive or asset values into a [`ScriptPropertyValue`].
    ///
    /// Returns `None` for [`Self::String`] and [`Self::List`] because script entity overrides do
    /// not carry heap strings or arbitrary arrays across the fixed C-ABI snapshot boundary.
    #[must_use]
    pub fn to_script_property(&self) -> Option<ScriptPropertyValue> {
        match self {
            Self::Bool(v) => Some(ScriptPropertyValue::Bool(*v)),
            Self::Int(v) => Some(ScriptPropertyValue::Int(*v)),
            Self::Float(v) => Some(ScriptPropertyValue::Float(*v)),
            Self::Vec3(v) => Some(ScriptPropertyValue::Vec3(*v)),
            Self::ColorRgba(c) => Some(ScriptPropertyValue::ColorRgba(*c)),
            Self::AssetPath(p) => Some(ScriptPropertyValue::AssetPath(p.clone())),
            Self::EntityGuid(g) => Some(ScriptPropertyValue::EntityGuid(*g)),
            Self::String(_) | Self::List(_) => None,
        }
    }

    /// Validates float finiteness and nested list depth bounds for a single field entry.
    fn validate(&self, key: &str, depth: usize) -> Result<(), ScriptDataValidationError> {
        match self {
            Self::Float(v) if !v.is_finite() => Err(ScriptDataValidationError::NonFiniteFloat {
                key: key.to_string(),
            }),
            Self::Vec3(v) if !v.iter().all(|c| c.is_finite()) => {
                Err(ScriptDataValidationError::NonFiniteFloat {
                    key: key.to_string(),
                })
            }
            Self::ColorRgba(c) if !c.iter().all(|ch| ch.is_finite()) => {
                Err(ScriptDataValidationError::NonFiniteFloat {
                    key: key.to_string(),
                })
            }
            Self::List(items) => {
                if depth >= MAX_SCRIPT_DATA_LIST_DEPTH {
                    return Err(ScriptDataValidationError::ListDepthExceeded {
                        key: key.to_string(),
                        max_depth: MAX_SCRIPT_DATA_LIST_DEPTH,
                    });
                }
                for item in items {
                    item.validate(key, depth + 1)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn remap_entity_guids(&mut self, remap: &HashMap<EntityGuid, EntityGuid>) {
        match self {
            Self::EntityGuid(guid) => {
                if let Some(&updated) = remap.get(guid) {
                    *guid = updated;
                }
            }
            Self::List(items) => {
                for item in items {
                    item.remap_entity_guids(remap);
                }
            }
            _ => {}
        }
    }
}

impl From<&ScriptPropertyValue> for ScriptDataValue {
    fn from(value: &ScriptPropertyValue) -> Self {
        match value {
            ScriptPropertyValue::Bool(v) => Self::Bool(*v),
            ScriptPropertyValue::Int(v) => Self::Int(*v),
            ScriptPropertyValue::Float(v) => Self::Float(*v),
            ScriptPropertyValue::Vec3(v) => Self::Vec3(*v),
            ScriptPropertyValue::ColorRgba(c) => Self::ColorRgba(*c),
            ScriptPropertyValue::EntityGuid(g) => Self::EntityGuid(*g),
            ScriptPropertyValue::AssetPath(p) => Self::AssetPath(p.clone()),
            ScriptPropertyValue::Enum { selected } => Self::Int(i64::from(*selected)),
        }
    }
}

/// Shared, structured gameplay configuration asset persisted in `.aedata` files (`Content/`).
///
/// Loaded once into an `Arc<ScriptDataAsset>` read cache and shared across all entities and
/// parallel scripting workers without per-entity heap copies.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptDataAsset {
    /// Format revision validated on load.
    pub format_version: u32,
    /// Logical schema identifier displayed in Inspector and queried by scripts (e.g. `"WeaponStats"`).
    pub schema_name: String,
    /// Deterministic sorted map of typed fields (`field_name -> value`).
    pub fields: BTreeMap<String, ScriptDataValue>,
}

impl Default for ScriptDataAsset {
    fn default() -> Self {
        Self::new("GenericData")
    }
}

impl ScriptDataAsset {
    /// Creates an empty [`ScriptDataAsset`] tagged with `schema_name` and current format version.
    #[must_use]
    pub fn new(schema_name: impl Into<String>) -> Self {
        Self {
            format_version: SCRIPT_DATA_FORMAT_VERSION,
            schema_name: schema_name.into(),
            fields: BTreeMap::new(),
        }
    }

    /// Builder-style helper inserting or overwriting a typed field entry.
    #[must_use]
    pub fn with_field(mut self, key: impl Into<String>, value: ScriptDataValue) -> Self {
        self.fields.insert(key.into(), value);
        self
    }

    /// Inserts or replaces field `key` with `value`, returning any previous value.
    pub fn set(
        &mut self,
        key: impl Into<String>,
        value: ScriptDataValue,
    ) -> Option<ScriptDataValue> {
        self.fields.insert(key.into(), value)
    }

    /// Removes field `key` if present.
    pub fn remove(&mut self, key: &str) -> Option<ScriptDataValue> {
        self.fields.remove(key)
    }

    /// Returns an immutable reference to field `key` if present.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&ScriptDataValue> {
        self.fields.get(key)
    }

    /// Returns a boolean field value if present and matching [`ScriptDataValue::Bool`].
    #[must_use]
    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(ScriptDataValue::as_bool)
    }

    /// Returns a signed 64-bit integer field value if present and matching [`ScriptDataValue::Int`].
    #[must_use]
    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.get(key).and_then(ScriptDataValue::as_i64)
    }

    /// Returns a float field value if present and matching [`ScriptDataValue::Float`].
    #[must_use]
    pub fn get_f32(&self, key: &str) -> Option<f32> {
        self.get(key).and_then(ScriptDataValue::as_f32)
    }

    /// Returns a string slice for [`ScriptDataValue::String`] or [`ScriptDataValue::AssetPath`].
    #[must_use]
    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(ScriptDataValue::as_str)
    }

    /// Returns a `[x, y, z]` vector field value if present and matching [`ScriptDataValue::Vec3`].
    #[must_use]
    pub fn get_vec3(&self, key: &str) -> Option<[f32; 3]> {
        self.get(key).and_then(ScriptDataValue::as_vec3)
    }

    /// Returns an `[r, g, b, a]` color field value if present and matching [`ScriptDataValue::ColorRgba`].
    #[must_use]
    pub fn get_color_rgba(&self, key: &str) -> Option<[f32; 4]> {
        self.get(key).and_then(ScriptDataValue::as_color_rgba)
    }

    /// Returns a virtual asset path string slice if present and matching [`ScriptDataValue::AssetPath`].
    #[must_use]
    pub fn get_asset_path(&self, key: &str) -> Option<&str> {
        self.get(key).and_then(ScriptDataValue::as_asset_path)
    }

    /// Returns an [`EntityGuid`] field value if present and matching [`ScriptDataValue::EntityGuid`].
    #[must_use]
    pub fn get_entity_guid(&self, key: &str) -> Option<EntityGuid> {
        self.get(key).and_then(ScriptDataValue::as_entity_guid)
    }

    /// Returns a nested list slice if present and matching [`ScriptDataValue::List`].
    #[must_use]
    pub fn get_list(&self, key: &str) -> Option<&[ScriptDataValue]> {
        self.get(key).and_then(ScriptDataValue::as_list)
    }

    /// Validates structural invariants before persisting or inserting into a shared cache:
    /// checks format version bounds, non-empty schema name & field keys, float finiteness,
    /// and maximum list nesting depth.
    ///
    /// # Errors
    /// Returns [`ScriptDataValidationError`] describing the first invariant violated.
    pub fn validate(&self) -> Result<(), ScriptDataValidationError> {
        if self.format_version == 0 || self.format_version > SCRIPT_DATA_FORMAT_VERSION {
            return Err(ScriptDataValidationError::UnsupportedVersion {
                found: self.format_version,
                max_supported: SCRIPT_DATA_FORMAT_VERSION,
            });
        }
        if self.schema_name.trim().is_empty() {
            return Err(ScriptDataValidationError::EmptySchemaName);
        }
        for (key, value) in &self.fields {
            if key.trim().is_empty() {
                return Err(ScriptDataValidationError::EmptyKey);
            }
            value.validate(key, 0)?;
        }
        Ok(())
    }

    /// Rewrites all [`ScriptDataValue::EntityGuid`] entries (including nested lists) matching keys in `remap`.
    pub fn remap_entity_guids(&mut self, remap: &HashMap<EntityGuid, EntityGuid>) {
        for value in self.fields.values_mut() {
            value.remap_entity_guids(remap);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_script_data_asset_typed_access_and_property_interop() {
        let target_guid = EntityGuid::from_raw(0xABCD_EF01_2345_6789);
        let asset = ScriptDataAsset::new("WeaponStats")
            .with_field("automatic", ScriptDataValue::Bool(true))
            .with_field("damage", ScriptDataValue::Float(42.5))
            .with_field("magazine", ScriptDataValue::Int(30))
            .with_field("label", ScriptDataValue::String("Pulse Rifle".to_string()))
            .with_field("recoil", ScriptDataValue::Vec3([0.1, 1.5, -0.3]))
            .with_field(
                "muzzle_tint",
                ScriptDataValue::ColorRgba([1.0, 0.8, 0.2, 1.0]),
            )
            .with_field(
                "fire_sfx",
                ScriptDataValue::AssetPath("Content/Audio/rifle.wav".to_string()),
            )
            .with_field("owner", ScriptDataValue::EntityGuid(target_guid))
            .with_field(
                "tiers",
                ScriptDataValue::List(vec![ScriptDataValue::Int(1), ScriptDataValue::Int(2)]),
            );

        assert!(asset.validate().is_ok());
        assert_eq!(asset.get_bool("automatic"), Some(true));
        assert_eq!(asset.get_f32("damage"), Some(42.5));
        assert_eq!(asset.get_i64("magazine"), Some(30));
        assert_eq!(asset.get_str("label"), Some("Pulse Rifle"));
        assert_eq!(asset.get_vec3("recoil"), Some([0.1, 1.5, -0.3]));
        assert_eq!(
            asset.get_color_rgba("muzzle_tint"),
            Some([1.0, 0.8, 0.2, 1.0])
        );
        assert_eq!(
            asset.get_asset_path("fire_sfx"),
            Some("Content/Audio/rifle.wav")
        );
        assert_eq!(asset.get_entity_guid("owner"), Some(target_guid));
        assert_eq!(asset.get_list("tiers").map(<[_]>::len), Some(2));

        assert_eq!(
            asset
                .get("damage")
                .and_then(ScriptDataValue::to_script_property),
            Some(ScriptPropertyValue::Float(42.5))
        );
        assert_eq!(
            asset
                .get("label")
                .and_then(ScriptDataValue::to_script_property),
            None
        );

        let converted = ScriptDataValue::from(&ScriptPropertyValue::Enum { selected: 3 });
        assert_eq!(converted, ScriptDataValue::Int(3));
    }

    #[test]
    fn test_script_data_asset_rejects_invalid_versions_keys_nan_and_deep_lists() {
        let mut bad_ver = ScriptDataAsset::new("LootTable");
        bad_ver.format_version = 999;
        assert_eq!(
            bad_ver.validate(),
            Err(ScriptDataValidationError::UnsupportedVersion {
                found: 999,
                max_supported: SCRIPT_DATA_FORMAT_VERSION,
            })
        );

        let bad_schema = ScriptDataAsset::new("   ");
        assert_eq!(
            bad_schema.validate(),
            Err(ScriptDataValidationError::EmptySchemaName)
        );

        let bad_key = ScriptDataAsset::new("Stats").with_field("  ", ScriptDataValue::Int(1));
        assert_eq!(bad_key.validate(), Err(ScriptDataValidationError::EmptyKey));

        let bad_nan = ScriptDataAsset::new("Stats")
            .with_field("offset", ScriptDataValue::Vec3([0.0, f32::NAN, 1.0]));
        assert_eq!(
            bad_nan.validate(),
            Err(ScriptDataValidationError::NonFiniteFloat {
                key: "offset".to_string(),
            })
        );

        let mut nested = ScriptDataValue::Int(1);
        for _ in 0..=MAX_SCRIPT_DATA_LIST_DEPTH {
            nested = ScriptDataValue::List(vec![nested]);
        }
        let bad_depth = ScriptDataAsset::new("Deep").with_field("chain", nested);
        assert_eq!(
            bad_depth.validate(),
            Err(ScriptDataValidationError::ListDepthExceeded {
                key: "chain".to_string(),
                max_depth: MAX_SCRIPT_DATA_LIST_DEPTH,
            })
        );
    }

    #[test]
    fn test_script_data_asset_remaps_nested_entity_guids() {
        let old_a = EntityGuid::from_raw(10);
        let new_a = EntityGuid::from_raw(20);
        let untouched = EntityGuid::from_raw(30);

        let mut asset = ScriptDataAsset::new("Encounter").with_field(
            "waypoints",
            ScriptDataValue::List(vec![
                ScriptDataValue::EntityGuid(old_a),
                ScriptDataValue::EntityGuid(untouched),
            ]),
        );

        let mut remap = HashMap::new();
        remap.insert(old_a, new_a);
        asset.remap_entity_guids(&remap);

        assert_eq!(
            asset.get_list("waypoints"),
            Some(
                [
                    ScriptDataValue::EntityGuid(new_a),
                    ScriptDataValue::EntityGuid(untouched),
                ]
                .as_slice()
            )
        );
    }
}
