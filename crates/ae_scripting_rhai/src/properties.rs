// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai script property reflection (`describe_properties`), Inspector metadata annotations
//! (`@group`, `@range`, `@step`, `@tooltip`, `@enum`, `@asset`), and schema-safe snapshots.

use crate::types::{RhaiAssetPath, RhaiColorRgba, RhaiEntityGuid, RhaiEnumValue, RhaiVec3};
use ae_plugin_api::{EntityGuid, ScriptPropertyValue};
use ae_scripting::{
    ScriptPropertyDescriptor, ScriptPropertyKind, ScriptStateSnapshot, SymbolInterner,
};
use rhai::{AST, Dynamic, Engine, Scope};
use std::collections::{BTreeMap, HashMap};

/// Parsed doc-comment annotations attached directly above a top-level `let <name> = ...;` field.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PropertyCommentMeta {
    /// Inspector group heading (`/// @group Combat`).
    pub group: Option<String>,
    /// Inclusive `[min, max]` slider bounds (`/// @range 0.0..100.0`).
    pub range: Option<[f32; 2]>,
    /// Numeric drag step (`/// @step 0.25`).
    pub step: Option<f32>,
    /// Hover tooltip (`/// @tooltip Movement speed in m/s`).
    pub tooltip: Option<String>,
    /// Ordered enum variant labels (`/// @enum Idle,Patrol,Chase`).
    pub enum_variants: Option<Vec<String>>,
    /// Explicit asset-path marker for string variables (`/// @asset`).
    pub is_asset_path: bool,
}

/// Parses `/// @tag` annotations preceding top-level `let <ident> = ...;` property declarations.
#[must_use]
pub fn parse_property_metadata(source: &str) -> HashMap<String, PropertyCommentMeta> {
    let mut map = HashMap::new();
    let mut pending = PropertyCommentMeta::default();
    let mut has_pending = false;

    for raw_line in source.lines() {
        let trimmed = raw_line.trim();
        if let Some(comment_body) = trimmed
            .strip_prefix("///")
            .or_else(|| trimmed.strip_prefix("//"))
        {
            if parse_annotation_line(comment_body.trim(), &mut pending) {
                has_pending = true;
            }
            continue;
        }

        if trimmed.is_empty() {
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("let ")
            && let Some(ident) = extract_binding_ident(rest)
        {
            if has_pending {
                map.insert(ident.to_owned(), pending.clone());
            }
            pending = PropertyCommentMeta::default();
            has_pending = false;
            continue;
        }

        pending = PropertyCommentMeta::default();
        has_pending = false;
    }

    map
}

fn parse_annotation_line(text: &str, out: &mut PropertyCommentMeta) -> bool {
    if let Some(group) = text.strip_prefix("@group") {
        let val = group.trim();
        if !val.is_empty() {
            out.group = Some(val.to_owned());
            return true;
        }
    } else if let Some(range_raw) = text.strip_prefix("@range") {
        if let Some(bounds) = parse_range_bounds(range_raw.trim()) {
            out.range = Some(bounds);
            return true;
        }
    } else if let Some(step_raw) = text.strip_prefix("@step") {
        if let Ok(step) = step_raw.trim().parse::<f32>()
            && step.is_finite()
            && step > 0.0
        {
            out.step = Some(step);
            return true;
        }
    } else if let Some(tip) = text.strip_prefix("@tooltip") {
        let val = tip.trim();
        if !val.is_empty() {
            out.tooltip = Some(val.to_owned());
            return true;
        }
    } else if let Some(variants_raw) = text.strip_prefix("@enum") {
        let variants: Vec<String> = variants_raw
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
        if !variants.is_empty() {
            out.enum_variants = Some(variants);
            return true;
        }
    } else if text == "@asset" {
        out.is_asset_path = true;
        return true;
    }
    false
}

fn parse_range_bounds(spec: &str) -> Option<[f32; 2]> {
    let (lhs, rhs) = spec.split_once("..=").or_else(|| spec.split_once(".."))?;
    let min = lhs.trim().parse::<f32>().ok()?;
    let max = rhs.trim().parse::<f32>().ok()?;
    if min.is_finite() && max.is_finite() && min <= max {
        Some([min, max])
    } else {
        None
    }
}

fn extract_binding_ident(rest: &str) -> Option<&str> {
    let trimmed = rest.trim_start();
    let end = trimmed
        .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .unwrap_or(trimmed.len());
    if end == 0 {
        None
    } else {
        Some(&trimmed[..end])
    }
}

/// Evaluates top-level declarations inside an isolated scratch [`Scope`] to produce Inspector
/// property descriptors with `Enum`, `group`, numeric bounds, and typed defaults.
#[must_use]
pub fn describe_properties_from_ast(
    engine: &Engine,
    ast: &AST,
    metadata: &HashMap<String, PropertyCommentMeta>,
) -> Vec<ScriptPropertyDescriptor> {
    let mut probe_scope = Scope::new();
    if engine
        .eval_ast_with_scope::<Dynamic>(&mut probe_scope, ast)
        .is_err()
    {
        return Vec::new();
    }

    let mut descriptors = Vec::new();
    for (name, is_const, value) in probe_scope.iter_raw() {
        if is_const || name.starts_with("__") {
            continue;
        }
        let meta = metadata.get(name);
        let Some((kind, default_value)) = descriptor_kind_and_value(value, meta) else {
            continue;
        };
        descriptors.push(ScriptPropertyDescriptor {
            name: name.to_owned(),
            group: meta.and_then(|m| m.group.clone()),
            kind,
            default_value,
            range: meta.and_then(|m| m.range),
            step: meta.and_then(|m| m.step),
            tooltip: meta.and_then(|m| m.tooltip.clone()),
        });
    }
    descriptors.reverse();
    descriptors
}

fn descriptor_kind_and_value(
    value: &Dynamic,
    meta: Option<&PropertyCommentMeta>,
) -> Option<(ScriptPropertyKind, ScriptPropertyValue)> {
    if let Some(enum_val) = value.read_lock::<RhaiEnumValue>() {
        return Some((
            ScriptPropertyKind::Enum {
                variants: enum_val.variants.clone(),
            },
            ScriptPropertyValue::Enum {
                selected: enum_val.selected,
            },
        ));
    }

    if let Some(variants) = meta.and_then(|m| m.enum_variants.as_ref()) {
        if let Ok(idx) = value.as_int() {
            let selected = u32::try_from(idx.max(0)).unwrap_or(0);
            return Some((
                ScriptPropertyKind::Enum {
                    variants: variants.clone(),
                },
                ScriptPropertyValue::Enum { selected },
            ));
        }
        if let Ok(text) = value.clone().into_string() {
            let selected = variants
                .iter()
                .position(|v| v == &text)
                .and_then(|i| u32::try_from(i).ok())
                .unwrap_or(0);
            return Some((
                ScriptPropertyKind::Enum {
                    variants: variants.clone(),
                },
                ScriptPropertyValue::Enum { selected },
            ));
        }
    }

    if value.is_string() {
        let text = value.clone().into_string().ok()?;
        let _ = meta.is_some_and(|m| m.is_asset_path);
        return Some((
            ScriptPropertyKind::AssetPath,
            ScriptPropertyValue::AssetPath(text),
        ));
    }

    let prop_val = dynamic_to_property_value(value)?;
    let kind = match &prop_val {
        ScriptPropertyValue::Bool(_) => ScriptPropertyKind::Bool,
        ScriptPropertyValue::Int(_) => ScriptPropertyKind::Int,
        ScriptPropertyValue::Float(_) => ScriptPropertyKind::Float,
        ScriptPropertyValue::Vec3(_) => ScriptPropertyKind::Vec3,
        ScriptPropertyValue::ColorRgba(_) => ScriptPropertyKind::ColorRgba,
        ScriptPropertyValue::EntityGuid(_) => ScriptPropertyKind::EntityGuid,
        ScriptPropertyValue::AssetPath(_) => ScriptPropertyKind::AssetPath,
        ScriptPropertyValue::Enum { .. } => return None,
    };
    Some((kind, prop_val))
}

/// Converts a Rhai [`Dynamic`] value into an engine-wide [`ScriptPropertyValue`] when supported.
#[must_use]
pub fn dynamic_to_property_value(value: &Dynamic) -> Option<ScriptPropertyValue> {
    if let Ok(b) = value.as_bool() {
        return Some(ScriptPropertyValue::Bool(b));
    }
    if let Ok(i) = value.as_int() {
        return Some(ScriptPropertyValue::Int(i));
    }
    if let Ok(f) = value.as_float() {
        let f32_val = f as f32;
        return f32_val
            .is_finite()
            .then_some(ScriptPropertyValue::Float(f32_val));
    }
    if let Some(v) = value.read_lock::<RhaiVec3>() {
        return Some(ScriptPropertyValue::Vec3(v.to_array()));
    }
    if let Some(c) = value.read_lock::<RhaiColorRgba>() {
        return Some(ScriptPropertyValue::ColorRgba(c.to_array()));
    }
    if let Some(g) = value.read_lock::<RhaiEntityGuid>() {
        return Some(ScriptPropertyValue::EntityGuid(EntityGuid::from_raw(g.raw)));
    }
    if let Some(a) = value.read_lock::<RhaiAssetPath>() {
        return Some(ScriptPropertyValue::AssetPath(a.path.clone()));
    }
    if let Some(e) = value.read_lock::<RhaiEnumValue>() {
        return Some(ScriptPropertyValue::Enum {
            selected: e.selected,
        });
    }
    None
}

/// Converts an engine-wide [`ScriptPropertyValue`] into a Rhai [`Dynamic`] representation.
pub fn property_value_to_dynamic(value: &ScriptPropertyValue) -> Dynamic {
    match value {
        ScriptPropertyValue::Bool(b) => Dynamic::from(*b),
        ScriptPropertyValue::Int(i) => Dynamic::from(*i),
        ScriptPropertyValue::Float(f) => Dynamic::from(f64::from(*f)),
        ScriptPropertyValue::Vec3(v) => Dynamic::from(RhaiVec3::from_array(*v)),
        ScriptPropertyValue::ColorRgba(c) => {
            Dynamic::from(RhaiColorRgba::new(c[0], c[1], c[2], c[3]))
        }
        ScriptPropertyValue::EntityGuid(g) => Dynamic::from(RhaiEntityGuid { raw: g.0 }),
        ScriptPropertyValue::AssetPath(p) => Dynamic::from(RhaiAssetPath { path: p.clone() }),
        ScriptPropertyValue::Enum { selected } => Dynamic::from(RhaiEnumValue {
            selected: *selected,
            variants: Vec::new(),
        }),
    }
}

/// Captures mutable runtime variables stored in `scope` into a schema-resilient [`ScriptStateSnapshot`].
pub fn export_scope_fields(scope: &Scope<'_>, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
    let mut snapshot = ScriptStateSnapshot::new();
    for (name, is_const, value) in scope.iter_raw() {
        if is_const || name.starts_with("__") {
            continue;
        }
        if let Some(prop_val) = dynamic_to_property_value(value) {
            let sym = symbols.intern(name);
            snapshot.insert(sym, prop_val);
        }
    }
    snapshot
}

/// Restores matching name+variant fields from `snapshot` into `scope`, ignoring dropped/changed fields.
pub fn import_scope_fields(
    scope: &mut Scope<'_>,
    snapshot: &ScriptStateSnapshot,
    symbols: &SymbolInterner,
) {
    for (sym, saved_val) in &snapshot.fields {
        let Some(name) = symbols.resolve(*sym) else {
            continue;
        };
        if scope.is_constant(name).unwrap_or(false) {
            continue;
        }
        let Some(existing_dyn) = scope.get(name) else {
            continue;
        };
        let Some(existing_val) = dynamic_to_property_value(existing_dyn) else {
            continue;
        };
        if !existing_val.same_variant_kind(saved_val) {
            continue;
        }
        let updated = merge_preserving_enum_variants(existing_dyn, saved_val);
        scope.set_value(name, updated);
    }
}

/// Applies Inspector overrides onto existing `scope` fields, returning errors on missing keys or
/// variant mismatches.
pub fn apply_scope_overrides(
    scope: &mut Scope<'_>,
    overrides: &BTreeMap<String, ScriptPropertyValue>,
) -> Result<(), String> {
    for (name, override_val) in overrides {
        if scope.is_constant(name).unwrap_or(false) {
            return Err(format!(
                "Rhai property '{name}' is constant and cannot be overridden"
            ));
        }
        let Some(existing_dyn) = scope.get(name) else {
            return Err(format!(
                "Rhai property '{name}' does not exist in script scope"
            ));
        };
        if let Some(existing_val) = dynamic_to_property_value(existing_dyn)
            && !existing_val.same_variant_kind(override_val)
            && !(matches!(existing_val, ScriptPropertyValue::Int(_))
                && matches!(override_val, ScriptPropertyValue::Enum { .. }))
        {
            return Err(format!(
                "Rhai property '{name}' type mismatch during override application"
            ));
        }
        let updated = merge_preserving_enum_variants(existing_dyn, override_val);
        scope.set_value(name, updated);
    }
    Ok(())
}

/// Reads the live runtime value of `prop_name` directly from `scope`.
#[must_use]
pub fn read_scope_property(scope: &Scope<'_>, prop_name: &str) -> Option<ScriptPropertyValue> {
    scope.get(prop_name).and_then(dynamic_to_property_value)
}

fn merge_preserving_enum_variants(
    existing_dyn: &Dynamic,
    new_val: &ScriptPropertyValue,
) -> Dynamic {
    if let ScriptPropertyValue::Enum { selected } = new_val {
        if let Some(mut existing_enum) =
            existing_dyn.read_lock::<RhaiEnumValue>().map(|e| e.clone())
        {
            let clamped = if existing_enum.variants.is_empty() {
                *selected
            } else {
                (*selected).min(u32::try_from(existing_enum.variants.len() - 1).unwrap_or(0))
            };
            existing_enum.selected = clamped;
            return Dynamic::from(existing_enum);
        }
        if existing_dyn.is_int() {
            return Dynamic::from(i64::from(*selected));
        }
    }
    property_value_to_dynamic(new_val)
}
