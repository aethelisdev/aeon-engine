// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-axis Variant Set resolution (`Size x State`), typed exposed parameter values
//! ([`UiExposedPropValue`]), and `.aeuitemplate` validation errors.

use ae_plugin_api::{AssetGuid, EntityGuid, UiAssetHeaderError, UiExposedPropKind};
use ae_ui_core::reflection::UiPropertyValue;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Typed parameter value matching [`UiExposedPropKind`] (`Text`, `Bool`, `Int`, `Float`, `Color`,
/// `Enum`, `Asset`, `Slot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiExposedPropValue {
    /// Text string value.
    Text(String),
    /// Boolean flag value.
    Bool(bool),
    /// Signed 64-bit integer value.
    Int(i64),
    /// Finite single-precision float value.
    Float(f32),
    /// Linear RGBA color `[r, g, b, a]`.
    Color([f32; 4]),
    /// Variant name chosen from `UiExposedPropDef::enum_variants`.
    Enum(String),
    /// Persistent texture/font/template asset GUID.
    Asset(AssetGuid),
    /// Optional injected child entity GUID bound to a named `<Slot>`.
    Slot(Option<EntityGuid>),
}

impl UiExposedPropValue {
    /// Returns the runtime [`UiExposedPropKind`] discriminant of `self`.
    #[must_use]
    pub const fn kind(&self) -> UiExposedPropKind {
        match self {
            Self::Text(_) => UiExposedPropKind::Text,
            Self::Bool(_) => UiExposedPropKind::Bool,
            Self::Int(_) => UiExposedPropKind::Int,
            Self::Float(_) => UiExposedPropKind::Float,
            Self::Color(_) => UiExposedPropKind::Color,
            Self::Enum(_) => UiExposedPropKind::Enum,
            Self::Asset(_) => UiExposedPropKind::Asset,
            Self::Slot(_) => UiExposedPropKind::Slot,
        }
    }

    /// Returns `true` when float/color lanes are strictly finite (`!NaN`, `!inf`).
    #[must_use]
    pub fn is_finite_valid(&self) -> bool {
        match self {
            Self::Float(v) => v.is_finite(),
            Self::Color(c) => c.iter().all(|lane| lane.is_finite()),
            Self::Text(_)
            | Self::Bool(_)
            | Self::Int(_)
            | Self::Enum(_)
            | Self::Asset(_)
            | Self::Slot(_) => true,
        }
    }

    /// Converts scalar variants into a reflection [`UiPropertyValue`], resolving enum indices
    /// against `enum_variants`. Returns `None` cleanly for `Slot` (handled as child binding).
    #[must_use]
    pub fn to_property_value(&self, enum_variants: &[String]) -> Option<UiPropertyValue> {
        match self {
            Self::Text(s) => Some(UiPropertyValue::Text(s.clone())),
            Self::Bool(b) => Some(UiPropertyValue::Bool(*b)),
            Self::Int(i) => Some(UiPropertyValue::Int(*i)),
            Self::Float(f) => Some(UiPropertyValue::Float(*f)),
            Self::Color(c) => Some(UiPropertyValue::Color(*c)),
            Self::Enum(variant) => {
                let idx = enum_variants.iter().position(|v| v == variant).unwrap_or(0);
                Some(UiPropertyValue::Enum {
                    index: u32::try_from(idx).unwrap_or(0),
                    name: variant.clone(),
                })
            }
            Self::Asset(guid) => Some(UiPropertyValue::AssetGuid(*guid)),
            Self::Slot(_) => None,
        }
    }

    /// Encodes `self` into canonical JSON string persisted inside `UiExposedPropOverride`.
    pub fn to_json_string(&self) -> Result<String, UiTemplateError> {
        serde_json::to_string(self).map_err(|err| UiTemplateError::SerializationError {
            detail: err.to_string(),
        })
    }

    /// Decodes a canonical JSON string into [`UiExposedPropValue`], validating kind match when needed.
    pub fn from_json_str(
        json: &str,
        expected_kind: UiExposedPropKind,
    ) -> Result<Self, UiTemplateError> {
        let parsed: Self =
            serde_json::from_str(json).map_err(|err| UiTemplateError::SerializationError {
                detail: err.to_string(),
            })?;
        if parsed.kind() != expected_kind {
            return Err(UiTemplateError::ExposedPropKindMismatch {
                prop_name: String::new(),
                expected: expected_kind,
                found: parsed.kind(),
            });
        }
        if !parsed.is_finite_valid() {
            return Err(UiTemplateError::NonFiniteValue {
                context: "UiExposedPropValue".to_string(),
            });
        }
        Ok(parsed)
    }
}

/// Errors returned while validating, deserializing, or resolving `.aeuitemplate` assets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiTemplateError {
    /// Underlying asset header version or kind check failed.
    InvalidHeader(UiAssetHeaderError),
    /// Template lacked its declared `root_node_guid` node entry.
    MissingRootNode {
        /// Missing root entity GUID.
        root_guid: EntityGuid,
    },
    /// Template contained duplicate node GUID entries.
    DuplicateNodeGuid {
        /// Duplicate entity GUID.
        guid: EntityGuid,
    },
    /// Exposed property definition had empty name or duplicate name.
    InvalidExposedProp {
        /// Offending property name.
        prop_name: String,
        /// Reason validation rejected it.
        reason: &'static str,
    },
    /// Value kind did not match the declared exposed property kind.
    ExposedPropKindMismatch {
        /// Property name.
        prop_name: String,
        /// Expected kind from `.aeuitemplate`.
        expected: UiExposedPropKind,
        /// Provided value kind.
        found: UiExposedPropKind,
    },
    /// Enum exposed value did not match any declared `enum_variants`.
    InvalidEnumOption {
        /// Property name.
        prop_name: String,
        /// Rejected enum variant string.
        variant: String,
    },
    /// Variant axis or option selected on an instance does not exist in `UiVariantSet`.
    InvalidVariantSelection {
        /// Axis name (e.g. `"Size"`).
        axis: String,
        /// Rejected option value.
        option: String,
    },
    /// Floating-point field contained `NaN` or `+/-inf`.
    NonFiniteValue {
        /// Offending field or context description.
        context: String,
    },
    /// JSON serialization/deserialization failed.
    SerializationError {
        /// Parser/encoder error text.
        detail: String,
    },
}

impl From<UiAssetHeaderError> for UiTemplateError {
    fn from(err: UiAssetHeaderError) -> Self {
        Self::InvalidHeader(err)
    }
}

impl fmt::Display for UiTemplateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidHeader(err) => write!(f, "template header invalid: {err}"),
            Self::MissingRootNode { root_guid } => {
                write!(f, "template missing root node GUID {}", root_guid.0)
            }
            Self::DuplicateNodeGuid { guid } => {
                write!(f, "duplicate template node GUID {}", guid.0)
            }
            Self::InvalidExposedProp { prop_name, reason } => {
                write!(f, "invalid exposed prop '{prop_name}': {reason}")
            }
            Self::ExposedPropKindMismatch {
                prop_name,
                expected,
                found,
            } => write!(
                f,
                "exposed prop '{prop_name}' kind mismatch: expected {expected:?}, found {found:?}"
            ),
            Self::InvalidEnumOption { prop_name, variant } => {
                write!(f, "invalid enum variant '{variant}' on '{prop_name}'")
            }
            Self::InvalidVariantSelection { axis, option } => {
                write!(f, "invalid variant option '{option}' for axis '{axis}'")
            }
            Self::NonFiniteValue { context } => {
                write!(f, "rejected non-finite float value in {context}")
            }
            Self::SerializationError { detail } => {
                write!(f, "template JSON error: {detail}")
            }
        }
    }
}

/// Named variant dimension inside a [`UiVariantSet`] (e.g. `"Size"` or `"State"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiVariantAxis {
    /// Axis identifier (e.g. `"Size"`, `"State"`, `"Tone"`).
    pub name: String,
    /// Ordered list of valid option identifiers along this axis.
    pub options: Vec<String>,
    /// Default option selected when an instance omits this axis.
    pub default_option: String,
}

impl UiVariantAxis {
    /// Constructs a variant axis using `options[0]` (or `default_option`) as the default.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        options: Vec<String>,
        default_option: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            options,
            default_option: default_option.into(),
        }
    }
}

/// Single property mutation emitted when a [`UiVariantRule`] matches the active axes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiVariantPatchOp {
    /// Overrides a component property directly on one internal template node.
    SetNodeProperty {
        /// Target node GUID inside `UiTemplateAsset::nodes`.
        target_node_guid: EntityGuid,
        /// Target component type name (`"UiPanel"`, `"UiText"`, etc.).
        component_name: String,
        /// Target property field name (`"font_size"`, `"background_color"`, etc.).
        property_name: String,
        /// Value applied when the rule activates.
        value: UiPropertyValue,
    },
    /// Overrides the default value of a declared [`UiExposedPropDef`](super::UiExposedPropDef)
    /// (which in turn fans out to all bound targets unless overridden on the instance).
    SetExposedDefault {
        /// Name of the target exposed parameter.
        prop_name: String,
        /// Parameter default under this variant combination.
        value: UiExposedPropValue,
    },
}

/// Conditional patch rule active whenever all `(axis, option)` pairs in [`Self::conditions`] match.
///
/// Multi-axis cells (`conditions.len() >= 2`, e.g. `Size=Large` AND `State=Hover`) automatically
/// sort above single-axis rules (`conditions.len() == 1`) during variant resolution.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiVariantRule {
    /// Axis-value pairs required to activate this rule (`axis_name -> option_value`).
    pub conditions: BTreeMap<String, String>,
    /// Explicit tie-break priority when two rules match the same condition count.
    #[serde(default)]
    pub priority: i32,
    /// Ordered patches applied when active.
    pub patches: Vec<UiVariantPatchOp>,
}

/// Multi-axis variant matrix (`Size x State x ...`) packaged inside a `.aeuitemplate` asset.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiVariantSet {
    /// Orthogonal variant axes declared by the template.
    pub axes: Vec<UiVariantAxis>,
    /// Single-axis and compound multi-axis cell patch rules.
    pub rules: Vec<UiVariantRule>,
}

impl UiVariantSet {
    /// Resolves final `(axis -> option)` choices from template defaults, optional `variant_key`
    /// (`"Size=Large,State=Hover"`), and explicit `explicit_axes` map, rejecting unknown axes or options.
    pub fn resolve_selection(
        &self,
        variant_key: Option<&str>,
        explicit_axes: &BTreeMap<String, String>,
    ) -> Result<BTreeMap<String, String>, UiTemplateError> {
        let mut resolved = BTreeMap::new();
        for axis in &self.axes {
            resolved.insert(axis.name.clone(), axis.default_option.clone());
        }

        if let Some(raw_key) = variant_key {
            for pair in raw_key.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let Some((axis_name, option_val)) = pair.split_once('=') else {
                    return Err(UiTemplateError::InvalidVariantSelection {
                        axis: raw_key.to_string(),
                        option: pair.to_string(),
                    });
                };
                self.validate_axis_option(axis_name.trim(), option_val.trim())?;
                resolved.insert(axis_name.trim().to_string(), option_val.trim().to_string());
            }
        }

        for (axis_name, option_val) in explicit_axes {
            self.validate_axis_option(axis_name, option_val)?;
            resolved.insert(axis_name.clone(), option_val.clone());
        }

        Ok(resolved)
    }

    /// Returns matching [`UiVariantRule`] references sorted from lowest specificity (`conditions.len()`,
    /// `priority`) to highest so compound `Size x State` rules cleanly override single-axis rules.
    #[must_use]
    pub fn matching_rules<'a>(
        &'a self,
        selected_axes: &BTreeMap<String, String>,
    ) -> Vec<&'a UiVariantRule> {
        let mut matched: Vec<&UiVariantRule> = self
            .rules
            .iter()
            .filter(|rule| {
                rule.conditions
                    .iter()
                    .all(|(axis, req)| selected_axes.get(axis).is_some_and(|cur| cur == req))
            })
            .collect();
        matched.sort_by_key(|rule| (rule.conditions.len(), rule.priority));
        matched
    }

    fn validate_axis_option(&self, axis_name: &str, option: &str) -> Result<(), UiTemplateError> {
        let Some(axis) = self.axes.iter().find(|a| a.name == axis_name) else {
            return Err(UiTemplateError::InvalidVariantSelection {
                axis: axis_name.to_string(),
                option: option.to_string(),
            });
        };
        if !axis.options.iter().any(|opt| opt == option) {
            return Err(UiTemplateError::InvalidVariantSelection {
                axis: axis_name.to_string(),
                option: option.to_string(),
            });
        }
        Ok(())
    }
}
