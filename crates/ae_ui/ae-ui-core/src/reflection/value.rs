// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Typed property values ([`UiPropertyValue`]), value kinds, finiteness/equality helpers,
//! and unified reflection/registration error types.

use ae_ecs::Entity;
use ae_plugin_api::{AssetGuid, EntityGuid};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Runtime type discriminator for a reflected UI property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiPropertyKind {
    /// Boolean flag (`bool`).
    Bool,
    /// Signed 64-bit integer (`i64`).
    Int,
    /// Single-precision floating-point scalar (`f32`).
    Float,
    /// Owned UTF-8 string (`String`).
    Text,
    /// Linear RGBA color `[r, g, b, a]`.
    Color,
    /// Two-dimensional vector `[x, y]`.
    Vec2,
    /// Persistent asset GUID (`AssetGuid`).
    AssetGuid,
    /// Persistent entity GUID (`EntityGuid`).
    EntityGuid,
    /// Named discrete enum variant (`index` + `name`).
    Enum,
}

/// Boxed strongly typed value exchanged across property reflection, MVVM bindings, keyframes,
/// and declarative Inspector controls.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiPropertyValue {
    /// Boolean property value.
    Bool(bool),
    /// Signed 64-bit integer property value.
    Int(i64),
    /// Finite `f32` property value.
    Float(f32),
    /// Owned UTF-8 text property value.
    Text(String),
    /// Linear RGBA color `[r, g, b, a]`.
    Color([f32; 4]),
    /// 2D vector `[x, y]`.
    Vec2([f32; 2]),
    /// Persistent texture/font/template asset GUID.
    AssetGuid(AssetGuid),
    /// Persistent target entity GUID.
    EntityGuid(EntityGuid),
    /// Discrete enum variant identified by variant name (and optional ordinal index).
    Enum {
        /// Variant ordinal index matching descriptor `enum_variants` order.
        index: u32,
        /// Canonical variant identifier string.
        name: String,
    },
}

impl UiPropertyValue {
    /// Returns the runtime [`UiPropertyKind`] of this value.
    #[must_use]
    pub const fn kind(&self) -> UiPropertyKind {
        match self {
            Self::Bool(_) => UiPropertyKind::Bool,
            Self::Int(_) => UiPropertyKind::Int,
            Self::Float(_) => UiPropertyKind::Float,
            Self::Text(_) => UiPropertyKind::Text,
            Self::Color(_) => UiPropertyKind::Color,
            Self::Vec2(_) => UiPropertyKind::Vec2,
            Self::AssetGuid(_) => UiPropertyKind::AssetGuid,
            Self::EntityGuid(_) => UiPropertyKind::EntityGuid,
            Self::Enum { .. } => UiPropertyKind::Enum,
        }
    }

    /// Returns `true` when all scalar floating-point lanes inside `self` are strictly finite.
    #[must_use]
    pub fn is_finite_valid(&self) -> bool {
        match self {
            Self::Float(v) => v.is_finite(),
            Self::Color(c) => c.iter().all(|v| v.is_finite()),
            Self::Vec2(v) => v.iter().all(|c| c.is_finite()),
            Self::Bool(_)
            | Self::Int(_)
            | Self::Text(_)
            | Self::AssetGuid(_)
            | Self::EntityGuid(_)
            | Self::Enum { .. } => true,
        }
    }

    /// Compares two values for semantic equivalence using `1e-5` tolerance on floats so
    /// two-way binding loops suppress no-op floating-point jitter.
    #[must_use]
    pub fn approx_eq(&self, other: &Self) -> bool {
        const EPS: f32 = 1e-5;
        match (self, other) {
            (Self::Bool(a), Self::Bool(b)) => a == b,
            (Self::Int(a), Self::Int(b)) => a == b,
            (Self::Float(a), Self::Float(b)) => {
                a.is_finite() && b.is_finite() && (a - b).abs() <= EPS
            }
            (Self::Text(a), Self::Text(b)) => a == b,
            (Self::Color(a), Self::Color(b)) => a
                .iter()
                .zip(b.iter())
                .all(|(x, y)| x.is_finite() && y.is_finite() && (x - y).abs() <= EPS),
            (Self::Vec2(a), Self::Vec2(b)) => a
                .iter()
                .zip(b.iter())
                .all(|(x, y)| x.is_finite() && y.is_finite() && (x - y).abs() <= EPS),
            (Self::AssetGuid(a), Self::AssetGuid(b)) => a == b,
            (Self::EntityGuid(a), Self::EntityGuid(b)) => a == b,
            (
                Self::Enum {
                    index: ia,
                    name: na,
                },
                Self::Enum {
                    index: ib,
                    name: nb,
                },
            ) => ia == ib && na == nb,
            _ => false,
        }
    }
}

/// Errors emitted by property reads, validated property writes, and widget state serialization.
#[derive(Debug, Clone, PartialEq)]
pub enum UiReflectionError {
    /// Referenced widget type name is not registered in [`UiWidgetRegistry`](super::UiWidgetRegistry).
    UnknownWidgetType {
        /// Requested widget type identifier.
        widget: String,
    },
    /// Property name does not exist on the target widget descriptor table.
    UnknownProperty {
        /// Target widget type identifier.
        widget: &'static str,
        /// Unrecognized property key.
        property: String,
    },
    /// Attempted to mutate a property marked `read_only = true`.
    ReadOnlyProperty {
        /// Target widget type identifier.
        widget: &'static str,
        /// Read-only property key.
        property: String,
    },
    /// Supplied [`UiPropertyValue`] kind did not match descriptor [`UiPropertyKind`].
    TypeMismatch {
        /// Target property key.
        property: String,
        /// Expected property kind from descriptor.
        expected: UiPropertyKind,
        /// Provided runtime value kind.
        found: UiPropertyKind,
    },
    /// Supplied floating-point property value contained `NaN` or `+/-inf`.
    NonFiniteValue {
        /// Target property key.
        property: String,
    },
    /// Numeric value fell outside descriptor inclusive `[min, max]` bounds.
    OutOfRange {
        /// Target property key.
        property: String,
        /// Inclusive minimum allowed bound.
        min: f64,
        /// Inclusive maximum allowed bound.
        max: f64,
        /// Rejected input value.
        value: f64,
    },
    /// Enum variant name or ordinal index was invalid for the descriptor's variant list.
    InvalidEnumVariant {
        /// Target property key.
        property: String,
        /// Rejected variant name.
        variant: String,
    },
    /// Formatted string property failed domain syntax parsing (e.g. malformed hex color).
    InvalidValueFormat {
        /// Target property key.
        property: String,
        /// Human-readable parse error explanation.
        detail: String,
    },
    /// Target ECS entity lacked the requested widget component.
    EntityMissingWidget {
        /// Target entity ID.
        entity: Entity,
        /// Missing widget component type identifier.
        widget: &'static str,
    },
    /// JSON serialization/deserialization failed while snapshotting or restoring widget state.
    StateSerializationFailed {
        /// Target widget type identifier.
        widget: String,
        /// Underlying JSON error message.
        detail: String,
    },
    /// Saved snapshot `schema_version` mismatched the registered widget version.
    InvalidStateSchemaVersion {
        /// Target widget type identifier.
        widget: String,
        /// Expected schema version registered on the runtime build.
        expected: u32,
        /// Schema version carried inside the snapshot envelope.
        found: u32,
    },
}

impl fmt::Display for UiReflectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownWidgetType { widget } => write!(f, "unknown UI widget type '{widget}'"),
            Self::UnknownProperty { widget, property } => {
                write!(f, "unknown property '{property}' on widget '{widget}'")
            }
            Self::ReadOnlyProperty { widget, property } => {
                write!(f, "property '{property}' on widget '{widget}' is read-only")
            }
            Self::TypeMismatch {
                property,
                expected,
                found,
            } => write!(
                f,
                "type mismatch for property '{property}': expected {expected:?}, found {found:?}"
            ),
            Self::NonFiniteValue { property } => {
                write!(
                    f,
                    "non-finite float value rejected for property '{property}'"
                )
            }
            Self::OutOfRange {
                property,
                min,
                max,
                value,
            } => write!(
                f,
                "value {value} out of range [{min}, {max}] for property '{property}'"
            ),
            Self::InvalidEnumVariant { property, variant } => {
                write!(
                    f,
                    "invalid enum variant '{variant}' for property '{property}'"
                )
            }
            Self::InvalidValueFormat { property, detail } => {
                write!(
                    f,
                    "invalid value format for property '{property}': {detail}"
                )
            }
            Self::EntityMissingWidget { entity, widget } => write!(
                f,
                "entity {} does not hold widget component '{widget}'",
                entity.to_bits().get()
            ),
            Self::StateSerializationFailed { widget, detail } => {
                write!(f, "state serialization failed for '{widget}': {detail}")
            }
            Self::InvalidStateSchemaVersion {
                widget,
                expected,
                found,
            } => write!(
                f,
                "schema version mismatch for '{widget}': expected v{expected}, found v{found}"
            ),
        }
    }
}

/// Parses a 128-bit asset or entity GUID from `asset:<hex>`, `entity:<hex>`, `0x<hex>`, or
/// plain decimal notation.
///
/// Rejects empty strings, negative signs, non-hex/non-digit characters, and `u128` overflow by
/// returning `None`.
#[must_use]
pub fn parse_guid_u128(raw: &str) -> Option<u128> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(hex) = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
    {
        return (!hex.is_empty())
            .then(|| u128::from_str_radix(hex, 16).ok())
            .flatten();
    }
    if let Some((_, hex)) = trimmed.split_once(':') {
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("asset:") || lower.starts_with("entity:") {
            let clean = hex.trim();
            return (!clean.is_empty())
                .then(|| u128::from_str_radix(clean, 16).ok())
                .flatten();
        }
        return None;
    }
    trimmed.parse::<u128>().ok()
}

#[cfg(test)]
mod tests {
    use super::parse_guid_u128;

    #[test]
    fn parse_guid_u128_accepts_prefixes_and_rejects_malformed() {
        assert_eq!(parse_guid_u128("0x1a2b"), Some(0x1a2b));
        assert_eq!(parse_guid_u128("0XFF"), Some(0xff));
        assert_eq!(parse_guid_u128("asset:0000cafe"), Some(0xcafe));
        assert_eq!(parse_guid_u128("entity:deadbeef"), Some(0xdead_beef));
        assert_eq!(parse_guid_u128("42"), Some(42));
        assert_eq!(parse_guid_u128(""), None);
        assert_eq!(parse_guid_u128("0x"), None);
        assert_eq!(parse_guid_u128("asset:"), None);
        assert_eq!(parse_guid_u128("other:1234"), None);
        assert_eq!(parse_guid_u128("-1"), None);
        assert_eq!(parse_guid_u128("0xnothex"), None);
        assert_eq!(
            parse_guid_u128("99999999999999999999999999999999999999999"),
            None
        );
    }
}
