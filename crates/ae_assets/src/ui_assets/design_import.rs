// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic importer converting generic external vector UI design JSON documents into
//! canonical versioned engine assets (`.aeuitheme`, `.aeuistyle`, `.aeuitree`, `.aeuitemplate`).
//!
//! Maps:
//! - Auto-layout flow rules -> flexbox layout properties (`UiLayoutGroup`, `UiPadding`).
//! - Edge/center constraints -> normalized `RectTransform` anchor ranges (`anchor_min`/`anchor_max`).
//! - Design variables -> `.aeuitheme` tokens (`UiThemeAsset`) and `.aeuistyle` token-ref rules.
//! - Component sets -> `.aeuitemplate` multi-axis variant matrices (`UiVariantSet`).

use super::io::{UiTreeAsset, save_ui_style_sheet, save_ui_template, save_ui_theme, save_ui_tree};
use ae_plugin_api::{AssetGuid, EntityGuid, UiAssetHeader, UiAssetKind};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::style::{
    UiStyleDeclValue, UiStyleProperty, UiStyleRule, UiStyleRuleDecl, UiStyleSheetAsset,
    UiThemeAsset, UiThemeMode, UiTokenValue,
};
use ae_ui_reactive::template::{
    UiTemplateAsset, UiTemplateNodeSnapshot, UiVariantAxis, UiVariantPatchOp, UiVariantRule,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// Maximum nested frame depth allowed while parsing external design JSON trees.
pub const MAX_DESIGN_NODE_DEPTH: usize = 64;

/// Typed design variable value converted into a `.aeuitheme` [`UiTokenValue`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum DesignVariableValue {
    /// Linear RGBA color `[r, g, b, a]`.
    Color([f32; 4]),
    /// Scalar floating-point metric (spacing, radius, font size).
    Float(f32),
    /// String token value (font family, label preset).
    String(String),
    /// Boolean flag token value.
    Bool(bool),
}

/// Named design token variable imported into [`UiThemeAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignVariable {
    /// Token key without leading `$` (e.g. `"color.accent"`).
    pub name: String,
    /// Typed token value.
    pub value: DesignVariableValue,
}

/// Auto-layout flow axis exported by vector design tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DesignLayoutDirection {
    /// Horizontal row flex flow.
    #[default]
    Horizontal,
    /// Vertical column flex flow.
    Vertical,
    /// Multi-line wrapping flex flow.
    Wrap,
}

/// Auto-layout container configuration mapped to `UiLayoutGroup` and `UiPadding`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignAutoLayout {
    /// Main flex flow direction.
    #[serde(default)]
    pub direction: DesignLayoutDirection,
    /// Gap spacing between consecutive children in logical pixels.
    #[serde(default)]
    pub gap: f32,
    /// Padding `[left, top, right, bottom]` in logical pixels.
    #[serde(default)]
    pub padding: [f32; 4],
}

/// One-axis resize constraint mapped to normalized `[min, max]` anchor bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DesignConstraintAxis {
    /// Pin to leading edge (`0.0..0.0`).
    #[default]
    Min,
    /// Pin to trailing edge (`1.0..1.0`).
    Max,
    /// Pin to midpoint (`0.5..0.5`).
    Center,
    /// Stretch across full parent axis (`0.0..1.0`).
    Stretch,
}

/// Two-axis constraint pair mapped onto `RectTransform` `anchor_min`/`anchor_max`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DesignConstraints {
    /// Horizontal anchor behavior.
    #[serde(default)]
    pub horizontal: DesignConstraintAxis,
    /// Vertical anchor behavior.
    #[serde(default)]
    pub vertical: DesignConstraintAxis,
}

/// Recursive frame/layer node inside an external vector UI design document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignFrameNode {
    /// Stable node identifier within the source document.
    pub id: String,
    /// Human-readable layer name.
    pub name: String,
    /// Frame origin X in parent space.
    #[serde(default)]
    pub x: f32,
    /// Frame origin Y in parent space.
    #[serde(default)]
    pub y: f32,
    /// Frame width in logical pixels.
    pub width: f32,
    /// Frame height in logical pixels.
    pub height: f32,
    /// Optional solid linear RGBA fill color.
    #[serde(default)]
    pub fill_color: Option<[f32; 4]>,
    /// Optional variable token key overriding `fill_color` via `.aeuistyle`.
    #[serde(default)]
    pub token_fill_ref: Option<String>,
    /// Corner radius in logical pixels.
    #[serde(default)]
    pub corner_radius: f32,
    /// Optional text label content.
    #[serde(default)]
    pub text: Option<String>,
    /// Optional font size in logical pixels.
    #[serde(default)]
    pub font_size: Option<f32>,
    /// Optional auto-layout flex configuration.
    #[serde(default)]
    pub auto_layout: Option<DesignAutoLayout>,
    /// Optional edge/stretch constraints mapped to `anchor_min`/`anchor_max`.
    #[serde(default)]
    pub constraints: Option<DesignConstraints>,
    /// Nested child nodes.
    #[serde(default)]
    pub children: Vec<DesignFrameNode>,
}

/// One variant entry inside a [`DesignComponentSet`] matrix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignComponentVariant {
    /// Human-readable variant label.
    pub name: String,
    /// Axis-value coordinates selecting this variant (e.g. `{"Size": "Large", "State": "Hover"}`).
    pub axes: BTreeMap<String, String>,
    /// Optional panel fill color patch for this variant cell.
    #[serde(default)]
    pub fill_color: Option<[f32; 4]>,
    /// Optional text font size patch for this variant cell.
    #[serde(default)]
    pub font_size: Option<f32>,
    /// Optional corner radius patch for this variant cell.
    #[serde(default)]
    pub corner_radius: Option<f32>,
}

/// Multi-axis component set exported into a `.aeuitemplate` [`UiTemplateAsset`] variant matrix.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignComponentSet {
    /// Template asset name.
    pub name: String,
    /// Ordered orthogonal axis names (e.g. `["Size", "State"]`).
    pub axes: Vec<String>,
    /// Default option per axis when omitted on an instance.
    #[serde(default)]
    pub default_axes: BTreeMap<String, String>,
    /// Variant cells populating the template's [`UiVariantSet`](ae_ui_reactive::template::UiVariantSet).
    pub variants: Vec<DesignComponentVariant>,
}

/// Root external vector UI design JSON document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignDocument {
    /// Document bundle name used for theme/stylesheet naming.
    pub name: String,
    /// Design tokens imported into `.aeuitheme`.
    #[serde(default)]
    pub variables: Vec<DesignVariable>,
    /// Top-level screen/panel frames imported into `.aeuitree` assets.
    #[serde(default)]
    pub frames: Vec<DesignFrameNode>,
    /// Component sets imported into `.aeuitemplate` variant matrix assets.
    #[serde(default)]
    pub component_sets: Vec<DesignComponentSet>,
}

/// Complete validated bundle of versioned engine UI assets generated from a [`DesignDocument`].
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedUiDesignBundle {
    /// Generated `.aeuitheme` token asset.
    pub theme: UiThemeAsset,
    /// Generated `.aeuistyle` stylesheet referencing imported tokens.
    pub stylesheet: UiStyleSheetAsset,
    /// Generated `.aeuitree` screen/panel hierarchy assets.
    pub trees: Vec<UiTreeAsset>,
    /// Generated `.aeuitemplate` component set variant matrix assets.
    pub templates: Vec<UiTemplateAsset>,
}

/// Deterministic 64-bit FNV-1a identifier hash keeping repeated imports byte-identical.
#[must_use]
pub fn stable_design_id(namespace: &str, key: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in namespace
        .bytes()
        .chain(std::iter::once(b':'))
        .chain(key.bytes())
    {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash.max(1)
}

fn constraint_range(axis: DesignConstraintAxis) -> (f32, f32) {
    match axis {
        DesignConstraintAxis::Min => (0.0, 0.0),
        DesignConstraintAxis::Max => (1.0, 1.0),
        DesignConstraintAxis::Center => (0.5, 0.5),
        DesignConstraintAxis::Stretch => (0.0, 1.0),
    }
}

fn layout_direction_label(dir: DesignLayoutDirection) -> &'static str {
    match dir {
        DesignLayoutDirection::Horizontal => "Horizontal",
        DesignLayoutDirection::Vertical => "Vertical",
        DesignLayoutDirection::Wrap => "Wrap",
    }
}

fn ensure_finite(val: f32, label: &str) -> Result<f32, String> {
    if !val.is_finite() {
        return Err(format!("Non-finite float in design field '{label}'"));
    }
    Ok(val)
}

fn ensure_finite_color(color: [f32; 4], label: &str) -> Result<[f32; 4], String> {
    for lane in color {
        ensure_finite(lane, label)?;
    }
    Ok(color)
}

fn sanitize_file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.trim_matches('_').is_empty() {
        "imported_ui".to_string()
    } else {
        cleaned
    }
}

/// Parses and converts a generic external vector UI design JSON payload into an
/// [`ImportedUiDesignBundle`].
pub fn import_vector_design_json(json: &str) -> Result<ImportedUiDesignBundle, String> {
    let doc: DesignDocument =
        serde_json::from_str(json).map_err(|err| format!("Invalid design JSON: {err}"))?;
    import_vector_design_document(&doc)
}

/// Reads and converts a generic external vector UI design JSON file from disk.
pub fn import_vector_design_file(path: &Path) -> Result<ImportedUiDesignBundle, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|err| format!("Failed reading design JSON '{}': {err}", path.display()))?;
    import_vector_design_json(&raw)
}

/// Converts a parsed [`DesignDocument`] into validated `.aeuitheme`, `.aeuistyle`, `.aeuitree`,
/// and `.aeuitemplate` assets.
pub fn import_vector_design_document(
    doc: &DesignDocument,
) -> Result<ImportedUiDesignBundle, String> {
    if doc.name.trim().is_empty() {
        return Err("Design document name cannot be empty".to_string());
    }
    let theme = build_theme_asset(doc)?;
    let mut stylesheet = UiStyleSheetAsset::new(format!("{}_styles", doc.name));
    stylesheet.header = UiAssetHeader::new(UiAssetKind::Style);

    let mut trees = Vec::with_capacity(doc.frames.len());
    for frame in &doc.frames {
        let mut nodes = Vec::new();
        flatten_design_node(frame, None, 0, &mut nodes, &mut stylesheet)?;
        let root_guid = EntityGuid(u128::from(stable_design_id("node", &frame.id)));
        let asset_guid = AssetGuid(u128::from(stable_design_id("tree", &frame.id)));
        let tree = UiTreeAsset::new(asset_guid, frame.name.clone(), root_guid, nodes);
        tree.validate()?;
        trees.push(tree);
    }

    let mut templates = Vec::with_capacity(doc.component_sets.len());
    for set in &doc.component_sets {
        templates.push(build_component_set_template(set)?);
    }

    Ok(ImportedUiDesignBundle {
        theme,
        stylesheet,
        trees,
        templates,
    })
}

fn build_theme_asset(doc: &DesignDocument) -> Result<UiThemeAsset, String> {
    let mut theme = UiThemeAsset::new(doc.name.clone(), UiThemeMode::Dark);
    let mut seen = BTreeSet::new();
    for var in &doc.variables {
        if var.name.trim().is_empty() || !seen.insert(var.name.as_str()) {
            return Err(format!("Empty or duplicate design variable '{}'", var.name));
        }
        let token = match &var.value {
            DesignVariableValue::Color(c) => {
                UiTokenValue::Color(ensure_finite_color(*c, &var.name)?)
            }
            DesignVariableValue::Float(v) => UiTokenValue::Float(ensure_finite(*v, &var.name)?),
            DesignVariableValue::String(s) => UiTokenValue::Text(s.clone()),
            DesignVariableValue::Bool(b) => UiTokenValue::Bool(*b),
        };
        theme.insert_token(var.name.clone(), token);
    }
    Ok(theme)
}

fn flatten_design_node(
    node: &DesignFrameNode,
    parent_guid: Option<EntityGuid>,
    depth: usize,
    out_nodes: &mut Vec<UiTemplateNodeSnapshot>,
    stylesheet: &mut UiStyleSheetAsset,
) -> Result<(), String> {
    if depth > MAX_DESIGN_NODE_DEPTH {
        return Err(format!(
            "Design node nesting exceeds maximum depth {MAX_DESIGN_NODE_DEPTH}"
        ));
    }
    if node.id.trim().is_empty() {
        return Err("Design node id cannot be empty".to_string());
    }
    let width = ensure_finite(node.width, "width")?.max(0.0);
    let height = ensure_finite(node.height, "height")?.max(0.0);
    let x = ensure_finite(node.x, "x")?;
    let y = ensure_finite(node.y, "y")?;
    let corner_radius = ensure_finite(node.corner_radius, "corner_radius")?.max(0.0);

    let guid = EntityGuid(u128::from(stable_design_id("node", &node.id)));
    let mut snap = UiTemplateNodeSnapshot::new(guid, parent_guid, node.name.clone());
    snap.set_component_prop(
        "UiElement",
        "size_delta",
        UiPropertyValue::Vec2([width, height]),
    );
    snap.set_component_prop(
        "UiElement",
        "anchored_position",
        UiPropertyValue::Vec2([x, y]),
    );

    if let Some(constraints) = node.constraints {
        let (hx0, hx1) = constraint_range(constraints.horizontal);
        let (vy0, vy1) = constraint_range(constraints.vertical);
        snap.set_component_prop("UiElement", "anchor_min", UiPropertyValue::Vec2([hx0, vy0]));
        snap.set_component_prop("UiElement", "anchor_max", UiPropertyValue::Vec2([hx1, vy1]));
    }

    if let Some(color) = node.fill_color {
        let clean = ensure_finite_color(color, "fill_color")?;
        snap.set_component_prop("UiPanel", "background_color", UiPropertyValue::Color(clean));
    }
    if corner_radius > 0.0 {
        snap.set_component_prop(
            "UiPanel",
            "corner_radius",
            UiPropertyValue::Float(corner_radius),
        );
    }
    if let Some(text) = &node.text {
        snap.set_component_prop("UiText", "text", UiPropertyValue::Text(text.clone()));
    }
    if let Some(font_size) = node.font_size {
        let clean_size = ensure_finite(font_size, "font_size")?.max(1.0);
        snap.set_component_prop("UiText", "font_size", UiPropertyValue::Float(clean_size));
    }
    if let Some(layout) = &node.auto_layout {
        let gap = ensure_finite(layout.gap, "auto_layout.gap")?.max(0.0);
        let padding = ensure_finite_color(layout.padding, "auto_layout.padding")?;
        let layout_label = layout_direction_label(layout.direction);
        let layout_index = match layout_label {
            "Horizontal" => 0,
            "Grid" => 2,
            _ => 1,
        };
        snap.set_component_prop(
            "UiLayoutGroup",
            "layout_type",
            UiPropertyValue::Enum {
                index: layout_index,
                name: layout_label.to_string(),
            },
        );
        snap.set_component_prop("UiLayoutGroup", "spacing", UiPropertyValue::Float(gap));
        snap.set_component_prop(
            "UiPadding",
            "left",
            UiPropertyValue::Float(padding[0].max(0.0)),
        );
        snap.set_component_prop(
            "UiPadding",
            "top",
            UiPropertyValue::Float(padding[1].max(0.0)),
        );
        snap.set_component_prop(
            "UiPadding",
            "right",
            UiPropertyValue::Float(padding[2].max(0.0)),
        );
        snap.set_component_prop(
            "UiPadding",
            "bottom",
            UiPropertyValue::Float(padding[3].max(0.0)),
        );
    }
    if let Some(token_ref) = &node.token_fill_ref {
        stylesheet.rules.push(UiStyleRule {
            selector: format!("#{}", sanitize_file_stem(&node.id)),
            declarations: vec![UiStyleRuleDecl {
                property: UiStyleProperty::BackgroundColor,
                value: UiStyleDeclValue::TokenRef(token_ref.clone()),
            }],
        });
    }

    out_nodes.push(snap);
    for child in &node.children {
        flatten_design_node(child, Some(guid), depth + 1, out_nodes, stylesheet)?;
    }
    Ok(())
}

fn build_component_set_template(set: &DesignComponentSet) -> Result<UiTemplateAsset, String> {
    if set.name.trim().is_empty() {
        return Err("Component set name cannot be empty".to_string());
    }
    if set.axes.is_empty() || set.variants.is_empty() {
        return Err(format!(
            "Component set '{}' must declare at least one axis and variant",
            set.name
        ));
    }
    let root_guid = EntityGuid(u128::from(stable_design_id("template_root", &set.name)));
    let asset_guid = AssetGuid(u128::from(stable_design_id("template", &set.name)));
    let mut tpl = UiTemplateAsset::new(asset_guid, set.name.clone(), root_guid, "Root");

    for axis_name in &set.axes {
        let mut options = Vec::new();
        for variant in &set.variants {
            if let Some(opt) = variant.axes.get(axis_name)
                && !options.contains(opt)
            {
                options.push(opt.clone());
            }
        }
        let default_opt = set
            .default_axes
            .get(axis_name)
            .cloned()
            .or_else(|| options.first().cloned())
            .ok_or_else(|| {
                format!(
                    "Component set '{}' axis '{axis_name}' has no variant options",
                    set.name
                )
            })?;
        tpl.variant_set
            .axes
            .push(UiVariantAxis::new(axis_name.clone(), options, default_opt));
    }

    for variant in &set.variants {
        let mut patches = Vec::new();
        if let Some(color) = variant.fill_color {
            patches.push(UiVariantPatchOp::SetNodeProperty {
                target_node_guid: root_guid,
                component_name: "UiPanel".to_string(),
                property_name: "background_color".to_string(),
                value: UiPropertyValue::Color(ensure_finite_color(color, "variant.fill_color")?),
            });
        }
        if let Some(font_size) = variant.font_size {
            patches.push(UiVariantPatchOp::SetNodeProperty {
                target_node_guid: root_guid,
                component_name: "UiText".to_string(),
                property_name: "font_size".to_string(),
                value: UiPropertyValue::Float(
                    ensure_finite(font_size, "variant.font_size")?.max(1.0),
                ),
            });
        }
        if let Some(radius) = variant.corner_radius {
            patches.push(UiVariantPatchOp::SetNodeProperty {
                target_node_guid: root_guid,
                component_name: "UiPanel".to_string(),
                property_name: "corner_radius".to_string(),
                value: UiPropertyValue::Float(
                    ensure_finite(radius, "variant.corner_radius")?.max(0.0),
                ),
            });
        }
        tpl.variant_set.rules.push(UiVariantRule {
            conditions: variant.axes.clone(),
            priority: 0,
            patches,
        });
    }

    tpl.validate().map_err(|err| err.to_string())?;
    Ok(tpl)
}

/// Persists all assets inside `bundle` under `output_dir`, reusing `ui_assets` writers.
///
/// Returns the ordered list of written file paths.
pub fn write_imported_design_bundle(
    output_dir: &Path,
    bundle: &ImportedUiDesignBundle,
) -> Result<Vec<PathBuf>, String> {
    let mut written = Vec::new();
    let theme_path = output_dir.join(format!(
        "{}.aeuitheme",
        sanitize_file_stem(&bundle.theme.theme_id)
    ));
    save_ui_theme(&theme_path, &bundle.theme)?;
    written.push(theme_path);

    let style_path = output_dir.join(format!(
        "{}.aeuistyle",
        sanitize_file_stem(&bundle.stylesheet.name)
    ));
    save_ui_style_sheet(&style_path, &bundle.stylesheet)?;
    written.push(style_path);

    for tree in &bundle.trees {
        let tree_path = output_dir.join(format!("{}.aeuitree", sanitize_file_stem(&tree.name)));
        save_ui_tree(&tree_path, tree)?;
        written.push(tree_path);
    }
    for tpl in &bundle.templates {
        let tpl_path = output_dir.join(format!("{}.aeuitemplate", sanitize_file_stem(&tpl.name)));
        save_ui_template(&tpl_path, tpl)?;
        written.push(tpl_path);
    }
    Ok(written)
}
