// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure planar (`Z`-layered) 2D wireframe and gizmo handle generators for debug overlays.

use super::vertex::DebugLineVertex;

/// Self-contained 2D wireframe line geometry builders layered on a configurable `z` depth plane.
pub struct DebugShapes2D;

impl DebugShapes2D {
    /// Appends a single finite colored 2D line segment at depth `z`.
    #[inline]
    pub fn push_line(
        verts: &mut Vec<DebugLineVertex>,
        a: [f32; 2],
        b: [f32; 2],
        z: f32,
        color: [f32; 3],
    ) {
        if !a[0].is_finite()
            || !a[1].is_finite()
            || !b[0].is_finite()
            || !b[1].is_finite()
            || !z.is_finite()
        {
            return;
        }
        verts.push(DebugLineVertex {
            position: [a[0], a[1], z],
            color,
        });
        verts.push(DebugLineVertex {
            position: [b[0], b[1], z],
            color,
        });
    }

    /// Generates an axis-aligned 2D AABB rectangle between `min_xy` and `max_xy`.
    pub fn generate_aabb(
        verts: &mut Vec<DebugLineVertex>,
        min_xy: [f32; 2],
        max_xy: [f32; 2],
        z: f32,
        color: [f32; 3],
    ) {
        let p0 = [min_xy[0], min_xy[1]];
        let p1 = [max_xy[0], min_xy[1]];
        let p2 = [max_xy[0], max_xy[1]];
        let p3 = [min_xy[0], max_xy[1]];
        Self::push_line(verts, p0, p1, z, color);
        Self::push_line(verts, p1, p2, z, color);
        Self::push_line(verts, p2, p3, z, color);
        Self::push_line(verts, p3, p0, z, color);
    }

    /// Generates an oriented 2D box wireframe (expanded outward visually when `edge_radius > 0`).
    pub fn generate_oriented_box(
        verts: &mut Vec<DebugLineVertex>,
        center: [f32; 2],
        angle_rad: f32,
        half_extents: [f32; 2],
        edge_radius: f32,
        z: f32,
        color: [f32; 3],
    ) {
        if !center[0].is_finite()
            || !center[1].is_finite()
            || !angle_rad.is_finite()
            || !half_extents[0].is_finite()
            || !half_extents[1].is_finite()
        {
            return;
        }
        let r = if edge_radius.is_finite() {
            edge_radius.max(0.0)
        } else {
            0.0
        };
        let hx = half_extents[0].abs() + r;
        let hy = half_extents[1].abs() + r;
        let (s, c) = angle_rad.sin_cos();
        let xform = |lx: f32, ly: f32| -> [f32; 2] {
            [center[0] + lx * c - ly * s, center[1] + lx * s + ly * c]
        };
        let corners = [
            xform(-hx, -hy),
            xform(hx, -hy),
            xform(hx, hy),
            xform(-hx, hy),
        ];
        Self::push_line(verts, corners[0], corners[1], z, color);
        Self::push_line(verts, corners[1], corners[2], z, color);
        Self::push_line(verts, corners[2], corners[3], z, color);
        Self::push_line(verts, corners[3], corners[0], z, color);
    }

    /// Generates a closed 2D circle wireframe centered at `center`.
    pub fn generate_circle(
        verts: &mut Vec<DebugLineVertex>,
        center: [f32; 2],
        radius: f32,
        segments: usize,
        z: f32,
        color: [f32; 3],
    ) {
        if !center[0].is_finite()
            || !center[1].is_finite()
            || !radius.is_finite()
            || radius <= 0.0
            || segments < 3
        {
            return;
        }
        for i in 0..segments {
            let a0 = (i as f32) / (segments as f32) * std::f32::consts::TAU;
            let a1 = ((i + 1) as f32) / (segments as f32) * std::f32::consts::TAU;
            let p0 = [center[0] + radius * a0.cos(), center[1] + radius * a0.sin()];
            let p1 = [center[0] + radius * a1.cos(), center[1] + radius * a1.sin()];
            Self::push_line(verts, p0, p1, z, color);
        }
    }

    /// Generates a planar stadium/capsule outline between endpoints `a` and `b` with `radius`.
    pub fn generate_capsule(
        verts: &mut Vec<DebugLineVertex>,
        a: [f32; 2],
        b: [f32; 2],
        radius: f32,
        segments: usize,
        z: f32,
        color: [f32; 3],
    ) {
        if !radius.is_finite() || radius <= 0.0 || segments < 4 {
            return;
        }
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len_sq = dx * dx + dy * dy;
        if len_sq <= 1e-10 {
            Self::generate_circle(verts, a, radius, segments, z, color);
            return;
        }
        let len = len_sq.sqrt();
        let tx = dx / len;
        let ty = dy / len;
        // Normal pointing left of axis a -> b.
        let nx = -ty;
        let ny = tx;

        Self::push_line(
            verts,
            [a[0] + nx * radius, a[1] + ny * radius],
            [b[0] + nx * radius, b[1] + ny * radius],
            z,
            color,
        );
        Self::push_line(
            verts,
            [a[0] - nx * radius, a[1] - ny * radius],
            [b[0] - nx * radius, b[1] - ny * radius],
            z,
            color,
        );

        let base_b = ny.atan2(nx);
        let half_segs = (segments / 2).max(4);
        for i in 0..half_segs {
            let t0 = base_b - (i as f32 / half_segs as f32) * std::f32::consts::PI;
            let t1 = base_b - ((i + 1) as f32 / half_segs as f32) * std::f32::consts::PI;
            Self::push_line(
                verts,
                [b[0] + radius * t0.cos(), b[1] + radius * t0.sin()],
                [b[0] + radius * t1.cos(), b[1] + radius * t1.sin()],
                z,
                color,
            );
            let u0 = base_b + (i as f32 / half_segs as f32) * std::f32::consts::PI;
            let u1 = base_b + ((i + 1) as f32 / half_segs as f32) * std::f32::consts::PI;
            Self::push_line(
                verts,
                [a[0] + radius * u0.cos(), a[1] + radius * u0.sin()],
                [a[0] + radius * u1.cos(), a[1] + radius * u1.sin()],
                z,
                color,
            );
        }
    }

    /// Generates line segments along a 2D polygon/polyline vertex chain.
    pub fn generate_polygon(
        verts: &mut Vec<DebugLineVertex>,
        vertices: &[[f32; 2]],
        closed: bool,
        z: f32,
        color: [f32; 3],
    ) {
        if vertices.len() < 2 {
            return;
        }
        for pair in vertices.windows(2) {
            Self::push_line(verts, pair[0], pair[1], z, color);
        }
        if closed && vertices.len() >= 3 {
            Self::push_line(verts, vertices[vertices.len() - 1], vertices[0], z, color);
        }
    }

    /// Generates an oriented vector arrow starting at `origin` with offset `delta`.
    pub fn generate_arrow(
        verts: &mut Vec<DebugLineVertex>,
        origin: [f32; 2],
        delta: [f32; 2],
        head_size: f32,
        z: f32,
        color: [f32; 3],
    ) {
        let len_sq = delta[0] * delta[0] + delta[1] * delta[1];
        if !len_sq.is_finite() || len_sq <= 1e-10 {
            return;
        }
        let end = [origin[0] + delta[0], origin[1] + delta[1]];
        Self::push_line(verts, origin, end, z, color);

        let len = len_sq.sqrt();
        let dx = delta[0] / len;
        let dy = delta[1] / len;
        let nx = -dy;
        let ny = dx;
        let head = head_size.min(len * 0.45).max(0.0);
        if head <= 1e-5 {
            return;
        }
        let wing_a = [
            end[0] - dx * head + nx * (head * 0.55),
            end[1] - dy * head + ny * (head * 0.55),
        ];
        let wing_b = [
            end[0] - dx * head - nx * (head * 0.55),
            end[1] - dy * head - ny * (head * 0.55),
        ];
        Self::push_line(verts, end, wing_a, z, color);
        Self::push_line(verts, end, wing_b, z, color);
    }

    /// Generates a centered crosshair marker at `center`.
    pub fn generate_crosshair(
        verts: &mut Vec<DebugLineVertex>,
        center: [f32; 2],
        half_size: f32,
        z: f32,
        color: [f32; 3],
    ) {
        if !half_size.is_finite() || half_size <= 0.0 {
            return;
        }
        Self::push_line(
            verts,
            [center[0] - half_size, center[1]],
            [center[0] + half_size, center[1]],
            z,
            color,
        );
        Self::push_line(
            verts,
            [center[0], center[1] - half_size],
            [center[0], center[1] + half_size],
            z,
            color,
        );
    }

    /// Generates an axis-aligned square handle outline centered at `center`.
    pub fn generate_handle_square(
        verts: &mut Vec<DebugLineVertex>,
        center: [f32; 2],
        half_size: f32,
        z: f32,
        color: [f32; 3],
    ) {
        if !half_size.is_finite() || half_size <= 0.0 {
            return;
        }
        Self::generate_aabb(
            verts,
            [center[0] - half_size, center[1] - half_size],
            [center[0] + half_size, center[1] + half_size],
            z,
            color,
        );
    }

    /// Generates a rotated diamond outline centered at `center` (for joint anchor handles).
    pub fn generate_handle_diamond(
        verts: &mut Vec<DebugLineVertex>,
        center: [f32; 2],
        radius: f32,
        z: f32,
        color: [f32; 3],
    ) {
        if !radius.is_finite() || radius <= 0.0 {
            return;
        }
        let top = [center[0], center[1] + radius];
        let right = [center[0] + radius, center[1]];
        let bot = [center[0], center[1] - radius];
        let left = [center[0] - radius, center[1]];
        Self::push_line(verts, top, right, z, color);
        Self::push_line(verts, right, bot, z, color);
        Self::push_line(verts, bot, left, z, color);
        Self::push_line(verts, left, top, z, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_planar_shapes_counts_and_nan_rejection() {
        let mut verts = Vec::new();
        DebugShapes2D::generate_oriented_box(
            &mut verts,
            [0.0, 0.0],
            0.0,
            [1.0, 2.0],
            0.1,
            0.0,
            [0.0, 1.0, 0.0],
        );
        assert_eq!(verts.len(), 8);

        verts.clear();
        DebugShapes2D::generate_circle(&mut verts, [0.0, 0.0], 1.0, 16, 0.0, [0.0, 1.0, 0.0]);
        assert_eq!(verts.len(), 32);

        // Negative / invalid geometry inputs emit zero vertices cleanly.
        verts.clear();
        DebugShapes2D::generate_circle(&mut verts, [f32::NAN, 0.0], 1.0, 16, 0.0, [1.0, 0.0, 0.0]);
        DebugShapes2D::generate_circle(&mut verts, [0.0, 0.0], -1.0, 16, 0.0, [1.0, 0.0, 0.0]);
        DebugShapes2D::generate_capsule(
            &mut verts,
            [0.0, 0.0],
            [1.0, 0.0],
            0.0,
            16,
            0.0,
            [1.0, 0.0, 0.0],
        );
        DebugShapes2D::generate_polygon(&mut verts, &[[0.0, 0.0]], true, 0.0, [1.0, 0.0, 0.0]);
        assert!(verts.is_empty());
    }
}
