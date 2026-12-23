// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests verifying generic external vector UI design JSON ingestion into
//! `.aeuitheme`, `.aeuistyle`, `.aeuitree`, and `.aeuitemplate` assets.

use ae_assets::{
    DesignComponentSet, DesignDocument, DesignFrameNode, MAX_DESIGN_NODE_DEPTH,
    import_vector_design_document, import_vector_design_json, load_ui_style_sheet,
    load_ui_template, load_ui_theme, load_ui_tree, write_imported_design_bundle,
};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::style::UiTokenValue;
use std::path::PathBuf;

const SAMPLE_DESIGN_JSON: &str = r#"{
  "name": "HudKit",
  "variables": [
    { "name": "color.accent", "value": { "type": "Color", "value": [0.15, 0.58, 0.96, 1.0] } },
    { "name": "space.md", "value": { "type": "Float", "value": 12.0 } }
  ],
  "frames": [
    {
      "id": "hud_root",
      "name": "HudRoot",
      "width": 640.0,
      "height": 360.0,
      "token_fill_ref": "color.accent",
      "auto_layout": { "direction": "Vertical", "gap": 12.0, "padding": [16.0, 12.0, 16.0, 12.0] },
      "constraints": { "horizontal": "Stretch", "vertical": "Center" },
      "children": [
        {
          "id": "title_label",
          "name": "TitleLabel",
          "width": 200.0,
          "height": 32.0,
          "text": "Status",
          "font_size": 18.0
        }
      ]
    }
  ],
  "component_sets": [
    {
      "name": "ActionButton",
      "axes": ["Size", "State"],
      "default_axes": { "Size": "Medium", "State": "Normal" },
      "variants": [
        {
          "name": "Medium/Normal",
          "axes": { "Size": "Medium", "State": "Normal" },
          "font_size": 14.0,
          "corner_radius": 6.0
        },
        {
          "name": "Large/Hover",
          "axes": { "Size": "Large", "State": "Hover" },
          "fill_color": [0.22, 0.66, 0.99, 1.0],
          "font_size": 18.0
        }
      ]
    }
  ]
}"#;

fn unique_temp_dir(label: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("aeon_design_import_{label}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn test_vector_design_json_imports_roundtrips_and_is_deterministic() {
    let bundle_a = import_vector_design_json(SAMPLE_DESIGN_JSON).expect("import a");
    let bundle_b = import_vector_design_json(SAMPLE_DESIGN_JSON).expect("import b");
    assert_eq!(bundle_a, bundle_b);

    // Variables -> .aeuitheme tokens.
    assert_eq!(
        bundle_a.theme.get_token("space.md"),
        Some(&UiTokenValue::Float(12.0))
    );
    assert_eq!(bundle_a.stylesheet.rules.len(), 1);
    assert_eq!(bundle_a.stylesheet.rules[0].selector, "#hud_root");

    // Auto layout + Constraints -> .aeuitree nodes.
    assert_eq!(bundle_a.trees.len(), 1);
    let root = &bundle_a.trees[0].nodes[0];
    assert_eq!(
        root.components
            .get("UiElement")
            .and_then(|c| c.get("anchor_max")),
        Some(&UiPropertyValue::Vec2([1.0, 0.5]))
    );
    assert_eq!(
        root.components
            .get("UiLayoutGroup")
            .and_then(|c| c.get("spacing")),
        Some(&UiPropertyValue::Float(12.0))
    );
    assert_eq!(bundle_a.trees[0].nodes.len(), 2);

    // Component set -> .aeuitemplate multi-axis variant matrix.
    assert_eq!(bundle_a.templates.len(), 1);
    let tpl = &bundle_a.templates[0];
    assert_eq!(tpl.variant_set.axes.len(), 2);
    assert_eq!(tpl.variant_set.rules.len(), 2);

    // Disk write + reload round-trip using shared ui_assets loaders.
    let out_dir = unique_temp_dir("roundtrip");
    let paths = write_imported_design_bundle(&out_dir, &bundle_a).expect("write bundle");
    assert_eq!(paths.len(), 4);
    assert_eq!(
        load_ui_theme(&paths[0]).expect("load theme"),
        bundle_a.theme
    );
    assert_eq!(
        load_ui_style_sheet(&paths[1]).expect("load style"),
        bundle_a.stylesheet
    );
    assert_eq!(
        load_ui_tree(&paths[2]).expect("load tree"),
        bundle_a.trees[0]
    );
    assert_eq!(
        load_ui_template(&paths[3]).expect("load template"),
        bundle_a.templates[0]
    );
    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn test_vector_design_import_rejects_malformed_and_deep_inputs() {
    assert!(import_vector_design_json("{bad json").is_err());

    let empty_name = DesignDocument {
        name: "   ".to_string(),
        variables: Vec::new(),
        frames: Vec::new(),
        component_sets: Vec::new(),
    };
    assert!(import_vector_design_document(&empty_name).is_err());

    let dup_vars = r#"{"name":"Dup","variables":[
        {"name":"a","value":{"type":"Float","value":1.0}},
        {"name":"a","value":{"type":"Float","value":2.0}}
    ]}"#;
    assert!(import_vector_design_json(dup_vars).is_err());

    let bad_set = DesignDocument {
        name: "BadSet".to_string(),
        variables: Vec::new(),
        frames: Vec::new(),
        component_sets: vec![DesignComponentSet {
            name: "Empty".to_string(),
            axes: vec!["Size".to_string()],
            default_axes: Default::default(),
            variants: Vec::new(),
        }],
    };
    assert!(import_vector_design_document(&bad_set).is_err());

    // Build nested frame deeper than MAX_DESIGN_NODE_DEPTH.
    let mut node = DesignFrameNode {
        id: "leaf".to_string(),
        name: "Leaf".to_string(),
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
        fill_color: None,
        token_fill_ref: None,
        corner_radius: 0.0,
        text: None,
        font_size: None,
        auto_layout: None,
        constraints: None,
        children: Vec::new(),
    };
    for idx in 0..=(MAX_DESIGN_NODE_DEPTH + 1) {
        node = DesignFrameNode {
            id: format!("n{idx}"),
            name: format!("N{idx}"),
            x: 0.0,
            y: 0.0,
            width: 10.0,
            height: 10.0,
            fill_color: None,
            token_fill_ref: None,
            corner_radius: 0.0,
            text: None,
            font_size: None,
            auto_layout: None,
            constraints: None,
            children: vec![node],
        };
    }
    let deep_doc = DesignDocument {
        name: "TooDeep".to_string(),
        variables: Vec::new(),
        frames: vec![node],
        component_sets: Vec::new(),
    };
    assert!(import_vector_design_document(&deep_doc).is_err());
}
