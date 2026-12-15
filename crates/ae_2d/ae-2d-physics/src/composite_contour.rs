// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Exact fixed-point (`1/256` cell) tile geometry extraction, interval edge cancellation, and loop stitching.

use std::collections::{BTreeMap, BTreeSet};

use ae_plugin_api::TileShape2D;

/// Fixed-point sub-cell resolution (`1` grid unit = `256` integer subunits).
pub const TILE_SUBUNITS: i32 = 256;

/// Half of a fixed-point unit tile (`128` subunits).
pub const TILE_HALF: i32 = 128;

/// Integer 2D coordinate in fixed-point grid subunits (`tile_coord * 256 + local`).
pub type FixedPoint2D = [i32; 2];

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct LineKey {
    cx: i64,
    cy: i64,
    perp: i64,
}

#[derive(Copy, Clone, Debug)]
struct DirectedInterval {
    t_min: i64,
    t_max: i64,
    dir: i32,
}

fn gcd_i64(mut a: i64, mut b: i64) -> i64 {
    a = a.abs();
    b = b.abs();
    while b != 0 {
        let rem = a % b;
        a = b;
        b = rem;
    }
    a
}

fn i64_cross(ax: i64, ay: i64, bx: i64, by: i64) -> i64 {
    ax * by - ay * bx
}

fn i64_dot(ax: i64, ay: i64, bx: i64, by: i64) -> i64 {
    ax * bx + ay * by
}

fn signed_area_twice(poly: &[FixedPoint2D]) -> i64 {
    let n = poly.len();
    if n < 3 {
        return 0;
    }
    let mut sum = 0_i64;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        sum += i64::from(a[0]) * i64::from(b[1]) - i64::from(b[0]) * i64::from(a[1]);
    }
    sum
}

/// Appends the local `[0..=256]` CCW polygon for `tile` if valid and non-degenerate.
pub fn tile_local_polygon_ccw(
    tile: TileShape2D,
    custom_palette: &[Vec<[i32; 2]>],
    out: &mut Vec<FixedPoint2D>,
) -> bool {
    out.clear();
    match tile {
        TileShape2D::Empty => return false,
        TileShape2D::Full => {
            out.extend_from_slice(&[
                [0, 0],
                [TILE_SUBUNITS, 0],
                [TILE_SUBUNITS, TILE_SUBUNITS],
                [0, TILE_SUBUNITS],
            ]);
        }
        TileShape2D::HalfBottom => {
            out.extend_from_slice(&[
                [0, 0],
                [TILE_SUBUNITS, 0],
                [TILE_SUBUNITS, TILE_HALF],
                [0, TILE_HALF],
            ]);
        }
        TileShape2D::HalfTop => {
            out.extend_from_slice(&[
                [0, TILE_HALF],
                [TILE_SUBUNITS, TILE_HALF],
                [TILE_SUBUNITS, TILE_SUBUNITS],
                [0, TILE_SUBUNITS],
            ]);
        }
        TileShape2D::HalfLeft => {
            out.extend_from_slice(&[
                [0, 0],
                [TILE_HALF, 0],
                [TILE_HALF, TILE_SUBUNITS],
                [0, TILE_SUBUNITS],
            ]);
        }
        TileShape2D::HalfRight => {
            out.extend_from_slice(&[
                [TILE_HALF, 0],
                [TILE_SUBUNITS, 0],
                [TILE_SUBUNITS, TILE_SUBUNITS],
                [TILE_HALF, TILE_SUBUNITS],
            ]);
        }
        TileShape2D::Slope45UpRight => {
            out.extend_from_slice(&[[0, 0], [TILE_SUBUNITS, 0], [TILE_SUBUNITS, TILE_SUBUNITS]]);
        }
        TileShape2D::Slope45UpLeft => {
            out.extend_from_slice(&[[0, 0], [TILE_SUBUNITS, 0], [0, TILE_SUBUNITS]]);
        }
        TileShape2D::Custom(idx) => {
            let Some(poly) = custom_palette.get(usize::from(idx)) else {
                return false;
            };
            if poly.len() < 3 {
                return false;
            }
            out.extend_from_slice(poly);
            let area = signed_area_twice(out);
            if area == 0 {
                out.clear();
                return false;
            }
            if area < 0 {
                out.reverse();
            }
        }
    }
    true
}

/// Emits world-grid-shifted CCW tile polygons into exact integer subunit coordinates (`1/256` cell).
pub fn collect_chunk_ccw_polygons(
    chunk_origin_tile: [i32; 2],
    chunk_cols: u16,
    tiles: &[TileShape2D],
    custom_palette: &[Vec<[i32; 2]>],
) -> Vec<Vec<FixedPoint2D>> {
    let cols = i32::from(chunk_cols.max(1));
    let mut polys = Vec::new();
    let mut scratch = Vec::with_capacity(8);

    for (idx, &tile) in tiles.iter().enumerate() {
        if !tile_local_polygon_ccw(tile, custom_palette, &mut scratch) {
            continue;
        }
        let lx = (idx as i32) % cols;
        let ly = (idx as i32) / cols;
        let ox = (chunk_origin_tile[0] + lx) * TILE_SUBUNITS;
        let oy = (chunk_origin_tile[1] + ly) * TILE_SUBUNITS;

        let world_poly = scratch.iter().map(|&[px, py]| [ox + px, oy + py]).collect();
        polys.push(world_poly);
    }
    polys
}

/// Extracts exact exterior and hole boundary loops from tile polygons by canceling overlapping
/// opposite edges using 1D integer interval arithmetic and merging collinear runs.
pub fn extract_clean_outlines_fixed(polygons: &[Vec<FixedPoint2D>]) -> Vec<Vec<FixedPoint2D>> {
    let mut line_buckets: BTreeMap<LineKey, (BTreeMap<i64, FixedPoint2D>, Vec<DirectedInterval>)> =
        BTreeMap::new();

    for poly in polygons {
        let n = poly.len();
        if n < 3 {
            continue;
        }
        for i in 0..n {
            let p = poly[i];
            let q = poly[(i + 1) % n];
            if p == q {
                continue;
            }
            let dx = i64::from(q[0]) - i64::from(p[0]);
            let dy = i64::from(q[1]) - i64::from(p[1]);
            let g = gcd_i64(dx, dy);
            let ux = dx / g;
            let uy = dy / g;

            let (cx, cy, dir) = if ux > 0 || (ux == 0 && uy > 0) {
                (ux, uy, 1_i32)
            } else {
                (-ux, -uy, -1_i32)
            };
            let px = i64::from(p[0]);
            let py = i64::from(p[1]);
            let qx = i64::from(q[0]);
            let qy = i64::from(q[1]);
            let perp = cx * py - cy * px;
            let tp = cx * px + cy * py;
            let tq = cx * qx + cy * qy;
            let (t_min, t_max) = if tp < tq { (tp, tq) } else { (tq, tp) };

            let entry = line_buckets.entry(LineKey { cx, cy, perp }).or_default();
            entry.0.insert(tp, p);
            entry.0.insert(tq, q);
            entry.1.push(DirectedInterval { t_min, t_max, dir });
        }
    }

    let mut outgoing: BTreeMap<FixedPoint2D, Vec<FixedPoint2D>> = BTreeMap::new();
    for (_key, (pts_by_t, intervals)) in line_buckets {
        let coords: Vec<i64> = pts_by_t.keys().copied().collect();
        if coords.len() < 2 {
            continue;
        }
        for win in coords.windows(2) {
            let a_t = win[0];
            let b_t = win[1];
            let mut net = 0_i32;
            for seg in &intervals {
                if seg.t_min <= a_t && seg.t_max >= b_t {
                    net += seg.dir;
                }
            }
            if net == 0 {
                continue;
            }
            let pt_a = pts_by_t[&a_t];
            let pt_b = pts_by_t[&b_t];
            if net > 0 {
                for _ in 0..net {
                    outgoing.entry(pt_a).or_default().push(pt_b);
                }
            } else {
                for _ in 0..(-net) {
                    outgoing.entry(pt_b).or_default().push(pt_a);
                }
            }
        }
    }

    let raw_loops = stitch_directed_loops(&mut outgoing);
    raw_loops
        .into_iter()
        .filter_map(simplify_collinear_closed_loop)
        .collect()
}

fn stitch_directed_loops(
    outgoing: &mut BTreeMap<FixedPoint2D, Vec<FixedPoint2D>>,
) -> Vec<Vec<FixedPoint2D>> {
    let mut loops = Vec::new();
    let keys: BTreeSet<FixedPoint2D> = outgoing.keys().copied().collect();

    for start in keys {
        loop {
            let first_next = {
                let Some(nexts) = outgoing.get_mut(&start) else {
                    break;
                };
                if nexts.is_empty() {
                    break;
                }
                nexts.remove(0)
            };

            let mut chain = vec![start, first_next];
            let mut prev = start;
            let mut curr = first_next;

            while curr != start {
                let Some(candidates) = outgoing.get_mut(&curr) else {
                    break;
                };
                if candidates.is_empty() {
                    break;
                }
                let pick_idx = if candidates.len() == 1 {
                    0
                } else {
                    select_tightest_turn(prev, curr, candidates)
                };
                let next = candidates.remove(pick_idx);
                if candidates.is_empty() {
                    outgoing.remove(&curr);
                }
                prev = curr;
                curr = next;
                if curr != start {
                    chain.push(curr);
                }
            }

            if outgoing.get(&start).is_some_and(Vec::is_empty) {
                outgoing.remove(&start);
            }

            if chain.len() >= 3 && curr == start {
                loops.push(chain);
            }
        }
    }
    loops
}

fn select_tightest_turn(
    prev: FixedPoint2D,
    curr: FixedPoint2D,
    candidates: &[FixedPoint2D],
) -> usize {
    let in_x = i64::from(curr[0]) - i64::from(prev[0]);
    let in_y = i64::from(curr[1]) - i64::from(prev[1]);

    let mut best_idx = 0_usize;
    for idx in 1..candidates.len() {
        if prefers_rightmost(in_x, in_y, curr, candidates[idx], candidates[best_idx]) {
            best_idx = idx;
        }
    }
    best_idx
}

fn prefers_rightmost(
    in_x: i64,
    in_y: i64,
    curr: FixedPoint2D,
    cand: FixedPoint2D,
    best: FixedPoint2D,
) -> bool {
    let ax = i64::from(cand[0]) - i64::from(curr[0]);
    let ay = i64::from(cand[1]) - i64::from(curr[1]);
    let bx = i64::from(best[0]) - i64::from(curr[0]);
    let by = i64::from(best[1]) - i64::from(curr[1]);

    // Compare half-planes relative to incoming forward direction `(in_x, in_y)`:
    // Right turns (`cross < 0`) precede left turns (`cross > 0`) for clean non-crossing pinch loops.
    let ca = i64_cross(in_x, in_y, ax, ay);
    let cb = i64_cross(in_x, in_y, bx, by);
    let half_a = ca > 0 || (ca == 0 && i64_dot(in_x, in_y, ax, ay) < 0);
    let half_b = cb > 0 || (cb == 0 && i64_dot(in_x, in_y, bx, by) < 0);
    if half_a != half_b {
        return !half_a;
    }
    i64_cross(ax, ay, bx, by) > 0
}

fn simplify_collinear_closed_loop(mut pts: Vec<FixedPoint2D>) -> Option<Vec<FixedPoint2D>> {
    let mut changed = true;
    while changed && pts.len() >= 3 {
        changed = false;
        let n = pts.len();
        let mut kept = Vec::with_capacity(n);
        for i in 0..n {
            let prev = pts[(i + n - 1) % n];
            let curr = pts[i];
            let next = pts[(i + 1) % n];
            let dx1 = i64::from(curr[0]) - i64::from(prev[0]);
            let dy1 = i64::from(curr[1]) - i64::from(prev[1]);
            let dx2 = i64::from(next[0]) - i64::from(curr[0]);
            let dy2 = i64::from(next[1]) - i64::from(curr[1]);
            let collinear_forward =
                i64_cross(dx1, dy1, dx2, dy2) == 0 && i64_dot(dx1, dy1, dx2, dy2) > 0;
            if collinear_forward {
                changed = true;
            } else {
                kept.push(curr);
            }
        }
        pts = kept;
    }
    if pts.len() >= 3 { Some(pts) } else { None }
}
