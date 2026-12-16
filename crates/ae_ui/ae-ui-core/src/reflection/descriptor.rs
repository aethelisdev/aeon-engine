// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Static property descriptor metadata ([`UiPropertyDescriptor`], [`UiPropertyMetadata`]),
//! write validation, equality change tracking ([`UiPropWriteOutcome`]), and typed accessor
//! tables eliminating per-widget reflection boilerplate.

use super::value::{UiPropertyKind, UiPropertyValue, UiReflectionError};
use crate::dirty::DirtyReason;
use ae_plugin_api::UiDirtyFlags;

/// Outcome of a validated reflected property write indicating whether state actually changed.
///
/// Enables TwoWay MVVM bindings (`U2.1b`) and `Trigger -> Action` rules (`U3.2c`) to enforce
/// their equality guard and skip redundant invalidation/propagation cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiPropWriteOutcome {
    /// New value matched existing value within tolerance; component untouched.
    Unchanged,
    /// Value changed and the mutation was committed.
    Changed {
        /// Recommended dirty flags associated with this property.
        dirty_flags: UiDirtyFlags,
        /// Recommended diagnostic reason for `UiDirtyTracker` / `UiInspectorTrace`.
        dirty_reason: DirtyReason,
    },
}

/// Editorial, validation, and dirty-propagation metadata attached to a [`UiPropertyDescriptor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPropertyMetadata {
    /// Human-readable label displayed in Inspector panels.
    pub display_name: &'static str,
    /// Logical Inspector grouping section (e.g. `"Layout"`, `"Appearance"`, `"Content"`).
    pub category: &'static str,
    /// Prevents external MVVM/Inspector/Animation writes when `true`.
    pub read_only: bool,
    /// Optional inclusive `[min, max]` bounds enforced for `Int` and `Float` properties.
    pub range: Option<[f64; 2]>,
    /// Optional drag/spinner step increment hint for editor Inspector widgets.
    pub step: Option<f64>,
    /// Canonical variant names when `kind == UiPropertyKind::Enum`.
    pub enum_variants: &'static [&'static str],
    /// Dirty domains triggered whenever this property changes.
    pub dirty_flags: UiDirtyFlags,
    /// Diagnostic reason attached to invalidations caused by mutating this property.
    pub dirty_reason: DirtyReason,
}

impl Default for UiPropertyMetadata {
    fn default() -> Self {
        Self {
            display_name: "",
            category: "General",
            read_only: false,
            range: None,
            step: None,
            enum_variants: &[],
            dirty_flags: UiDirtyFlags {
                paint_dirty: true,
                ..UiDirtyFlags::clean()
            },
            dirty_reason: DirtyReason::StyleChanged,
        }
    }
}

/// Canonical schema descriptor describing one reflectable field on a [`UiWidget`](crate::contract::UiWidget).
///
/// Shared uniformly across MVVM binding, timeline animation keyframes, and Inspector UI.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiPropertyDescriptor {
    /// Stable programmatic property path key (e.g. `"value"`, `"fill_color"`, `"checked"`).
    pub name: &'static str,
    /// Expected runtime value type discriminator.
    pub kind: UiPropertyKind,
    /// Editorial hints, bounds, read-only guard, and dirty-invalidation classification.
    pub metadata: UiPropertyMetadata,
}

impl UiPropertyDescriptor {
    /// Constructs a descriptor with `name`, `kind`, and default `metadata`.
    #[must_use]
    pub const fn new(name: &'static str, kind: UiPropertyKind) -> Self {
        Self {
            name,
            kind,
            metadata: UiPropertyMetadata {
                display_name: name,
                category: "General",
                read_only: false,
                range: None,
                step: None,
                enum_variants: &[],
                dirty_flags: UiDirtyFlags {
                    paint_dirty: true,
                    ..UiDirtyFlags::clean()
                },
                dirty_reason: DirtyReason::StyleChanged,
            },
        }
    }

    /// Overrides the Inspector display label.
    #[must_use]
    pub const fn with_display_name(mut self, display_name: &'static str) -> Self {
        self.metadata.display_name = display_name;
        self
    }

    /// Overrides the Inspector grouping category.
    #[must_use]
    pub const fn with_category(mut self, category: &'static str) -> Self {
        self.metadata.category = category;
        self
    }

    /// Marks the property read-only (`set_prop` rejects mutations with [`UiReflectionError::ReadOnlyProperty`]).
    #[must_use]
    pub const fn read_only(mut self) -> Self {
        self.metadata.read_only = true;
        self
    }

    /// Enforces inclusive numeric `[min, max]` validation on `Int` and `Float` writes.
    #[must_use]
    pub const fn with_range(mut self, min: f64, max: f64) -> Self {
        self.metadata.range = Some([min, max]);
        self
    }

    /// Sets the Inspector numeric drag step increment.
    #[must_use]
    pub const fn with_step(mut self, step: f64) -> Self {
        self.metadata.step = Some(step);
        self
    }

    /// Attaches the ordered variant slice for [`UiPropertyKind::Enum`] validation.
    #[must_use]
    pub const fn with_enum_variants(mut self, variants: &'static [&'static str]) -> Self {
        self.metadata.enum_variants = variants;
        self
    }

    /// Overrides the dirty flags and causal [`DirtyReason`] emitted on mutation.
    #[must_use]
    pub const fn with_dirty(mut self, flags: UiDirtyFlags, reason: DirtyReason) -> Self {
        self.metadata.dirty_flags = flags;
        self.metadata.dirty_reason = reason;
        self
    }

    /// Validates `value` against `self` before mutating widget state (`read_only`, `kind`,
    /// float finiteness, inclusive `range`, and enum variant membership).
    pub fn validate_write(
        &self,
        widget_name: &'static str,
        value: &UiPropertyValue,
    ) -> Result<(), UiReflectionError> {
        if self.metadata.read_only {
            return Err(UiReflectionError::ReadOnlyProperty {
                widget: widget_name,
                property: self.name.to_string(),
            });
        }
        if value.kind() != self.kind {
            return Err(UiReflectionError::TypeMismatch {
                property: self.name.to_string(),
                expected: self.kind,
                found: value.kind(),
            });
        }
        if !value.is_finite_valid() {
            return Err(UiReflectionError::NonFiniteValue {
                property: self.name.to_string(),
            });
        }
        if let Some([raw_min, raw_max]) = self.metadata.range {
            let min = raw_min.min(raw_max);
            let max = raw_min.max(raw_max);
            let numeric = match value {
                UiPropertyValue::Float(v) => Some(f64::from(*v)),
                UiPropertyValue::Int(v) => Some(*v as f64),
                _ => None,
            };
            if let Some(n) = numeric
                && (n < min || n > max)
            {
                return Err(UiReflectionError::OutOfRange {
                    property: self.name.to_string(),
                    min,
                    max,
                    value: n,
                });
            }
        }
        if let UiPropertyValue::Enum { index, name } = value {
            let variants = self.metadata.enum_variants;
            let valid = variants
                .get(*index as usize)
                .is_some_and(|expected| *expected == name.as_str());
            if !valid {
                return Err(UiReflectionError::InvalidEnumVariant {
                    property: self.name.to_string(),
                    variant: name.clone(),
                });
            }
        }
        Ok(())
    }
}

/// Pairs a static property index name with zero-`unsafe` read/write function pointers on `T`.
///
/// Widgets share ONE static `[UiPropertyDescriptor]` table + `[UiPropertyAccessor<Self>]` table
/// so [`get_prop_from_table`] and [`set_prop_in_table`] handle validation and equality guards once.
#[derive(Clone, Copy)]
pub struct UiPropertyAccessor<T> {
    /// Property name matching the corresponding [`UiPropertyDescriptor::name`].
    pub name: &'static str,
    /// Pure reader extracting the current [`UiPropertyValue`] from `&T`.
    pub getter: fn(&T) -> UiPropertyValue,
    /// Pure writer applying a pre-validated [`UiPropertyValue`] onto `&mut T`.
    pub setter: fn(&mut T, &UiPropertyValue),
}

/// Reads `name` from `instance` using `descriptors` + `accessors` without boilerplate match arms.
pub fn get_prop_from_table<T>(
    widget_name: &'static str,
    instance: &T,
    accessors: &[UiPropertyAccessor<T>],
    name: &str,
) -> Result<UiPropertyValue, UiReflectionError> {
    let Some(accessor) = accessors.iter().find(|a| a.name == name) else {
        return Err(UiReflectionError::UnknownProperty {
            widget: widget_name,
            property: name.to_string(),
        });
    };
    Ok((accessor.getter)(instance))
}

/// Validates, equality-guards, and applies `value` onto `instance` via static descriptor/accessor tables.
pub fn set_prop_in_table<T>(
    widget_name: &'static str,
    instance: &mut T,
    descriptors: &[UiPropertyDescriptor],
    accessors: &[UiPropertyAccessor<T>],
    name: &str,
    value: UiPropertyValue,
) -> Result<UiPropWriteOutcome, UiReflectionError> {
    let Some(desc) = descriptors.iter().find(|d| d.name == name) else {
        return Err(UiReflectionError::UnknownProperty {
            widget: widget_name,
            property: name.to_string(),
        });
    };
    let Some(accessor) = accessors.iter().find(|a| a.name == name) else {
        return Err(UiReflectionError::UnknownProperty {
            widget: widget_name,
            property: name.to_string(),
        });
    };

    desc.validate_write(widget_name, &value)?;

    let current = (accessor.getter)(instance);
    if current.approx_eq(&value) {
        return Ok(UiPropWriteOutcome::Unchanged);
    }

    (accessor.setter)(instance, &value);
    Ok(UiPropWriteOutcome::Changed {
        dirty_flags: desc.metadata.dirty_flags,
        dirty_reason: desc.metadata.dirty_reason,
    })
}
