// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure Safe Rust Multi-channel + True Signed Distance Field (`MTSDF`) glyph rasterizer.
//!
//! Converts `cosmic_text` vector glyph outlines (`Command` streams) into 4-channel RGBA8 distance
//! tiles where `RGB` encodes sharp-corner multi-channel SDF (`median(R, G, B)` = exact edge) and
//! `A` encodes isotropic true SDF normalized around neutral byte `127` for outline, soft drop
//! shadow, and dilated underlay compositing.

use cosmic_text::Command;

/// Default canonical font size in outline units used when rasterizing MSDF glyph tiles.
pub const MSDF_REFERENCE_FONT_SIZE: f32 = 36.0;

/// Default distance field range in MSDF atlas texels spanning `[-0.5 * range, +0.5 * range]`.
pub const MSDF_PX_RANGE: f32 = 6.0;

/// Neutral byte encoding signed distance `0.0` (`127.0 / 255.0`) without rounding bias.
pub const MSDF_EDGE_BYTE: u8 = 127;

const DEFAULT_PADDING_TEXELS: f32 = 3.0;
const EDGE_COLOR_SEQUENCE: [u8; 3] = [0b101, 0b110, 0b011];
const ALL_CHANNELS_MASK: u8 = 0b111;

/// Rasterized RGBA8 MTSDF tile paired with outline-space placement metrics.
#[derive(Debug, Clone, PartialEq)]
pub struct MsdfRasterizedGlyph {
    /// Tile width in atlas texels.
    pub width: u32,
    /// Tile height in atlas texels.
    pub height: u32,
    /// Interleaved `RGBA8` pixels (`RGB` = MSDF, `A` = true SDF).
    pub rgba8: Vec<u8>,
    /// Left offset in outline units (`MSDF_REFERENCE_FONT_SIZE`) including border padding.
    pub outline_left: f32,
    /// Top offset above baseline in outline units (`MSDF_REFERENCE_FONT_SIZE`) including padding.
    pub outline_top: f32,
    /// Width of the padded tile in outline units (`MSDF_REFERENCE_FONT_SIZE`).
    pub outline_width: f32,
    /// Height of the padded tile in outline units (`MSDF_REFERENCE_FONT_SIZE`).
    pub outline_height: f32,
    /// Signed distance field range measured in atlas texels.
    pub px_range: f32,
}

#[derive(Debug, Clone, Copy)]
struct Vec2f {
    x: f32,
    y: f32,
}

impl Vec2f {
    const ZERO: Self = Self { x: 0.0, y: 0.0 };

    const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }

    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }

    fn scale(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s)
    }

    fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y
    }

    fn cross(self, o: Self) -> f32 {
        self.x * o.y - self.y * o.x
    }

    fn len(self) -> f32 {
        self.x.hypot(self.y)
    }

    fn normalized(self) -> Self {
        let l = self.len();
        if l > 1e-6 {
            Self::new(self.x / l, self.y / l)
        } else {
            Self::ZERO
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum EdgeKind {
    Line(Vec2f, Vec2f),
    Quad(Vec2f, Vec2f, Vec2f),
    Cubic(Vec2f, Vec2f, Vec2f, Vec2f),
}

#[derive(Debug, Clone, Copy)]
struct ColoredEdge {
    kind: EdgeKind,
    channels: u8,
}

#[derive(Debug, Clone, Copy)]
struct DistanceSample {
    abs_dist: f32,
    pseudo_dist: f32,
    ortho: f32,
}

impl Default for DistanceSample {
    fn default() -> Self {
        Self {
            abs_dist: f32::INFINITY,
            pseudo_dist: -f32::INFINITY,
            ortho: 0.0,
        }
    }
}

/// Generates an MTSDF RGBA8 tile from a `cosmic_text` outline [`Command`] sequence.
///
/// Returns `None` for empty glyphs (e.g., whitespace) or non-finite parameters.
#[must_use]
pub fn generate_msdf_glyph(
    commands: &[Command],
    max_tile_size: u32,
    px_range: f32,
) -> Option<MsdfRasterizedGlyph> {
    if commands.is_empty() || !px_range.is_finite() || px_range <= 0.5 || max_tile_size < 16 {
        return None;
    }

    let mut contours = extract_contours(commands);
    if contours.is_empty() {
        return None;
    }

    // Normalize global orientation so outer contours are strictly CCW regardless of TTF/CFF origin.
    let total_area: f32 = contours.iter().map(|c| contour_signed_area(c)).sum();
    if total_area < 0.0 {
        for contour in &mut contours {
            reverse_contour(contour);
        }
    }
    assign_edge_colors(&mut contours);

    let [min_x, min_y, max_x, max_y] = contours_bbox(&contours)?;
    let raw_w = (max_x - min_x).max(1e-3);
    let raw_h = (max_y - min_y).max(1e-3);
    let pad = DEFAULT_PADDING_TEXELS.max(px_range * 0.5);
    let inner_budget = (max_tile_size.clamp(16, 96) as f32) - pad * 2.0;
    let texel_scale = (inner_budget / raw_w.max(raw_h)).max(0.25);

    let tile_w = (raw_w * texel_scale + pad * 2.0).ceil().clamp(8.0, 128.0) as u32;
    let tile_h = (raw_h * texel_scale + pad * 2.0).ceil().clamp(8.0, 128.0) as u32;
    let outline_range = px_range / texel_scale;

    let mut rgba8 = vec![0_u8; (tile_w as usize) * (tile_h as usize) * 4];
    for ty in 0..tile_h {
        let oy = max_y - ((ty as f32 + 0.5) - pad) / texel_scale;
        for tx in 0..tile_w {
            let ox = min_x + ((tx as f32 + 0.5) - pad) / texel_scale;
            let px = evaluate_pixel_mtsdf(&contours, Vec2f::new(ox, oy), outline_range);
            let off = ((ty * tile_w + tx) * 4) as usize;
            rgba8[off..off + 4].copy_from_slice(&px);
        }
    }

    Some(MsdfRasterizedGlyph {
        width: tile_w,
        height: tile_h,
        rgba8,
        outline_left: min_x - pad / texel_scale,
        outline_top: max_y + pad / texel_scale,
        outline_width: (tile_w as f32) / texel_scale,
        outline_height: (tile_h as f32) / texel_scale,
        px_range,
    })
}

fn extract_contours(commands: &[Command]) -> Vec<Vec<ColoredEdge>> {
    let mut contours: Vec<Vec<ColoredEdge>> = Vec::new();
    let mut current: Vec<ColoredEdge> = Vec::new();
    let mut cursor = Vec2f::ZERO;
    let mut start = Vec2f::ZERO;

    for cmd in commands {
        match *cmd {
            Command::MoveTo(p) => {
                if !current.is_empty() {
                    contours.push(std::mem::take(&mut current));
                }
                cursor = Vec2f::new(p.x, p.y);
                start = cursor;
            }
            Command::LineTo(p) => {
                let target = Vec2f::new(p.x, p.y);
                if target.sub(cursor).len() > 1e-4 {
                    current.push(ColoredEdge {
                        kind: EdgeKind::Line(cursor, target),
                        channels: ALL_CHANNELS_MASK,
                    });
                    cursor = target;
                }
            }
            Command::QuadTo(c, p) => {
                let ctrl = Vec2f::new(c.x, c.y);
                let target = Vec2f::new(p.x, p.y);
                if target.sub(cursor).len() > 1e-4 || ctrl.sub(cursor).len() > 1e-4 {
                    current.push(ColoredEdge {
                        kind: EdgeKind::Quad(cursor, ctrl, target),
                        channels: ALL_CHANNELS_MASK,
                    });
                    cursor = target;
                }
            }
            Command::CurveTo(c1, c2, p) => {
                let p1 = Vec2f::new(c1.x, c1.y);
                let p2 = Vec2f::new(c2.x, c2.y);
                let target = Vec2f::new(p.x, p.y);
                if target.sub(cursor).len() > 1e-4 || p1.sub(cursor).len() > 1e-4 {
                    current.push(ColoredEdge {
                        kind: EdgeKind::Cubic(cursor, p1, p2, target),
                        channels: ALL_CHANNELS_MASK,
                    });
                    cursor = target;
                }
            }
            Command::Close => {
                if start.sub(cursor).len() > 1e-4 {
                    current.push(ColoredEdge {
                        kind: EdgeKind::Line(cursor, start),
                        channels: ALL_CHANNELS_MASK,
                    });
                }
                if !current.is_empty() {
                    contours.push(std::mem::take(&mut current));
                }
                cursor = start;
            }
        }
    }
    if !current.is_empty() {
        contours.push(current);
    }
    contours
}

fn contour_signed_area(contour: &[ColoredEdge]) -> f32 {
    let mut sum = 0.0_f32;
    for edge in contour {
        let (a, b) = edge_endpoints(edge.kind);
        sum += a.cross(b);
    }
    sum * 0.5
}

fn reverse_contour(contour: &mut [ColoredEdge]) {
    contour.reverse();
    for edge in contour {
        edge.kind = match edge.kind {
            EdgeKind::Line(a, b) => EdgeKind::Line(b, a),
            EdgeKind::Quad(a, c, b) => EdgeKind::Quad(b, c, a),
            EdgeKind::Cubic(a, c1, c2, b) => EdgeKind::Cubic(b, c2, c1, a),
        };
    }
}

fn assign_edge_colors(contours: &mut [Vec<ColoredEdge>]) {
    for contour in contours {
        if contour.len() <= 2 {
            for (idx, edge) in contour.iter_mut().enumerate() {
                edge.channels = EDGE_COLOR_SEQUENCE[idx % EDGE_COLOR_SEQUENCE.len()];
            }
            continue;
        }
        let mut color_idx = 0usize;
        let len = contour.len();
        for idx in 0..len {
            let prev = contour[(idx + len - 1) % len].kind;
            let curr = contour[idx].kind;
            if idx > 0 && is_sharp_corner(prev, curr) {
                color_idx = (color_idx + 1) % EDGE_COLOR_SEQUENCE.len();
            }
            contour[idx].channels = EDGE_COLOR_SEQUENCE[color_idx];
        }
        if len >= 2 && contour[0].channels == contour[len - 1].channels {
            contour[len - 1].channels = EDGE_COLOR_SEQUENCE[(color_idx + 1) % 3];
        }
    }
}

fn is_sharp_corner(prev: EdgeKind, curr: EdgeKind) -> bool {
    let (_, t_out) = edge_tangents(prev);
    let (t_in, _) = edge_tangents(curr);
    t_out.dot(t_in) < 0.707 || t_out.cross(t_in).abs() > 0.707
}

fn edge_endpoints(kind: EdgeKind) -> (Vec2f, Vec2f) {
    match kind {
        EdgeKind::Line(a, b) => (a, b),
        EdgeKind::Quad(a, _, b) => (a, b),
        EdgeKind::Cubic(a, _, _, b) => (a, b),
    }
}

fn edge_tangents(kind: EdgeKind) -> (Vec2f, Vec2f) {
    match kind {
        EdgeKind::Line(a, b) => {
            let dir = b.sub(a).normalized();
            (dir, dir)
        }
        EdgeKind::Quad(a, c, b) => {
            let t0 = c.sub(a);
            let t1 = b.sub(c);
            let start = if t0.len() > 1e-5 { t0 } else { b.sub(a) };
            let end = if t1.len() > 1e-5 { t1 } else { b.sub(a) };
            (start.normalized(), end.normalized())
        }
        EdgeKind::Cubic(a, c1, c2, b) => {
            let t0 = c1.sub(a);
            let t1 = b.sub(c2);
            let start = if t0.len() > 1e-5 { t0 } else { b.sub(a) };
            let end = if t1.len() > 1e-5 { t1 } else { b.sub(a) };
            (start.normalized(), end.normalized())
        }
    }
}

fn contours_bbox(contours: &[Vec<ColoredEdge>]) -> Option<[f32; 4]> {
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    let mut push = |p: Vec2f| {
        if p.x.is_finite() && p.y.is_finite() {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
    };
    for contour in contours {
        for edge in contour {
            match edge.kind {
                EdgeKind::Line(a, b) => {
                    push(a);
                    push(b);
                }
                EdgeKind::Quad(a, c, b) => {
                    push(a);
                    push(c);
                    push(b);
                }
                EdgeKind::Cubic(a, c1, c2, b) => {
                    push(a);
                    push(c1);
                    push(c2);
                    push(b);
                }
            }
        }
    }
    if min_x.is_finite() && min_y.is_finite() && max_x.is_finite() && max_y.is_finite() {
        Some([min_x, min_y, max_x, max_y])
    } else {
        None
    }
}

fn evaluate_pixel_mtsdf(
    contours: &[Vec<ColoredEdge>],
    point: Vec2f,
    outline_range: f32,
) -> [u8; 4] {
    let mut ch = [DistanceSample::default(); 3];
    let mut true_sample = DistanceSample::default();
    let mut winding: i32 = 0;

    for contour in contours {
        for edge in contour {
            winding += edge_winding_contribution(edge.kind, point);
            let sample = evaluate_edge_distance(edge.kind, point);
            update_min_sample(&mut true_sample, sample);
            if (edge.channels & 0b001) != 0 {
                update_min_sample(&mut ch[0], sample);
            }
            if (edge.channels & 0b010) != 0 {
                update_min_sample(&mut ch[1], sample);
            }
            if (edge.channels & 0b100) != 0 {
                update_min_sample(&mut ch[2], sample);
            }
        }
    }

    let is_inside = winding != 0;
    let true_dist = if true_sample.abs_dist.is_finite() {
        if is_inside {
            true_sample.abs_dist
        } else {
            -true_sample.abs_dist
        }
    } else {
        -outline_range
    };

    let channel_dist = |s: DistanceSample| -> f32 {
        if s.abs_dist.is_finite() {
            s.pseudo_dist
        } else {
            true_dist
        }
    };
    let mut dr = channel_dist(ch[0]);
    let mut dg = channel_dist(ch[1]);
    let mut db = channel_dist(ch[2]);
    let med = median3(dr, dg, db);
    if (med > 0.0) != is_inside {
        // Fallback degenerate multi-channel mismatch onto verified true SDF sign cleanly.
        dr = true_dist;
        dg = true_dist;
        db = true_dist;
    }

    [
        quantize_sdf(dr, outline_range),
        quantize_sdf(dg, outline_range),
        quantize_sdf(db, outline_range),
        quantize_sdf(true_dist, outline_range),
    ]
}

fn update_min_sample(best: &mut DistanceSample, cand: DistanceSample) {
    let cmp_abs = cand.abs_dist - best.abs_dist;
    if cmp_abs < -1e-5 || (cmp_abs.abs() <= 1e-5 && cand.ortho > best.ortho) {
        *best = cand;
    }
}

fn evaluate_edge_distance(kind: EdgeKind, point: Vec2f) -> DistanceSample {
    match kind {
        EdgeKind::Line(a, b) => evaluate_line_distance(a, b, point),
        EdgeKind::Quad(a, c, b) => evaluate_sampled_curve(point, 8, |t| eval_quad(a, c, b, t)),
        EdgeKind::Cubic(a, c1, c2, b) => {
            evaluate_sampled_curve(point, 10, |t| eval_cubic(a, c1, c2, b, t))
        }
    }
}

fn evaluate_line_distance(a: Vec2f, b: Vec2f, point: Vec2f) -> DistanceSample {
    let ab = b.sub(a);
    let ab_len2 = ab.dot(ab);
    if ab_len2 <= 1e-8 {
        return DistanceSample::default();
    }
    let ap = point.sub(a);
    let t = ap.dot(ab) / ab_len2;
    let clamped_t = t.clamp(0.0, 1.0);
    let closest = a.add(ab.scale(clamped_t));
    let diff = point.sub(closest);
    let dir = ab.normalized();
    // CCW contour: interior lies on the LEFT of edge direction (dir.cross(diff) > 0).
    let sign = if dir.cross(ap) >= 0.0 { 1.0 } else { -1.0 };
    let abs_dist = diff.len();
    let ortho = if (0.0..=1.0).contains(&t) {
        1.0
    } else {
        (diff.normalized().dot(dir)).abs()
    };
    let pseudo_dist = sign * dir.cross(ap).abs();
    let signed_dist = sign * abs_dist;
    DistanceSample {
        abs_dist,
        pseudo_dist: if (0.0..=1.0).contains(&t) {
            signed_dist
        } else {
            pseudo_dist
        },
        ortho,
    }
}

fn evaluate_sampled_curve<F>(point: Vec2f, steps: usize, eval: F) -> DistanceSample
where
    F: Fn(f32) -> (Vec2f, Vec2f),
{
    let mut best_t = 0.0_f32;
    let mut best_dist2 = f32::INFINITY;
    for i in 0..=steps {
        let t = (i as f32) / (steps as f32);
        let (pos, _) = eval(t);
        let d2 = point.sub(pos).dot(point.sub(pos));
        if d2 < best_dist2 {
            best_dist2 = d2;
            best_t = t;
        }
    }
    let mut t = best_t;
    for _ in 0..4 {
        let (pos, tan) = eval(t);
        let denom = tan.dot(tan);
        if denom <= 1e-8 {
            break;
        }
        let delta = point.sub(pos).dot(tan) / denom;
        t = (t + delta).clamp(0.0, 1.0);
    }
    let (closest, tan) = eval(t);
    let dir = tan.normalized();
    let diff = point.sub(closest);
    let abs_dist = diff.len();
    let sign = if dir.cross(diff) >= 0.0 { 1.0 } else { -1.0 };
    let signed_dist = sign * abs_dist;
    DistanceSample {
        abs_dist,
        pseudo_dist: signed_dist,
        ortho: if t > 0.0 && t < 1.0 {
            1.0
        } else {
            diff.normalized().dot(dir).abs()
        },
    }
}

fn eval_quad(a: Vec2f, c: Vec2f, b: Vec2f, t: f32) -> (Vec2f, Vec2f) {
    let u = 1.0 - t;
    let pos = a.scale(u * u).add(c.scale(2.0 * u * t)).add(b.scale(t * t));
    let tan = c.sub(a).scale(2.0 * u).add(b.sub(c).scale(2.0 * t));
    (pos, tan)
}

fn eval_cubic(a: Vec2f, c1: Vec2f, c2: Vec2f, b: Vec2f, t: f32) -> (Vec2f, Vec2f) {
    let u = 1.0 - t;
    let pos = a
        .scale(u * u * u)
        .add(c1.scale(3.0 * u * u * t))
        .add(c2.scale(3.0 * u * t * t))
        .add(b.scale(t * t * t));
    let tan = c1
        .sub(a)
        .scale(3.0 * u * u)
        .add(c2.sub(c1).scale(6.0 * u * t))
        .add(b.sub(c2).scale(3.0 * t * t));
    (pos, tan)
}

fn edge_winding_contribution(kind: EdgeKind, p: Vec2f) -> i32 {
    match kind {
        EdgeKind::Line(a, b) => segment_winding(a, b, p),
        EdgeKind::Quad(a, c, b) => {
            let mut sum = 0;
            let mut prev = a;
            for i in 1..=6 {
                let (curr, _) = eval_quad(a, c, b, (i as f32) / 6.0);
                sum += segment_winding(prev, curr, p);
                prev = curr;
            }
            sum
        }
        EdgeKind::Cubic(a, c1, c2, b) => {
            let mut sum = 0;
            let mut prev = a;
            for i in 1..=8 {
                let (curr, _) = eval_cubic(a, c1, c2, b, (i as f32) / 8.0);
                sum += segment_winding(prev, curr, p);
                prev = curr;
            }
            sum
        }
    }
}

fn segment_winding(a: Vec2f, b: Vec2f, p: Vec2f) -> i32 {
    if a.y <= p.y {
        if b.y > p.y && b.sub(a).cross(p.sub(a)) > 0.0 {
            return 1;
        }
    } else if b.y <= p.y && b.sub(a).cross(p.sub(a)) < 0.0 {
        return -1;
    }
    0
}

fn median3(a: f32, b: f32, c: f32) -> f32 {
    a.max(b).min(a.min(b).max(c))
}

fn quantize_sdf(dist: f32, range: f32) -> u8 {
    let norm = (dist / range).clamp(-0.5, 0.5) + 0.5;
    (norm * 254.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use cosmic_text::SwashCache;
    use std::sync::Arc;

    #[test]
    fn msdf_square_contour_separates_inside_outside_and_preserves_true_sdf() {
        let cmds = [
            Command::MoveTo([0.0_f32, 0.0].into()),
            Command::LineTo([24.0_f32, 0.0].into()),
            Command::LineTo([24.0_f32, 24.0].into()),
            Command::LineTo([0.0_f32, 24.0].into()),
            Command::Close,
        ];
        let tile = generate_msdf_glyph(&cmds, 40, MSDF_PX_RANGE).expect("non-empty contour");
        let px = |x: u32, y: u32| -> [u8; 4] {
            let i = ((y * tile.width + x) * 4) as usize;
            [
                tile.rgba8[i],
                tile.rgba8[i + 1],
                tile.rgba8[i + 2],
                tile.rgba8[i + 3],
            ]
        };
        let center = px(tile.width / 2, tile.height / 2);
        let corner_outer = px(0, 0);
        assert!(center[0] > 200 && center[1] > 200 && center[2] > 200);
        assert!(center[3] > 200);
        assert!(corner_outer[0] < 80 && corner_outer[3] < 80);
    }

    #[test]
    fn msdf_empty_and_invalid_inputs_return_none_and_font_outline_shapes() {
        assert!(generate_msdf_glyph(&[], 40, MSDF_PX_RANGE).is_none());
        assert!(generate_msdf_glyph(&[Command::Close], 8, MSDF_PX_RANGE).is_none());
        assert!(generate_msdf_glyph(&[Command::Close], 40, f32::NAN).is_none());

        let font_bytes: &[u8] =
            include_bytes!("../../../../../irisui/irisui-text/assets/fonts/NotoSans-Regular.ttf");
        let mut db = cosmic_text::fontdb::Database::new();
        db.load_font_source(cosmic_text::fontdb::Source::Binary(Arc::new(font_bytes)));
        let mut fs = cosmic_text::FontSystem::new_with_locale_and_db("en-US".to_string(), db);
        let mut swash = SwashCache::new();
        let mut buf = cosmic_text::Buffer::new(&mut fs, cosmic_text::Metrics::new(36.0, 44.0));
        buf.set_text(
            "A",
            &cosmic_text::Attrs::new(),
            cosmic_text::Shaping::Advanced,
            None,
        );
        buf.shape_until_scroll(&mut fs, false);
        let glyph = buf
            .layout_runs()
            .next()
            .expect("one run")
            .glyphs
            .first()
            .expect("one glyph");
        let phys = glyph.physical((0.0, 0.0), 1.0);
        let cmds = swash
            .get_outline_commands_uncached(&mut fs, phys.cache_key)
            .expect("A has outline");
        let msdf = generate_msdf_glyph(&cmds, 40, MSDF_PX_RANGE).expect("msdf tile");
        assert!(msdf.width >= 16 && msdf.height >= 16);
    }
}
