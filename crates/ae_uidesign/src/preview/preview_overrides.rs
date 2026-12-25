// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Design-time `<Slot>` + `ExposedProp` + Variant template preview helpers and Mock ViewModel
//! substitution.
//!
//! Delegates template resolution and override diff computation strictly to
//! `ae_ui_reactive::template` and stores preview values inside [`UiViewModel`] so zero schema
//! or override logic is duplicated inside `ae_uidesign`.

use ae_plugin_api::{EntityGuid, UiPrefabInstanceLink};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::binding::UiViewModel;
use ae_ui_reactive::template::{
    UiResolvedTemplateState, UiTemplateAsset, UiTemplateError, compute_property_override_diff,
    resolve_template_instance,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Summary snapshot produced when inspecting a `.aeuitemplate` instance inside the Designer.
#[derive(Debug, Clone, PartialEq)]
pub struct TemplatePreviewSnapshot {
    /// Complete resolved node, exposed-prop, and variant state from `ae_ui_reactive`.
    pub resolved: UiResolvedTemplateState,
    /// Names of exposed parameters overridden on this instance.
    pub overridden_prop_names: Vec<String>,
    /// Number of node-level property overrides currently preserved on this instance.
    pub overridden_node_fields: usize,
    /// Active `(slot_name, bound_root_guid)` bindings resolved across slots.
    pub bound_slots: Vec<(String, EntityGuid)>,
}

/// Resolves a `.aeuitemplate` instance link and collects its active overrides and `<Slot>`
/// bindings without mutating any ECS world state.
pub fn inspect_template_instance_preview(
    template: &UiTemplateAsset,
    link: &UiPrefabInstanceLink,
) -> Result<TemplatePreviewSnapshot, UiTemplateError> {
    let resolved = resolve_template_instance(template, link)?;
    let overridden_prop_names = link
        .exposed_overrides
        .iter()
        .map(|ov| ov.prop_name.clone())
        .collect();
    let overridden_node_fields = link.overrides.len();
    let mut bound_slots = Vec::new();
    for node in &template.nodes {
        if let Some(slot) = &node.slot
            && let Some(resolved_node) = resolved.nodes.get(&node.guid)
            && let Some(root_guid) = resolved_node.bound_slot_root
        {
            bound_slots.push((slot.slot_name.clone(), root_guid));
        }
    }
    Ok(TemplatePreviewSnapshot {
        resolved,
        overridden_prop_names,
        overridden_node_fields,
        bound_slots,
    })
}

/// Applies an instance property edit onto `link`, delegating minimal override diffing directly
/// to [`compute_property_override_diff`].
///
/// Returns `Ok(true)` when an override entry is retained, or `Ok(false)` when editing back to
/// the effective master/variant default cleared the override.
pub fn apply_instance_override_and_preserve(
    template: &UiTemplateAsset,
    link: &mut UiPrefabInstanceLink,
    target_node_guid: EntityGuid,
    component_name: &str,
    property_name: &str,
    edited_value: &UiPropertyValue,
) -> Result<bool, UiTemplateError> {
    compute_property_override_diff(
        template,
        link,
        target_node_guid,
        component_name,
        property_name,
        edited_value,
    )
}

/// Design-time Mock ViewModel override bag enabling live UI binding previews without launching
/// gameplay simulation.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct MockViewModelPreview {
    /// When `true`, Designer previews substitute matching binding keys with [`Self::values`].
    pub enabled: bool,
    /// Ordered key-value mock strings (e.g. `"player.name" -> "Ada"`).
    pub values: BTreeMap<String, String>,
}

impl MockViewModelPreview {
    /// Inserts or updates a mock key-value entry, ignoring empty or whitespace-only keys.
    ///
    /// Returns `true` when stored, `false` if `key` was rejected as empty.
    pub fn set_value(&mut self, key: impl Into<String>, value: impl Into<String>) -> bool {
        let key_str = key.into();
        if key_str.trim().is_empty() {
            return false;
        }
        self.values.insert(key_str, value.into());
        true
    }

    /// Removes a mock entry by key, returning `true` if one existed.
    pub fn remove_value(&mut self, key: &str) -> bool {
        self.values.remove(key).is_some()
    }

    /// Clears all mock key-value entries without disabling the preview toggle.
    pub fn clear(&mut self) {
        self.values.clear();
    }

    /// Resolves a preview string for `key`, returning `fallback` whenever mock mode is disabled
    /// or `key` is absent.
    #[must_use]
    pub fn resolve_text<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        if !self.enabled {
            return fallback;
        }
        self.values.get(key).map_or(fallback, String::as_str)
    }

    /// Materializes a real [`UiViewModel`] seeded with [`Self::values`] for headless binding
    /// preview evaluation.
    #[must_use]
    pub fn to_view_model(&self, model_name: impl Into<String>) -> UiViewModel {
        let mut vm = UiViewModel::new(model_name);
        if self.enabled {
            for (k, v) in &self.values {
                let _ = vm.set(k.clone(), UiPropertyValue::Text(v.clone()));
            }
        }
        vm
    }

    /// Evaluates `source_path` through a materialized [`UiViewModel`] and [`UiConverterChain`],
    /// formatting the converted [`UiPropertyValue`] for live canvas preview display.
    #[must_use]
    pub fn resolve_binding_text(
        &self,
        vm_name: &str,
        source_path: &str,
        converters: &ae_ui_reactive::binding::UiConverterChain,
        fallback: &str,
    ) -> String {
        if !self.enabled {
            return fallback.to_string();
        }
        let vm = self.to_view_model(vm_name);
        let raw_val = vm.get(source_path).cloned().unwrap_or_else(|| {
            UiPropertyValue::Text(self.resolve_text(fallback, fallback).to_string())
        });
        if converters.stages.is_empty() {
            return format_preview_property_value(&raw_val);
        }
        let coerced = coerce_mock_scalar(raw_val.clone());
        let converted = converters.convert_forward(&coerced).unwrap_or(raw_val);
        format_preview_property_value(&converted)
    }
}

fn coerce_mock_scalar(val: UiPropertyValue) -> UiPropertyValue {
    match val {
        UiPropertyValue::Text(ref s) => {
            let trimmed = s.trim();
            if trimmed.eq_ignore_ascii_case("true") {
                UiPropertyValue::Bool(true)
            } else if trimmed.eq_ignore_ascii_case("false") {
                UiPropertyValue::Bool(false)
            } else if let Ok(i) = trimmed.parse::<i64>() {
                UiPropertyValue::Int(i)
            } else if let Ok(f) = trimmed.parse::<f32>()
                && f.is_finite()
            {
                UiPropertyValue::Float(f)
            } else {
                val
            }
        }
        other => other,
    }
}

fn format_preview_property_value(val: &UiPropertyValue) -> String {
    match val {
        UiPropertyValue::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        UiPropertyValue::Int(i) => i.to_string(),
        UiPropertyValue::Float(f) => format!("{f:.2}"),
        UiPropertyValue::Text(s) => s.clone(),
        UiPropertyValue::Color([r, g, b, a]) => format!("({r:.2}, {g:.2}, {b:.2}, {a:.2})"),
        UiPropertyValue::Vec2([x, y]) => format!("[{x:.1}, {y:.1}]"),
        UiPropertyValue::AssetGuid(g) => format!("asset:{:08x}", g.0),
        UiPropertyValue::EntityGuid(g) => format!("entity:{:08x}", g.0),
        UiPropertyValue::Enum { name, .. } => name.clone(),
    }
}
