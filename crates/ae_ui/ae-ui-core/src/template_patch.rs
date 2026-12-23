// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative primitive-composition patch protocol ([`UiTemplatePatch`]) emitted by dynamic
//! sandboxed WASM widgets without exposing arbitrary draw or measure FFI callbacks.
//!
//! State persistence across hot reloads reuses
//! [`UiWidgetStateEnvelope`](crate::reflection::UiWidgetStateEnvelope) directly.

use crate::reflection::UiPropertyValue;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Current wire schema version for [`UiTemplatePatch`] payloads.
pub const UI_TEMPLATE_PATCH_SCHEMA_VERSION: u32 = 1;

/// Maximum composition operations permitted inside one [`UiTemplatePatch`] update.
pub const MAX_TEMPLATE_PATCH_OPS: usize = 256;

/// Single declarative mutation applied onto an existing primitive UI subtree.
///
/// Restricts dynamic script/plugin widgets strictly to registered built-in primitives,
/// properties, classes, and text updates rather than arbitrary draw commands.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiTemplatePatchOp {
    /// Writes a typed reflected property onto `target_key`.
    SetProp {
        /// Key identifying the target node inside the widget's template subtree.
        target_key: String,
        /// Registered property name on the target widget.
        property: String,
        /// New typed property value.
        value: UiPropertyValue,
    },
    /// Updates visibility of `target_key`.
    SetVisible {
        /// Key identifying the target node.
        target_key: String,
        /// Whether the target node is visible.
        visible: bool,
    },
    /// Updates displayed UTF-8 text on `target_key`.
    SetText {
        /// Key identifying the target node.
        target_key: String,
        /// Replacement UTF-8 text.
        text: String,
    },
    /// Appends a stylesheet class onto `target_key`.
    AddClass {
        /// Key identifying the target node.
        target_key: String,
        /// Class identifier without leading `.`.
        class_name: String,
    },
    /// Removes a stylesheet class from `target_key`.
    RemoveClass {
        /// Key identifying the target node.
        target_key: String,
        /// Class identifier without leading `.`.
        class_name: String,
    },
    /// Removes all dynamic children under `target_key`.
    ClearChildren {
        /// Key identifying the parent container node.
        target_key: String,
    },
    /// Instantiates a registered built-in primitive widget under `parent_key`.
    SpawnPrimitive {
        /// Parent container key.
        parent_key: String,
        /// Unique child key inside this template instance.
        child_key: String,
        /// Built-in primitive widget type name (must appear in host allow-list).
        widget_type: String,
    },
}

/// Schema-versioned batch of [`UiTemplatePatchOp`] mutations returned by a composable widget.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTemplatePatch {
    /// Must equal [`UI_TEMPLATE_PATCH_SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Stable root template slot key receiving this patch batch.
    pub root_key: String,
    /// Ordered composition operations validated against host primitive allow-lists.
    pub ops: Vec<UiTemplatePatchOp>,
}

/// Validation or serialization error emitted while decoding/checking a [`UiTemplatePatch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiTemplatePatchError {
    /// Patch `schema_version` does not match [`UI_TEMPLATE_PATCH_SCHEMA_VERSION`].
    UnsupportedSchemaVersion {
        /// Received version number.
        found: u32,
        /// Supported version number.
        expected: u32,
    },
    /// Patch exceeded [`MAX_TEMPLATE_PATCH_OPS`].
    TooManyOperations {
        /// Operation count present in the patch.
        count: usize,
        /// Maximum permitted count.
        limit: usize,
    },
    /// Required root or target key was empty or whitespace-only.
    EmptyKey {
        /// Name of the empty key field.
        field: &'static str,
    },
    /// `SpawnPrimitive` requested a widget type outside the host primitive allow-list.
    DisallowedPrimitive {
        /// Unapproved widget type identifier.
        widget_type: String,
    },
    /// Property value contained non-finite floating-point lanes (`NaN` / `inf`).
    NonFinitePropertyValue {
        /// Property name carrying a non-finite float.
        property: String,
    },
    /// JSON serialization or deserialization failed.
    Json(String),
}

impl fmt::Display for UiTemplatePatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedSchemaVersion { found, expected } => {
                write!(
                    f,
                    "unsupported UiTemplatePatch schema version {found} (expected {expected})"
                )
            }
            Self::TooManyOperations { count, limit } => {
                write!(
                    f,
                    "UiTemplatePatch operation count {count} exceeds limit {limit}"
                )
            }
            Self::EmptyKey { field } => {
                write!(f, "UiTemplatePatch field '{field}' cannot be empty")
            }
            Self::DisallowedPrimitive { widget_type } => {
                write!(
                    f,
                    "UiTemplatePatch primitive '{widget_type}' is not in the host allow-list"
                )
            }
            Self::NonFinitePropertyValue { property } => {
                write!(
                    f,
                    "UiTemplatePatch property '{property}' contains a non-finite float"
                )
            }
            Self::Json(msg) => write!(f, "UiTemplatePatch JSON error: {msg}"),
        }
    }
}

impl std::error::Error for UiTemplatePatchError {}

impl UiTemplatePatch {
    /// Creates an empty schema-current patch targeting `root_key`.
    #[must_use]
    pub fn new(root_key: impl Into<String>) -> Self {
        Self {
            schema_version: UI_TEMPLATE_PATCH_SCHEMA_VERSION,
            root_key: root_key.into(),
            ops: Vec::new(),
        }
    }

    /// Validates schema version, op-count ceiling, non-empty keys, finite property values,
    /// and primitive allow-list membership.
    pub fn validate(&self, allowed_primitives: &[&str]) -> Result<(), UiTemplatePatchError> {
        if self.schema_version != UI_TEMPLATE_PATCH_SCHEMA_VERSION {
            return Err(UiTemplatePatchError::UnsupportedSchemaVersion {
                found: self.schema_version,
                expected: UI_TEMPLATE_PATCH_SCHEMA_VERSION,
            });
        }
        if self.root_key.trim().is_empty() {
            return Err(UiTemplatePatchError::EmptyKey { field: "root_key" });
        }
        if self.ops.len() > MAX_TEMPLATE_PATCH_OPS {
            return Err(UiTemplatePatchError::TooManyOperations {
                count: self.ops.len(),
                limit: MAX_TEMPLATE_PATCH_OPS,
            });
        }
        for op in &self.ops {
            validate_patch_op(op, allowed_primitives)?;
        }
        Ok(())
    }

    /// Encodes this patch as canonical JSON.
    pub fn to_json(&self) -> Result<String, UiTemplatePatchError> {
        serde_json::to_string(self).map_err(|e| UiTemplatePatchError::Json(e.to_string()))
    }

    /// Decodes a JSON payload and validates it against `allowed_primitives`.
    pub fn from_json_checked(
        json: &str,
        allowed_primitives: &[&str],
    ) -> Result<Self, UiTemplatePatchError> {
        let patch: Self =
            serde_json::from_str(json).map_err(|e| UiTemplatePatchError::Json(e.to_string()))?;
        patch.validate(allowed_primitives)?;
        Ok(patch)
    }
}

fn validate_non_empty(value: &str, field: &'static str) -> Result<(), UiTemplatePatchError> {
    if value.trim().is_empty() {
        return Err(UiTemplatePatchError::EmptyKey { field });
    }
    Ok(())
}

fn validate_patch_op(
    op: &UiTemplatePatchOp,
    allowed_primitives: &[&str],
) -> Result<(), UiTemplatePatchError> {
    match op {
        UiTemplatePatchOp::SetProp {
            target_key,
            property,
            value,
        } => {
            validate_non_empty(target_key, "target_key")?;
            validate_non_empty(property, "property")?;
            if !value.is_finite_valid() {
                return Err(UiTemplatePatchError::NonFinitePropertyValue {
                    property: property.clone(),
                });
            }
        }
        UiTemplatePatchOp::SetVisible { target_key, .. }
        | UiTemplatePatchOp::SetText { target_key, .. }
        | UiTemplatePatchOp::ClearChildren { target_key } => {
            validate_non_empty(target_key, "target_key")?;
        }
        UiTemplatePatchOp::AddClass {
            target_key,
            class_name,
        }
        | UiTemplatePatchOp::RemoveClass {
            target_key,
            class_name,
        } => {
            validate_non_empty(target_key, "target_key")?;
            validate_non_empty(class_name, "class_name")?;
        }
        UiTemplatePatchOp::SpawnPrimitive {
            parent_key,
            child_key,
            widget_type,
        } => {
            validate_non_empty(parent_key, "parent_key")?;
            validate_non_empty(child_key, "child_key")?;
            if !allowed_primitives.contains(&widget_type.as_str()) {
                return Err(UiTemplatePatchError::DisallowedPrimitive {
                    widget_type: widget_type.clone(),
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_template_patch_roundtrip_and_security_rejections() {
        let allowed = &["UiPanel", "UiText", "UiButton"];
        let mut patch = UiTemplatePatch::new("root");
        patch.ops.push(UiTemplatePatchOp::SpawnPrimitive {
            parent_key: "root".to_string(),
            child_key: "lbl".to_string(),
            widget_type: "UiText".to_string(),
        });
        patch.ops.push(UiTemplatePatchOp::SetProp {
            target_key: "lbl".to_string(),
            property: "font_size".to_string(),
            value: UiPropertyValue::Float(18.0),
        });
        let json = patch.to_json().expect("serialize patch");
        let decoded = UiTemplatePatch::from_json_checked(&json, allowed).expect("valid patch");
        assert_eq!(decoded, patch);

        // Disallowed primitive must be rejected.
        let mut bad_prim = UiTemplatePatch::new("root");
        bad_prim.ops.push(UiTemplatePatchOp::SpawnPrimitive {
            parent_key: "root".to_string(),
            child_key: "x".to_string(),
            widget_type: "RawCanvasDraw".to_string(),
        });
        assert!(matches!(
            bad_prim.validate(allowed),
            Err(UiTemplatePatchError::DisallowedPrimitive { .. })
        ));

        // Schema mismatch and excessive op count must be rejected.
        let wrong_ver = UiTemplatePatch {
            schema_version: 99,
            root_key: "root".to_string(),
            ops: Vec::new(),
        };
        assert!(matches!(
            wrong_ver.validate(allowed),
            Err(UiTemplatePatchError::UnsupportedSchemaVersion {
                found: 99,
                expected: 1
            })
        ));

        let mut too_many = UiTemplatePatch::new("root");
        for i in 0..=MAX_TEMPLATE_PATCH_OPS {
            too_many.ops.push(UiTemplatePatchOp::SetVisible {
                target_key: format!("n{i}"),
                visible: true,
            });
        }
        assert!(matches!(
            too_many.validate(allowed),
            Err(UiTemplatePatchError::TooManyOperations { .. })
        ));

        // Non-finite float property rejected.
        let mut nan_patch = UiTemplatePatch::new("root");
        nan_patch.ops.push(UiTemplatePatchOp::SetProp {
            target_key: "lbl".to_string(),
            property: "font_size".to_string(),
            value: UiPropertyValue::Float(f32::NAN),
        });
        assert!(matches!(
            nan_patch.validate(allowed),
            Err(UiTemplatePatchError::NonFinitePropertyValue { .. })
        ));
    }
}
