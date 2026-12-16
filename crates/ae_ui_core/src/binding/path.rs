// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Parsed, validated ViewModel property path ([`UiPropertyPath`]) supporting dot-separated fields
//! and zero-based collection index selectors (`"inventory[3].title"`).

use super::diagnostics::UiBindingError;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Single validated navigation step along a [`UiPropertyPath`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiPathSegment {
    /// Named property lookup (e.g. `"health"`, `"count"`).
    Field(String),
    /// Named collection lookup followed by zero-based item index (e.g. `"items[2]"`).
    IndexedField {
        /// Field name holding the [`UiObservableCollection`](super::UiObservableCollection).
        field: String,
        /// Zero-based item offset.
        index: usize,
    },
}

/// Validated ViewModel property path (`"player.health"`, `"inventory[0].title"`, `"items.count"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UiPropertyPath {
    raw: String,
    segments: Vec<UiPathSegment>,
}

impl UiPropertyPath {
    /// Parses `path` into normalized [`UiPathSegment`]s, rejecting empty, dangling-dot, or
    /// malformed bracket expressions.
    pub fn parse(path: &str) -> Result<Self, UiBindingError> {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            return Err(UiBindingError::InvalidPath {
                input: path.to_string(),
                reason: "path cannot be empty",
            });
        }

        let mut segments = Vec::new();
        for part in trimmed.split('.') {
            if part.is_empty() {
                return Err(UiBindingError::InvalidPath {
                    input: path.to_string(),
                    reason: "empty path segment around '.'",
                });
            }
            segments.push(parse_single_segment(part, path)?);
        }

        Ok(Self {
            raw: trimmed.to_string(),
            segments,
        })
    }

    /// Returns the trimmed canonical path text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.raw
    }

    /// Returns parsed navigation segments.
    #[must_use]
    pub fn segments(&self) -> &[UiPathSegment] {
        &self.segments
    }

    /// Returns the top-level root property key (`segments[0]`) used for dirty matching.
    #[must_use]
    pub fn root_key(&self) -> &str {
        match &self.segments[0] {
            UiPathSegment::Field(name) | UiPathSegment::IndexedField { field: name, .. } => name,
        }
    }
}

impl fmt::Display for UiPropertyPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.raw)
    }
}

fn parse_single_segment(part: &str, full_path: &str) -> Result<UiPathSegment, UiBindingError> {
    let Some(open_bracket) = part.find('[') else {
        if part.contains(']') || !is_valid_ident(part) {
            return Err(UiBindingError::InvalidPath {
                input: full_path.to_string(),
                reason: "invalid field identifier",
            });
        }
        return Ok(UiPathSegment::Field(part.to_string()));
    };

    if !part.ends_with(']') {
        return Err(UiBindingError::InvalidPath {
            input: full_path.to_string(),
            reason: "unclosed '[' or trailing characters after ']'",
        });
    }
    let field = &part[..open_bracket];
    let index_str = &part[open_bracket + 1..part.len() - 1];
    if !is_valid_ident(field) {
        return Err(UiBindingError::InvalidPath {
            input: full_path.to_string(),
            reason: "invalid collection field identifier before '['",
        });
    }
    if index_str.is_empty() || !index_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(UiBindingError::InvalidPath {
            input: full_path.to_string(),
            reason: "collection index inside '[...]' must be an unsigned integer",
        });
    }
    let index = index_str
        .parse::<usize>()
        .map_err(|_| UiBindingError::InvalidPath {
            input: full_path.to_string(),
            reason: "collection index overflows usize",
        })?;
    Ok(UiPathSegment::IndexedField {
        field: field.to_string(),
        index,
    })
}

fn is_valid_ident(ident: &str) -> bool {
    !ident.is_empty()
        && ident
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}
