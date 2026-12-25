// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure safe SVG importer converting `<path>`, `<rect>`, `<circle>`, and `<line>` elements
//! into [`UiVectorCanvas`] components.
//!
//! Reuses [`ae_ui_core::vector::parse_svg_path`] directly so SVG path `d` grammar parsing lives
//! in one authoritative module. Malformed or unsupported elements produce non-fatal warnings
//! without panicking.

use super::svg_transform::{SvgAffine, parse_svg_transform};
use ae_plugin_api::{UiVectorCanvas, UiVectorPathCmd, UiVectorShape};
use ae_ui_core::vector::parse_svg_path;
use std::path::Path;

/// Maximum `<path>` / primitive elements parsed from a single SVG document.
pub const MAX_SVG_IMPORT_SHAPES: usize = 2048;

/// Result produced by [`import_svg_to_vector_canvas`].
#[derive(Debug, Clone, PartialEq)]
pub struct ImportedSvgCanvas {
    /// Document logical width resolved from `width` or `viewBox`.
    pub width: f32,
    /// Document logical height resolved from `height` or `viewBox`.
    pub height: f32,
    /// Populated vector canvas ready for ECS attachment or `.aeuitree` serialization.
    pub canvas: UiVectorCanvas,
    /// Non-fatal diagnostics recorded for skipped/malformed SVG primitives.
    pub warnings: Vec<String>,
}

/// Parses an SVG UTF-8 document into an [`ImportedSvgCanvas`].
///
/// Returns `Err` only when the input does not contain an `<svg ...>` root element; malformed
/// child shapes are skipped safely with entries pushed into [`ImportedSvgCanvas::warnings`].
pub fn import_svg_to_vector_canvas(svg: &str) -> Result<ImportedSvgCanvas, String> {
    let mut width = 0.0_f32;
    let mut height = 0.0_f32;
    let mut found_svg_root = false;
    let mut shapes = Vec::new();
    let mut warnings = Vec::new();
    let mut xform_stack = vec![SvgAffine::IDENTITY];

    for (is_close, is_self_closing, raw_tag) in iter_tags(svg) {
        if is_close {
            if raw_tag.trim().eq_ignore_ascii_case("g") && xform_stack.len() > 1 {
                xform_stack.pop();
            }
            continue;
        }
        let Some((name, attrs)) = split_tag_name_and_attrs(raw_tag) else {
            continue;
        };
        if name.eq_ignore_ascii_case("svg") {
            found_svg_root = true;
            let (w, h) = parse_svg_dimensions(attrs);
            width = w;
            height = h;
            if let Some(root_xform) = find_attr(attrs, "transform") {
                let parsed = parse_svg_transform(root_xform);
                if let Some(root) = xform_stack.first_mut() {
                    *root = parsed;
                }
            }
            continue;
        }
        if name.eq_ignore_ascii_case("g") {
            let parent = *xform_stack.last().unwrap_or(&SvgAffine::IDENTITY);
            let local =
                find_attr(attrs, "transform").map_or(SvgAffine::IDENTITY, parse_svg_transform);
            if !is_self_closing {
                xform_stack.push(parent.mul(local));
            }
            continue;
        }
        if shapes.len() >= MAX_SVG_IMPORT_SHAPES {
            warnings.push(format!(
                "Truncated SVG shapes at limit {MAX_SVG_IMPORT_SHAPES}"
            ));
            break;
        }
        let before_len = shapes.len();
        match name.to_ascii_lowercase().as_str() {
            "path" => import_path_element(attrs, &mut shapes, &mut warnings),
            "rect" => import_rect_element(attrs, &mut shapes, &mut warnings),
            "circle" => import_circle_element(attrs, &mut shapes, &mut warnings),
            "ellipse" => import_ellipse_element(attrs, &mut shapes, &mut warnings),
            "line" => import_line_element(attrs, &mut shapes, &mut warnings),
            "polygon" => import_poly_element(attrs, true, &mut shapes, &mut warnings),
            "polyline" => import_poly_element(attrs, false, &mut shapes, &mut warnings),
            "defs" | "title" | "desc" | "metadata" => {}
            other => warnings.push(format!("Skipped unsupported SVG element <{other}>")),
        }
        let parent = *xform_stack.last().unwrap_or(&SvgAffine::IDENTITY);
        let local = find_attr(attrs, "transform").map_or(SvgAffine::IDENTITY, parse_svg_transform);
        let combined = parent.mul(local);
        if combined != SvgAffine::IDENTITY {
            for shape in &mut shapes[before_len..] {
                combined.apply_to_commands(&mut shape.commands);
            }
        }
    }

    if !found_svg_root {
        return Err("Missing <svg> root element".to_string());
    }
    if width <= 0.0 {
        width = 100.0;
    }
    if height <= 0.0 {
        height = 100.0;
    }

    Ok(ImportedSvgCanvas {
        width,
        height,
        canvas: UiVectorCanvas {
            shapes,
            svg_path: None,
            svg_fill: None,
            svg_stroke: None,
            svg_stroke_width: 0.0,
            tolerance_px: 0.5,
        },
        warnings,
    })
}

/// Reads an SVG file from disk and converts it into an [`ImportedSvgCanvas`].
pub fn import_svg_file(path: &Path) -> Result<ImportedSvgCanvas, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|err| format!("Failed reading SVG '{}': {err}", path.display()))?;
    import_svg_to_vector_canvas(&raw)
}

fn iter_tags(src: &str) -> Vec<(bool, bool, &str)> {
    let mut tags = Vec::new();
    let mut rest = src;
    while let Some(open_idx) = rest.find('<') {
        let after_open = &rest[open_idx + 1..];
        if after_open.starts_with("!--") {
            let Some(end_cmt) = after_open.find("-->") else {
                break;
            };
            rest = &after_open[end_cmt + 3..];
            continue;
        }
        let Some(close_idx) = after_open.find('>') else {
            break;
        };
        let inner = after_open[..close_idx].trim();
        let is_self_closing = inner.ends_with('/');
        let cleaned = inner.strip_suffix('/').unwrap_or(inner).trim();
        if !cleaned.is_empty() && !cleaned.starts_with('?') && !cleaned.starts_with('!') {
            if let Some(name) = cleaned.strip_prefix('/') {
                tags.push((true, false, name.trim()));
            } else {
                tags.push((false, is_self_closing, cleaned));
            }
        }
        rest = &after_open[close_idx + 1..];
    }
    tags
}

fn split_tag_name_and_attrs(tag: &str) -> Option<(&str, &str)> {
    let trimmed = tag.trim();
    if trimmed.is_empty() {
        return None;
    }
    let split_idx = trimmed
        .find(|c: char| c.is_ascii_whitespace())
        .unwrap_or(trimmed.len());
    Some((&trimmed[..split_idx], trimmed[split_idx..].trim()))
}

fn find_attr<'a>(attrs: &'a str, target: &str) -> Option<&'a str> {
    let mut rest = attrs;
    while !rest.is_empty() {
        rest = rest.trim_start();
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let after_eq = rest[eq + 1..].trim_start();
        let quote = after_eq.chars().next()?;
        if quote != '"' && quote != '\'' {
            return None;
        }
        let value_start = &after_eq[quote.len_utf8()..];
        let end_quote = value_start.find(quote)?;
        let value = &value_start[..end_quote];
        if key.eq_ignore_ascii_case(target) {
            return Some(value);
        }
        rest = &value_start[end_quote + quote.len_utf8()..];
    }
    None
}

fn parse_finite_attr(attrs: &str, name: &str) -> Option<f32> {
    let raw = find_attr(attrs, name)?;
    let trimmed = raw.trim().strip_suffix("px").unwrap_or(raw.trim());
    trimmed.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn parse_svg_dimensions(attrs: &str) -> (f32, f32) {
    let mut w = parse_finite_attr(attrs, "width").unwrap_or(0.0).max(0.0);
    let mut h = parse_finite_attr(attrs, "height").unwrap_or(0.0).max(0.0);
    if (w <= 0.0 || h <= 0.0)
        && let Some(vb) = find_attr(attrs, "viewBox")
    {
        let nums: Vec<f32> = vb
            .split(|c: char| c.is_ascii_whitespace() || c == ',')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse::<f32>().ok().filter(|v| v.is_finite()))
            .collect();
        if nums.len() == 4 {
            if w <= 0.0 {
                w = nums[2].max(0.0);
            }
            if h <= 0.0 {
                h = nums[3].max(0.0);
            }
        }
    }
    (w, h)
}

fn parse_paint_color(attrs: &str, paint_key: &str, default: Option<[f32; 4]>) -> Option<[f32; 4]> {
    let Some(raw) = find_attr(attrs, paint_key) else {
        return default;
    };
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("transparent") {
        return None;
    }
    let mut color = parse_hex_color(trimmed)
        .or_else(|| parse_rgb_color(trimmed))
        .or_else(|| parse_named_color(trimmed))
        .or(default)?;
    let alpha_mul = parse_finite_attr(attrs, "opacity")
        .unwrap_or(1.0)
        .clamp(0.0, 1.0);
    color[3] = (color[3] * alpha_mul).clamp(0.0, 1.0);
    Some(color)
}

fn parse_hex_color(hex: &str) -> Option<[f32; 4]> {
    let digits = hex.strip_prefix('#')?;
    match digits.len() {
        3 => {
            let r = u8::from_str_radix(&digits[0..1], 16).ok()?;
            let g = u8::from_str_radix(&digits[1..2], 16).ok()?;
            let b = u8::from_str_radix(&digits[2..3], 16).ok()?;
            Some([
                f32::from(r * 17) / 255.0,
                f32::from(g * 17) / 255.0,
                f32::from(b * 17) / 255.0,
                1.0,
            ])
        }
        6 => {
            let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
            let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
            let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
            Some([
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
                1.0,
            ])
        }
        8 => {
            let r = u8::from_str_radix(&digits[0..2], 16).ok()?;
            let g = u8::from_str_radix(&digits[2..4], 16).ok()?;
            let b = u8::from_str_radix(&digits[4..6], 16).ok()?;
            let a = u8::from_str_radix(&digits[6..8], 16).ok()?;
            Some([
                f32::from(r) / 255.0,
                f32::from(g) / 255.0,
                f32::from(b) / 255.0,
                f32::from(a) / 255.0,
            ])
        }
        _ => None,
    }
}

fn push_shape(
    attrs: &str,
    commands: Vec<UiVectorPathCmd>,
    default_fill: Option<[f32; 4]>,
    shapes: &mut Vec<UiVectorShape>,
) {
    let fill_color = parse_paint_color(attrs, "fill", default_fill);
    let stroke_color = parse_paint_color(attrs, "stroke", None);
    let stroke_width = parse_finite_attr(attrs, "stroke-width")
        .unwrap_or(1.0)
        .max(0.0);
    if fill_color.is_none() && stroke_color.is_none() {
        return;
    }
    shapes.push(UiVectorShape {
        commands,
        fill_color,
        stroke_color,
        stroke_width,
    });
}

fn import_path_element(attrs: &str, shapes: &mut Vec<UiVectorShape>, warnings: &mut Vec<String>) {
    let Some(d) = find_attr(attrs, "d") else {
        warnings.push("Skipped <path> missing 'd' attribute".to_string());
        return;
    };
    match parse_svg_path(d) {
        Ok(commands) if !commands.is_empty() => {
            push_shape(attrs, commands, Some([0.0, 0.0, 0.0, 1.0]), shapes);
        }
        Ok(_) => warnings.push("Skipped empty <path> element".to_string()),
        Err(err) => warnings.push(format!("Skipped invalid <path>: {err}")),
    }
}

fn import_rect_element(attrs: &str, shapes: &mut Vec<UiVectorShape>, warnings: &mut Vec<String>) {
    let x = parse_finite_attr(attrs, "x").unwrap_or(0.0);
    let y = parse_finite_attr(attrs, "y").unwrap_or(0.0);
    let Some(w) = parse_finite_attr(attrs, "width").filter(|v| *v > 0.0) else {
        warnings.push("Skipped <rect> with missing or non-positive width".to_string());
        return;
    };
    let Some(h) = parse_finite_attr(attrs, "height").filter(|v| *v > 0.0) else {
        warnings.push("Skipped <rect> with missing or non-positive height".to_string());
        return;
    };
    let commands = vec![
        UiVectorPathCmd::MoveTo([x, y]),
        UiVectorPathCmd::LineTo([x + w, y]),
        UiVectorPathCmd::LineTo([x + w, y + h]),
        UiVectorPathCmd::LineTo([x, y + h]),
        UiVectorPathCmd::Close,
    ];
    push_shape(attrs, commands, Some([0.0, 0.0, 0.0, 1.0]), shapes);
}

fn import_circle_element(attrs: &str, shapes: &mut Vec<UiVectorShape>, warnings: &mut Vec<String>) {
    let cx = parse_finite_attr(attrs, "cx").unwrap_or(0.0);
    let cy = parse_finite_attr(attrs, "cy").unwrap_or(0.0);
    let Some(r) = parse_finite_attr(attrs, "r").filter(|v| *v > 0.0) else {
        warnings.push("Skipped <circle> with missing or non-positive radius".to_string());
        return;
    };
    // 4-segment cubic Bezier circle approximation (k = 4/3 * (sqrt(2) - 1)).
    let k = r * 0.552_284_8;
    let commands = vec![
        UiVectorPathCmd::MoveTo([cx + r, cy]),
        UiVectorPathCmd::CubicTo {
            ctrl1: [cx + r, cy + k],
            ctrl2: [cx + k, cy + r],
            to: [cx, cy + r],
        },
        UiVectorPathCmd::CubicTo {
            ctrl1: [cx - k, cy + r],
            ctrl2: [cx - r, cy + k],
            to: [cx - r, cy],
        },
        UiVectorPathCmd::CubicTo {
            ctrl1: [cx - r, cy - k],
            ctrl2: [cx - k, cy - r],
            to: [cx, cy - r],
        },
        UiVectorPathCmd::CubicTo {
            ctrl1: [cx + k, cy - r],
            ctrl2: [cx + r, cy - k],
            to: [cx + r, cy],
        },
        UiVectorPathCmd::Close,
    ];
    push_shape(attrs, commands, Some([0.0, 0.0, 0.0, 1.0]), shapes);
}

fn parse_rgb_color(value: &str) -> Option<[f32; 4]> {
    let inner = value
        .strip_prefix("rgba(")
        .or_else(|| value.strip_prefix("rgb("))?
        .strip_suffix(')')?;
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if parts.len() != 3 && parts.len() != 4 {
        return None;
    }
    let parse_chan = |s: &str| -> Option<f32> {
        if let Some(pct) = s.strip_suffix('%') {
            pct.trim()
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| (v / 100.0).clamp(0.0, 1.0))
        } else {
            s.parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .map(|v| (v / 255.0).clamp(0.0, 1.0))
        }
    };
    let r = parse_chan(parts[0])?;
    let g = parse_chan(parts[1])?;
    let b = parse_chan(parts[2])?;
    let a = if let Some(a_str) = parts.get(3) {
        a_str
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())?
            .clamp(0.0, 1.0)
    } else {
        1.0
    };
    Some([r, g, b, a])
}

fn parse_named_color(name: &str) -> Option<[f32; 4]> {
    match name.to_ascii_lowercase().as_str() {
        "black" => Some([0.0, 0.0, 0.0, 1.0]),
        "white" => Some([1.0, 1.0, 1.0, 1.0]),
        "red" => Some([1.0, 0.0, 0.0, 1.0]),
        "green" => Some([0.0, 0.501_960_8, 0.0, 1.0]),
        "lime" => Some([0.0, 1.0, 0.0, 1.0]),
        "blue" => Some([0.0, 0.0, 1.0, 1.0]),
        "yellow" => Some([1.0, 1.0, 0.0, 1.0]),
        "cyan" | "aqua" => Some([0.0, 1.0, 1.0, 1.0]),
        "magenta" | "fuchsia" => Some([1.0, 0.0, 1.0, 1.0]),
        "gray" | "grey" => Some([0.501_960_8, 0.501_960_8, 0.501_960_8, 1.0]),
        "orange" => Some([1.0, 0.647_058_84, 0.0, 1.0]),
        _ => None,
    }
}

fn import_ellipse_element(
    attrs: &str,
    shapes: &mut Vec<UiVectorShape>,
    warnings: &mut Vec<String>,
) {
    let cx = parse_finite_attr(attrs, "cx").unwrap_or(0.0);
    let cy = parse_finite_attr(attrs, "cy").unwrap_or(0.0);
    let Some(rx) = parse_finite_attr(attrs, "rx").filter(|v| *v > 0.0) else {
        warnings.push("Skipped <ellipse> with missing or non-positive rx".to_string());
        return;
    };
    let Some(ry) = parse_finite_attr(attrs, "ry").filter(|v| *v > 0.0) else {
        warnings.push("Skipped <ellipse> with missing or non-positive ry".to_string());
        return;
    };
    let kx = rx * 0.552_284_8;
    let ky = ry * 0.552_284_8;
    let commands = vec![
        UiVectorPathCmd::MoveTo([cx + rx, cy]),
        UiVectorPathCmd::CubicTo {
            ctrl1: [cx + rx, cy + ky],
            ctrl2: [cx + kx, cy + ry],
            to: [cx, cy + ry],
        },
        UiVectorPathCmd::CubicTo {
            ctrl1: [cx - kx, cy + ry],
            ctrl2: [cx - rx, cy + ky],
            to: [cx - rx, cy],
        },
        UiVectorPathCmd::CubicTo {
            ctrl1: [cx - rx, cy - ky],
            ctrl2: [cx - kx, cy - ry],
            to: [cx, cy - ry],
        },
        UiVectorPathCmd::CubicTo {
            ctrl1: [cx + kx, cy - ry],
            ctrl2: [cx + rx, cy - ky],
            to: [cx + rx, cy],
        },
        UiVectorPathCmd::Close,
    ];
    push_shape(attrs, commands, Some([0.0, 0.0, 0.0, 1.0]), shapes);
}

fn import_poly_element(
    attrs: &str,
    close: bool,
    shapes: &mut Vec<UiVectorShape>,
    warnings: &mut Vec<String>,
) {
    let tag = if close { "polygon" } else { "polyline" };
    let Some(raw_points) = find_attr(attrs, "points") else {
        warnings.push(format!("Skipped <{tag}> missing 'points' attribute"));
        return;
    };
    let nums: Vec<f32> = raw_points
        .split(|c: char| c.is_ascii_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse::<f32>().ok().filter(|v| v.is_finite()))
        .collect();
    if nums.len() < 4 || !nums.len().is_multiple_of(2) {
        warnings.push(format!(
            "Skipped <{tag}> with invalid coordinate count ({})",
            nums.len()
        ));
        return;
    }
    let mut commands = Vec::with_capacity(nums.len() / 2 + usize::from(close));
    commands.push(UiVectorPathCmd::MoveTo([nums[0], nums[1]]));
    for pair in nums[2..].as_chunks::<2>().0 {
        commands.push(UiVectorPathCmd::LineTo([pair[0], pair[1]]));
    }
    if close {
        commands.push(UiVectorPathCmd::Close);
    }
    push_shape(
        attrs,
        commands,
        close.then_some([0.0, 0.0, 0.0, 1.0]),
        shapes,
    );
}

fn import_line_element(attrs: &str, shapes: &mut Vec<UiVectorShape>, warnings: &mut Vec<String>) {
    let Some(x1) = parse_finite_attr(attrs, "x1") else {
        warnings.push("Skipped <line> missing finite x1".to_string());
        return;
    };
    let Some(y1) = parse_finite_attr(attrs, "y1") else {
        warnings.push("Skipped <line> missing finite y1".to_string());
        return;
    };
    let Some(x2) = parse_finite_attr(attrs, "x2") else {
        warnings.push("Skipped <line> missing finite x2".to_string());
        return;
    };
    let Some(y2) = parse_finite_attr(attrs, "y2") else {
        warnings.push("Skipped <line> missing finite y2".to_string());
        return;
    };
    push_shape(
        attrs,
        vec![
            UiVectorPathCmd::MoveTo([x1, y1]),
            UiVectorPathCmd::LineTo([x2, y2]),
        ],
        None,
        shapes,
    );
}
