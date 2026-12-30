// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use ae_icons::IconId;
use std::collections::HashSet;

fn extract_attr<'a>(svg: &'a str, name: &str) -> Option<&'a str> {
    let needle = format!("{name}=\"");
    let start = svg.find(&needle)? + needle.len();
    let rest = &svg[start..];
    let end = rest.find('"')?;
    Some(&rest[..end])
}

fn collect_hex_colors(svg: &str) -> Vec<String> {
    let mut colors = Vec::new();
    for attr in ["fill", "stroke"] {
        let needle = format!("{attr}=\"");
        let mut cursor = svg;
        while let Some(pos) = cursor.find(&needle) {
            let after = &cursor[pos + needle.len()..];
            let Some(end) = after.find('"') else {
                break;
            };
            let value = &after[..end];
            if value.starts_with('#') {
                colors.push(value.to_ascii_lowercase());
            }
            cursor = &after[end + 1..];
        }
    }
    colors
}

fn validate_ui_svg(svg: &str, multicolor: bool, grid: u32) -> Result<(), String> {
    if !svg.contains("<svg") || !svg.contains("</svg>") {
        return Err("missing <svg> root element".to_string());
    }
    let expected_vb = format!("0 0 {grid} {grid}");
    match extract_attr(svg, "viewBox") {
        Some(vb) if vb == expected_vb => {}
        other => return Err(format!("expected viewBox '{expected_vb}', got {other:?}")),
    }
    let expected_dim = grid.to_string();
    if extract_attr(svg, "width") != Some(expected_dim.as_str())
        || extract_attr(svg, "height") != Some(expected_dim.as_str())
    {
        return Err(format!("width/height must match grid {grid}"));
    }
    if svg.contains("transform=") || svg.contains("scale(") {
        return Err("UI SVG must not use transform/scale downsampling shortcuts".to_string());
    }
    let colors = collect_hex_colors(svg);
    if colors.is_empty() {
        return Err("UI SVG must specify explicit hex fill/stroke colors".to_string());
    }
    if multicolor {
        if colors.iter().all(|c| c == "#ffffff") {
            return Err("multicolor icon contains only pure white".to_string());
        }
    } else if let Some(bad) = colors.iter().find(|c| c.as_str() != "#ffffff") {
        return Err(format!(
            "monochrome tintable icon contains non-white color '{bad}'"
        ));
    }
    Ok(())
}

#[test]
fn test_icon_catalog_uniqueness_and_lookup_roundtrip() {
    assert_eq!(IconId::ALL.len(), 136);

    let mut seen_discriminants = HashSet::new();
    let mut seen_names = HashSet::new();
    for (idx, &id) in IconId::ALL.iter().enumerate() {
        assert_eq!(id as usize, idx);
        assert!(seen_discriminants.insert(id as u16));
        assert!(seen_names.insert(id.name()));
        assert_eq!(IconId::from_name(id.name()), Some(id));
    }
    assert_eq!(IconId::from_name(""), None);
    assert_eq!(IconId::from_name("does_not_exist"), None);
}

#[test]
fn test_all_embedded_ui_svgs_follow_16px_grid_and_color_rules() {
    for &id in IconId::ALL {
        let svg = std::str::from_utf8(id.svg_bytes()).expect("SVG bytes must be valid UTF-8");
        if let Some(grid) = id.expected_grid_size() {
            assert_eq!(grid, 16, "unexpected UI grid size for {id:?}");
            validate_ui_svg(svg, id.is_multicolor(), grid)
                .unwrap_or_else(|err| panic!("Icon {id:?} ({}) failed: {err}", id.name()));
        } else {
            assert!(svg.contains("<svg") && svg.contains("</svg>"));
            let vb = extract_attr(svg, "viewBox").expect("brand logo must define viewBox");
            let parts: Vec<f32> = vb
                .split_whitespace()
                .map(|p| p.parse::<f32>().expect("numeric viewBox token"))
                .collect();
            assert_eq!(parts.len(), 4);
            assert!(parts[2] > 0.0 && (parts[2] - parts[3]).abs() < 1e-3);
        }
    }
}

#[test]
fn test_validator_rejects_scale_shortcut_wrong_grid_and_gray_monochrome() {
    let scale_hack = r##"<svg width="16" height="16" viewBox="0 0 16 16"><g transform="scale(0.25)"><path fill="#ffffff" d="M0 0h64v64H0z"/></g></svg>"##;
    assert!(validate_ui_svg(scale_hack, false, 16).is_err());

    let wrong_vb = r##"<svg width="16" height="16" viewBox="0 0 64 64"><path fill="#ffffff" d="M0 0h64v64H0z"/></svg>"##;
    assert!(validate_ui_svg(wrong_vb, false, 16).is_err());

    let gray_mono = r##"<svg width="16" height="16" viewBox="0 0 16 16"><path fill="#cccccc" d="M0 0h16v16H0z"/></svg>"##;
    assert!(validate_ui_svg(gray_mono, false, 16).is_err());

    let mislabeled_multicolor = r##"<svg width="16" height="16" viewBox="0 0 16 16"><path fill="#ffffff" d="M0 0h16v16H0z"/></svg>"##;
    assert!(validate_ui_svg(mislabeled_multicolor, true, 16).is_err());

    assert!(validate_ui_svg("", false, 16).is_err());
}
