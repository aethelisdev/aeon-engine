// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless sprite alpha contour extraction using Marching Squares and closed-ring Douglas-Peucker simplification.

use ae_plugin_api::ColliderShape2D;
use std::collections::BTreeMap;
use std::path::Path;

/// Configuration parameters for extracting simplified 2D collider outlines from RGBA sprite pixels.
///
/// Coordinates are emitted in local 2D space scaled by [`Self::world_size`] and centered relative to
/// [`Self::pivot_normalized`] (with `+Y` pointing upward).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteOutlineConfig {
    /// Minimum pixel alpha value (`0..=255`) treated as solid interior.
    pub alpha_threshold: u8,
    /// Perpendicular tolerance in pixel units used during Douglas-Peucker simplification.
    pub simplify_epsilon_px: f32,
    /// Target physical width and height `[w, h]` of the sprite quad in world units.
    pub world_size: [f32; 2],
    /// Normalized anchor pivot `[px, py]` in `[0.0, 1.0]` (`[0.5, 0.5]` = sprite center, `+Y` up).
    pub pivot_normalized: [f32; 2],
    /// Maximum vertices retained per simplified polygon loop before aggressive reduction.
    pub max_vertices: usize,
    /// Minimum enclosed polygon area (in square world units) required to keep an island loop.
    pub min_island_area: f32,
}

impl Default for SpriteOutlineConfig {
    fn default() -> Self {
        Self {
            alpha_threshold: 128,
            simplify_epsilon_px: 1.25,
            world_size: [1.0, 1.0],
            pivot_normalized: [0.5, 0.5],
            max_vertices: 128,
            min_island_area: 1e-4,
        }
    }
}

impl SpriteOutlineConfig {
    fn validate(&self) -> Result<(), String> {
        if !self.simplify_epsilon_px.is_finite() || self.simplify_epsilon_px < 0.0 {
            return Err("simplify_epsilon_px must be finite and non-negative".to_string());
        }
        if !self.world_size[0].is_finite()
            || !self.world_size[1].is_finite()
            || self.world_size[0] <= 0.0
            || self.world_size[1] <= 0.0
        {
            return Err("world_size components must be finite and positive".to_string());
        }
        if !self.pivot_normalized[0].is_finite() || !self.pivot_normalized[1].is_finite() {
            return Err("pivot_normalized components must be finite".to_string());
        }
        if !self.min_island_area.is_finite() || self.min_island_area < 0.0 {
            return Err("min_island_area must be finite and non-negative".to_string());
        }
        Ok(())
    }
}

/// Extracts simplified counter-clockwise local-space collider polygon loops from an RGBA8 sprite image file.
///
/// # Errors
/// Returns a descriptive diagnostic string when the file cannot be read, decoded, or `config` is invalid.
pub fn extract_sprite_alpha_outlines_from_file(
    path: &Path,
    config: &SpriteOutlineConfig,
) -> Result<Vec<Vec<[f32; 2]>>, String> {
    config.validate()?;
    let dyn_img = image::open(path)
        .map_err(|err| format!("failed to load sprite '{}': {err}", path.display()))?;
    let rgba = dyn_img.to_rgba8();
    extract_sprite_alpha_outlines(rgba.as_raw(), rgba.width(), rgba.height(), config)
}

/// Extracts simplified counter-clockwise local-space polygon outlines from an RGBA8 pixel buffer.
///
/// Solid islands are sorted from largest absolute area to smallest. Nested holes smaller than solid
/// exteriors (clockwise winding prior to filtering) are excluded so collider decomposition receives
/// exterior solid boundaries cleanly.
///
/// # Errors
/// Returns a diagnostic string when dimensions are zero, buffer length does not match `width * height * 4`,
/// or `config` contains invalid numeric bounds.
pub fn extract_sprite_alpha_outlines(
    rgba: &[u8],
    width: u32,
    height: u32,
    config: &SpriteOutlineConfig,
) -> Result<Vec<Vec<[f32; 2]>>, String> {
    config.validate()?;
    if width == 0 || height == 0 {
        return Err("sprite dimensions must be non-zero".to_string());
    }
    let expected_len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| "sprite buffer dimensions overflowed usize".to_string())?;
    if rgba.len() != expected_len {
        return Err(format!(
            "RGBA buffer length mismatch: expected {expected_len}, got {}",
            rgba.len()
        ));
    }

    let raw_loops = trace_marching_squares_loops(rgba, width, height, config.alpha_threshold);
    if raw_loops.is_empty() {
        return Ok(Vec::new());
    }

    let w_f = width as f32;
    let h_f = height as f32;
    let mut ranked: Vec<(f32, Vec<[f32; 2]>)> = Vec::new();

    for loop_q in raw_loops {
        let mut px_pts: Vec<[f32; 2]> = loop_q
            .into_iter()
            .map(|(qx, qy)| {
                [
                    (qx as f32 * 0.5).clamp(0.0, w_f),
                    (qy as f32 * 0.5).clamp(0.0, h_f),
                ]
            })
            .collect();
        prune_collinear_in_place(&mut px_pts, 1e-4);
        if px_pts.len() < 3 {
            continue;
        }

        let mut world_pts: Vec<[f32; 2]> = px_pts
            .into_iter()
            .map(|[px, py]| pixel_to_local_world(px, py, w_f, h_f, config))
            .collect();
        let signed_area = polygon_signed_area(&world_pts);
        // Only keep exterior solids (CCW in Y-up world space); skip internal cutout holes.
        if signed_area <= config.min_island_area {
            continue;
        }

        // Simplify in world-scaled epsilon so DP tolerance stays invariant under aspect ratios.
        let avg_scale = 0.5 * (config.world_size[0] / w_f + config.world_size[1] / h_f);
        let world_eps = config.simplify_epsilon_px * avg_scale;
        if world_eps > 0.0 {
            world_pts = simplify_closed_ring_dp(&world_pts, world_eps);
        }
        prune_collinear_in_place(&mut world_pts, 1e-6);

        let cap = config.max_vertices.max(3);
        if world_pts.len() > cap {
            world_pts = downsample_closed_ring_to_cap(&world_pts, cap, world_eps);
        }

        if world_pts.len() >= 3 {
            ensure_ccw_in_place(&mut world_pts);
            let final_area = polygon_signed_area(&world_pts);
            if final_area > config.min_island_area {
                ranked.push((final_area, world_pts));
            }
        }
    }

    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    Ok(ranked.into_iter().map(|(_, poly)| poly).collect())
}

/// Converts extracted sprite outline loops into a [`ColliderShape2D`] (`Polygon` or `Compound`).
///
/// Returns `None` when `loops` has no valid polygons with at least 3 vertices.
#[must_use]
pub fn build_sprite_outline_shape(
    loops: &[Vec<[f32; 2]>],
    edge_radius: f32,
) -> Option<ColliderShape2D> {
    let radius = if edge_radius.is_finite() {
        edge_radius.max(0.0)
    } else {
        0.0
    };
    let valid_loops: Vec<Vec<[f32; 2]>> = loops
        .iter()
        .filter(|pts| pts.len() >= 3 && pts.iter().all(|p| p[0].is_finite() && p[1].is_finite()))
        .cloned()
        .collect();

    match valid_loops.len() {
        0 => None,
        1 => Some(ColliderShape2D::Polygon {
            points: valid_loops.into_iter().next().unwrap_or_default(),
            edge_radius: radius,
        }),
        _ => Some(ColliderShape2D::Compound {
            parts: valid_loops
                .into_iter()
                .map(|points| ae_plugin_api::CompoundPart2D {
                    position: [0.0, 0.0],
                    rotation_rad: 0.0,
                    shape: ColliderShape2D::Polygon {
                        points,
                        edge_radius: radius,
                    },
                })
                .collect(),
        }),
    }
}

/// Simplifies a closed 2D ring using antipodal splitting followed by Douglas-Peucker recursion.
#[must_use]
pub fn simplify_closed_ring_dp(points: &[[f32; 2]], epsilon: f32) -> Vec<[f32; 2]> {
    if points.len() <= 3 || !epsilon.is_finite() || epsilon <= 0.0 {
        return points.to_vec();
    }

    let mut max_dist_sq = -1.0_f32;
    let mut anchor_a = 0usize;
    let mut anchor_b = 1usize;
    for (i, &pa) in points.iter().enumerate() {
        for (j, &pb) in points.iter().enumerate().skip(i + 1) {
            let dx = pb[0] - pa[0];
            let dy = pb[1] - pa[1];
            let d2 = dx * dx + dy * dy;
            if d2 > max_dist_sq {
                max_dist_sq = d2;
                anchor_a = i;
                anchor_b = j;
            }
        }
    }

    if max_dist_sq <= 1e-12 {
        return points.to_vec();
    }

    let n = points.len();
    let mut half1 = Vec::with_capacity(n);
    let mut idx = anchor_a;
    loop {
        half1.push(points[idx]);
        if idx == anchor_b {
            break;
        }
        idx = (idx + 1) % n;
    }

    let mut half2 = Vec::with_capacity(n);
    let mut idx = anchor_b;
    loop {
        half2.push(points[idx]);
        if idx == anchor_a {
            break;
        }
        idx = (idx + 1) % n;
    }

    let mut out1 = Vec::new();
    dp_open_chain(&half1, epsilon, &mut out1);
    let mut out2 = Vec::new();
    dp_open_chain(&half2, epsilon, &mut out2);

    let mut merged = Vec::with_capacity(out1.len() + out2.len());
    merged.extend_from_slice(&out1[..out1.len().saturating_sub(1)]);
    merged.extend_from_slice(&out2[..out2.len().saturating_sub(1)]);
    if merged.len() < 3 {
        points.to_vec()
    } else {
        merged
    }
}

fn dp_open_chain(chain: &[[f32; 2]], epsilon: f32, out: &mut Vec<[f32; 2]>) {
    if chain.len() <= 2 {
        out.extend_from_slice(chain);
        return;
    }
    let a = chain[0];
    let b = chain[chain.len() - 1];
    let mut max_d = -1.0_f32;
    let mut split_idx = 0usize;
    for (i, &p) in chain.iter().enumerate().take(chain.len() - 1).skip(1) {
        let d = point_segment_distance(p, a, b);
        if d > max_d {
            max_d = d;
            split_idx = i;
        }
    }
    if max_d > epsilon && split_idx > 0 {
        let mut left = Vec::new();
        let mut right = Vec::new();
        dp_open_chain(&chain[..=split_idx], epsilon, &mut left);
        dp_open_chain(&chain[split_idx..], epsilon, &mut right);
        out.extend_from_slice(&left[..left.len().saturating_sub(1)]);
        out.extend_from_slice(&right);
    } else {
        out.push(a);
        out.push(b);
    }
}

fn downsample_closed_ring_to_cap(
    points: &[[f32; 2]],
    max_vertices: usize,
    base_eps: f32,
) -> Vec<[f32; 2]> {
    let mut eps = base_eps.max(1e-4);
    let mut current = points.to_vec();
    for _ in 0..8 {
        if current.len() <= max_vertices {
            return current;
        }
        eps *= 1.65;
        current = simplify_closed_ring_dp(points, eps);
    }
    if current.len() <= max_vertices {
        return current;
    }
    let step = (current.len() as f32 / max_vertices as f32).max(1.0);
    let mut reduced = Vec::with_capacity(max_vertices);
    for i in 0..max_vertices {
        let idx = ((i as f32) * step).floor() as usize;
        if let Some(&pt) = current.get(idx.min(current.len() - 1)) {
            reduced.push(pt);
        }
    }
    reduced
}

#[inline]
fn point_segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    if len_sq <= 1e-12 {
        let dx = p[0] - a[0];
        let dy = p[1] - a[1];
        return (dx * dx + dy * dy).sqrt();
    }
    let cross = (abx * (p[1] - a[1]) - aby * (p[0] - a[0])).abs();
    cross / len_sq.sqrt()
}

#[inline]
fn pixel_to_local_world(
    px: f32,
    py: f32,
    w_f: f32,
    h_f: f32,
    cfg: &SpriteOutlineConfig,
) -> [f32; 2] {
    let u = px / w_f;
    // Flip image top-down row coordinate into +Y-up texture space.
    let v_up = 1.0 - (py / h_f);
    [
        (u - cfg.pivot_normalized[0]) * cfg.world_size[0],
        (v_up - cfg.pivot_normalized[1]) * cfg.world_size[1],
    ]
}

fn polygon_signed_area(pts: &[[f32; 2]]) -> f32 {
    if pts.len() < 3 {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for i in 0..pts.len() {
        let p0 = pts[i];
        let p1 = pts[(i + 1) % pts.len()];
        sum += f64::from(p0[0]) * f64::from(p1[1]) - f64::from(p1[0]) * f64::from(p0[1]);
    }
    (sum * 0.5) as f32
}

fn ensure_ccw_in_place(pts: &mut [[f32; 2]]) {
    if polygon_signed_area(pts) < 0.0 {
        pts.reverse();
    }
}

fn prune_collinear_in_place(pts: &mut Vec<[f32; 2]>, area_eps: f32) {
    let mut changed = true;
    while changed && pts.len() >= 3 {
        changed = false;
        let n = pts.len();
        let mut next = Vec::with_capacity(n);
        for i in 0..n {
            let prev = pts[(i + n - 1) % n];
            let curr = pts[i];
            let fwd = pts[(i + 1) % n];
            let dx1 = curr[0] - prev[0];
            let dy1 = curr[1] - prev[1];
            let dx2 = fwd[0] - curr[0];
            let dy2 = fwd[1] - curr[1];
            let cross = (dx1 * dy2 - dy1 * dx2).abs();
            let dup = (dx1 * dx1 + dy1 * dy1) <= area_eps * area_eps;
            if dup || cross <= area_eps {
                changed = true;
            } else {
                next.push(curr);
            }
        }
        *pts = next;
    }
}

type HalfGridPoint = (i32, i32);

fn trace_marching_squares_loops(
    rgba: &[u8],
    width: u32,
    height: u32,
    threshold: u8,
) -> Vec<Vec<HalfGridPoint>> {
    let pw = width as usize + 2;
    let ph = height as usize + 2;
    let mut solid = vec![false; pw * ph];
    let mut alpha_grid = vec![0_u8; pw * ph];

    for py in 0..height as usize {
        for px in 0..width as usize {
            let alpha = rgba[(py * width as usize + px) * 4 + 3];
            let idx = (py + 1) * pw + (px + 1);
            alpha_grid[idx] = alpha;
            solid[idx] = alpha >= threshold;
        }
    }

    let mut edges: BTreeMap<HalfGridPoint, HalfGridPoint> = BTreeMap::new();
    for gy in 0..(ph - 1) {
        for gx in 0..(pw - 1) {
            let i_tl = gy * pw + gx;
            let i_tr = i_tl + 1;
            let i_bl = (gy + 1) * pw + gx;
            let i_br = i_bl + 1;

            let mask = (u8::from(solid[i_tl]) << 3)
                | (u8::from(solid[i_tr]) << 2)
                | (u8::from(solid[i_br]) << 1)
                | u8::from(solid[i_bl]);

            if mask == 0 || mask == 15 {
                continue;
            }

            // Convert dual-cell indices directly into unpadded half-grid integer space (2 * pixel).
            let cx = gx as i32;
            let cy = gy as i32;
            let edge_pt = |dir: u8| -> HalfGridPoint {
                match dir {
                    0 => (2 * cx, 2 * cy - 1), // Top
                    1 => (2 * cx + 1, 2 * cy), // Right
                    2 => (2 * cx, 2 * cy + 1), // Bottom
                    _ => (2 * cx - 1, 2 * cy), // Left
                }
            };

            let avg_alpha = (u16::from(alpha_grid[i_tl])
                + u16::from(alpha_grid[i_tr])
                + u16::from(alpha_grid[i_br])
                + u16::from(alpha_grid[i_bl]))
                / 4;
            let center_solid = avg_alpha >= u16::from(threshold);

            // Emit directed segments with solid interior on the LEFT in Y-down image space,
            // which maps cleanly to counter-clockwise (signed_area > 0) in +Y-up world space.
            let segs: [(u8, u8); 2] = match mask {
                1 => [(2, 3), (255, 255)],
                2 => [(1, 2), (255, 255)],
                3 => [(1, 3), (255, 255)],
                4 => [(0, 1), (255, 255)],
                5 => {
                    if center_solid {
                        [(0, 3), (2, 1)]
                    } else {
                        [(0, 1), (2, 3)]
                    }
                }
                6 => [(0, 2), (255, 255)],
                7 => [(0, 3), (255, 255)],
                8 => [(3, 0), (255, 255)],
                9 => [(2, 0), (255, 255)],
                10 => {
                    if center_solid {
                        [(1, 0), (3, 2)]
                    } else {
                        [(3, 0), (1, 2)]
                    }
                }
                11 => [(1, 0), (255, 255)],
                12 => [(3, 1), (255, 255)],
                13 => [(2, 1), (255, 255)],
                14 => [(3, 2), (255, 255)],
                _ => [(255, 255), (255, 255)],
            };

            for (from_dir, to_dir) in segs {
                if from_dir < 4 && to_dir < 4 {
                    edges.insert(edge_pt(from_dir), edge_pt(to_dir));
                }
            }
        }
    }

    let mut loops = Vec::new();
    while let Some((&start, _)) = edges.iter().next() {
        let mut ring = Vec::new();
        let mut cur = start;
        let max_steps = edges.len() + 2;
        for _ in 0..max_steps {
            ring.push(cur);
            let Some(next) = edges.remove(&cur) else {
                break;
            };
            if next == start {
                break;
            }
            cur = next;
        }
        if ring.len() >= 3 {
            loops.push(ring);
        }
    }
    loops
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_rgba_canvas(w: u32, h: u32) -> Vec<u8> {
        vec![0_u8; (w as usize) * (h as usize) * 4]
    }

    fn fill_rect_alpha(buf: &mut [u8], w: u32, x0: u32, y0: u32, x1: u32, y1: u32, alpha: u8) {
        for y in y0..y1 {
            for x in x0..x1 {
                let idx = ((y * w + x) as usize) * 4;
                buf[idx] = 255;
                buf[idx + 1] = 255;
                buf[idx + 2] = 255;
                buf[idx + 3] = alpha;
            }
        }
    }

    #[test]
    fn test_extract_l_shape_and_build_compound_multi_island() {
        let w = 32;
        let h = 32;
        let mut buf = make_rgba_canvas(w, h);
        // Solid concave L-shape inside 32x32 sprite.
        fill_rect_alpha(&mut buf, w, 4, 4, 12, 28, 255);
        fill_rect_alpha(&mut buf, w, 4, 20, 26, 28, 255);

        let cfg = SpriteOutlineConfig {
            alpha_threshold: 128,
            simplify_epsilon_px: 1.5,
            world_size: [2.0, 2.0],
            pivot_normalized: [0.5, 0.5],
            max_vertices: 64,
            min_island_area: 1e-4,
        };
        let loops = extract_sprite_alpha_outlines(&buf, w, h, &cfg).expect("extract L outline");
        assert_eq!(loops.len(), 1);
        let poly = &loops[0];
        assert!(
            (5..=10).contains(&poly.len()),
            "L-shape must simplify cleanly, got {} verts: {:?}",
            poly.len(),
            poly
        );
        assert!(polygon_signed_area(poly) > 0.0, "must be CCW");
        for &[x, y] in poly {
            assert!((-1.001..=1.001).contains(&x) && (-1.001..=1.001).contains(&y));
        }

        // Add second disconnected island and build Compound ColliderShape2D.
        fill_rect_alpha(&mut buf, w, 20, 4, 28, 12, 255);
        let multi = extract_sprite_alpha_outlines(&buf, w, h, &cfg).expect("extract 2 islands");
        assert_eq!(multi.len(), 2);
        let shape = build_sprite_outline_shape(&multi, 0.02).expect("compound shape");
        assert!(matches!(shape, ColliderShape2D::Compound { parts } if parts.len() == 2));
    }

    #[test]
    fn test_outline_negative_and_empty_inputs_rejected_safely() {
        let bad_dims = extract_sprite_alpha_outlines(&[], 0, 16, &SpriteOutlineConfig::default());
        assert!(bad_dims.is_err());

        let bad_len =
            extract_sprite_alpha_outlines(&[255; 12], 4, 4, &SpriteOutlineConfig::default());
        assert!(bad_len.is_err());

        let nan_cfg = SpriteOutlineConfig {
            world_size: [f32::NAN, 1.0],
            ..Default::default()
        };
        assert!(extract_sprite_alpha_outlines(&[0; 16], 2, 2, &nan_cfg).is_err());

        // Fully transparent sprite produces zero loops cleanly.
        let empty = make_rgba_canvas(8, 8);
        let loops =
            extract_sprite_alpha_outlines(&empty, 8, 8, &SpriteOutlineConfig::default()).unwrap();
        assert!(loops.is_empty());
        assert_eq!(build_sprite_outline_shape(&loops, 0.0), None);
    }
}
