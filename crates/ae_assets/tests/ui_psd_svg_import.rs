// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration and fault-injection tests for binary PSD layer importing and SVG vector canvas
//! importing inside `ae_assets`.

use ae_assets::{import_psd_bytes, import_svg_to_vector_canvas};
use ae_ui_core::reflection::UiPropertyValue;

fn encode_psd_layer(
    name: &str,
    rect: [i32; 4], // [top, left, bottom, right]
    opacity: u8,
    flags: u8,
    mask_rect: Option<[i32; 4]>,
    divider_kind: Option<u32>,
) -> Vec<u8> {
    let mut out = Vec::new();
    for coord in rect {
        out.extend_from_slice(&coord.to_be_bytes());
    }
    // 0 channels for compact metadata record.
    out.extend_from_slice(&0_u16.to_be_bytes());
    out.extend_from_slice(b"8BIM");
    out.extend_from_slice(b"norm");
    out.push(opacity);
    out.push(0); // clipping
    out.push(flags);
    out.push(0); // filler

    let mut extra = Vec::new();
    // Layer mask data.
    if let Some(mrect) = mask_rect {
        extra.extend_from_slice(&20_u32.to_be_bytes());
        for c in mrect {
            extra.extend_from_slice(&c.to_be_bytes());
        }
        extra.extend_from_slice(&[0_u8; 4]); // default color + flags + padding
    } else {
        extra.extend_from_slice(&0_u32.to_be_bytes());
    }
    // Blending ranges (empty).
    extra.extend_from_slice(&0_u32.to_be_bytes());
    // Pascal name padded to 4-byte boundary.
    let nb = name.as_bytes();
    extra.push(nb.len() as u8);
    extra.extend_from_slice(nb);
    let pad = ((1 + nb.len()).div_ceil(4) * 4) - (1 + nb.len());
    extra.resize(extra.len() + pad, 0);

    // Additional layer info: section divider (`lsct`).
    if let Some(kind) = divider_kind {
        extra.extend_from_slice(b"8BIM");
        extra.extend_from_slice(b"lsct");
        extra.extend_from_slice(&4_u32.to_be_bytes());
        extra.extend_from_slice(&kind.to_be_bytes());
    }

    out.extend_from_slice(&(extra.len() as u32).to_be_bytes());
    out.extend_from_slice(&extra);
    out
}

fn build_synthetic_psd(width: u32, height: u32, layers_bottom_to_top: &[Vec<u8>]) -> Vec<u8> {
    let mut psd = Vec::new();
    psd.extend_from_slice(b"8BPS");
    psd.extend_from_slice(&1_u16.to_be_bytes()); // version 1
    psd.extend_from_slice(&[0_u8; 6]); // reserved
    psd.extend_from_slice(&4_u16.to_be_bytes()); // RGBA
    psd.extend_from_slice(&height.to_be_bytes());
    psd.extend_from_slice(&width.to_be_bytes());
    psd.extend_from_slice(&8_u16.to_be_bytes()); // depth
    psd.extend_from_slice(&3_u16.to_be_bytes()); // RGB mode
    psd.extend_from_slice(&0_u32.to_be_bytes()); // Color Mode Data
    psd.extend_from_slice(&0_u32.to_be_bytes()); // Image Resources

    let mut layer_info = Vec::new();
    layer_info.extend_from_slice(&(layers_bottom_to_top.len() as i16).to_be_bytes());
    for rec in layers_bottom_to_top {
        layer_info.extend_from_slice(rec);
    }

    let lm_len = 4 + layer_info.len();
    psd.extend_from_slice(&(lm_len as u32).to_be_bytes());
    psd.extend_from_slice(&(layer_info.len() as u32).to_be_bytes());
    psd.extend_from_slice(&layer_info);
    psd
}

#[test]
fn test_psd_import_groups_masks_visibility_and_handles_corruption() {
    // Bottom-to-top PSD order: group end -> masked child -> hidden child -> group start.
    let layers = vec![
        encode_psd_layer("</Layer group>", [0, 0, 0, 0], 255, 0, None, Some(3)),
        encode_psd_layer(
            "Portrait",
            [10, 20, 110, 120],
            128,
            0,
            Some([10, 20, 100, 100]),
            None,
        ),
        encode_psd_layer("HiddenBadge", [0, 0, 16, 16], 255, 0x02, None, None),
        encode_psd_layer("HudPanel", [0, 0, 200, 300], 255, 0, None, Some(1)),
    ];
    let bytes = build_synthetic_psd(1920, 1080, &layers);
    let imported = import_psd_bytes("MainHud", &bytes).expect("valid psd");

    assert_eq!(imported.width, 1920);
    assert_eq!(imported.height, 1080);
    assert_eq!(imported.group_count, 1);
    assert_eq!(imported.layer_count, 2);
    assert_eq!(imported.mask_count, 1);
    assert!(imported.warnings.is_empty());

    // Root + HudPanel group + HiddenBadge + Portrait.
    assert_eq!(imported.tree.nodes.len(), 4);
    let group_node = imported
        .tree
        .nodes
        .iter()
        .find(|n| n.name == "HudPanel")
        .expect("group node");
    let portrait = imported
        .tree
        .nodes
        .iter()
        .find(|n| n.name == "Portrait")
        .expect("portrait node");
    let hidden = imported
        .tree
        .nodes
        .iter()
        .find(|n| n.name == "HiddenBadge")
        .expect("hidden node");

    assert_eq!(portrait.parent_guid, Some(group_node.guid));
    assert!(portrait.components.contains_key("UiMask"));
    assert_eq!(
        hidden
            .components
            .get("UiElement")
            .and_then(|c| c.get("visible")),
        Some(&UiPropertyValue::Bool(false))
    );

    // Fault-injection: invalid magic, unsupported version 2, empty buffer, truncated layer.
    assert!(import_psd_bytes("bad", b"").is_err());
    assert!(import_psd_bytes("bad", &[0_u8; 32]).is_err());
    let mut ver2 = bytes.clone();
    ver2[5] = 2;
    assert!(import_psd_bytes("v2", &ver2).is_err());

    let truncated = &bytes[..bytes.len() - 12];
    let partial = import_psd_bytes("partial", truncated).expect("degrades without panic");
    assert!(!partial.warnings.is_empty());
}

#[test]
fn test_svg_import_shapes_colors_and_malformed_resilience() {
    let svg = r##"
    <svg viewBox="0 0 240 120" xmlns="http://www.w3.org/2000/svg">
      <!-- sample comment -->
      <path d="M 10 10 C 20 0 40 0 50 10 L 50 40 Z" fill="#3366ff" stroke="#fff" stroke-width="2" />
      <rect x="60" y="10" width="40" height="24" fill="#ff008880" opacity="0.5" />
      <circle cx="150" cy="60" r="20" fill="none" stroke="#00ff88" stroke-width="3" />
      <ellipse cx="100" cy="60" rx="18" ry="10" fill="rgb(255, 128, 0)" />
      <polygon points="10,90 30,70 50,90" fill="red" />
      <polyline points="60,90 80,75 100,90" fill="none" stroke="cyan" stroke-width="2" />
      <line x1="0" y1="0" x2="240" y2="120" stroke="#aabbcc" stroke-width="1.5" />
      <path d="INVALID_CMD" fill="#ff0000" />
      <rect x="0" y="0" width="-5" height="10" />
      <circle cx="0" cy="0" r="0" />
      <ellipse cx="0" cy="0" rx="0" ry="5" />
      <polygon points="1,2" fill="blue" />
      <line x1="0" y1="0" x2="NaN" y2="10" stroke="#fff" />
      <foreignObject width="10" height="10" />
    </svg>
    "##;
    let imported = import_svg_to_vector_canvas(svg).expect("valid svg");
    assert!((imported.width - 240.0).abs() < 1e-4);
    assert!((imported.height - 120.0).abs() < 1e-4);
    assert_eq!(imported.canvas.shapes.len(), 7);
    assert_eq!(imported.warnings.len(), 7);

    // Malformed root returns Err without panicking.
    assert!(import_svg_to_vector_canvas("not svg at all").is_err());
    assert!(import_svg_to_vector_canvas("").is_err());
}
