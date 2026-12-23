// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Arc-length parameterized `Text-on-Path` placement reusing
//! [`ae_ui_core::vector::flatten_vector_commands`](crate::vector::flatten_vector_commands) for
//! Bezier curve paths.

use crate::vector::flatten_vector_commands;
use ae_plugin_api::UiVectorPathCmd;

/// Point, unit tangent, and rotation angle sampled along an [`ArcLengthPath`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathSample {
    /// Sampled 2D position in local path coordinates.
    pub position: [f32; 2],
    /// Unit tangent vector pointing in forward travel direction.
    pub tangent: [f32; 2],
    /// Tangent angle in radians (`atan2(ty, tx)`).
    pub angle_rad: f32,
    /// Clamped arc length along the path where this sample lies.
    pub arc_length: f32,
}

/// Glyph origin and rotation emitted by [`ArcLengthPath::place_glyphs`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextOnPathPlacement {
    /// Glyph anchor position (including normal `baseline_offset`).
    pub position: [f32; 2],
    /// Rotation angle in radians aligned to local path tangent.
    pub angle_rad: f32,
    /// Arc-length midpoint distance at which the glyph was placed.
    pub distance: f32,
}

/// Arc-length lookup polyline supporting deterministic glyph placement along curves.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ArcLengthPath {
    points: Vec<[f32; 2]>,
    cum_lengths: Vec<f32>,
}

impl ArcLengthPath {
    /// Builds an arc-length table from raw polyline vertices, discarding non-finite or
    /// coincident duplicate consecutive points.
    #[must_use]
    pub fn from_polyline(raw_points: &[[f32; 2]]) -> Self {
        let mut points: Vec<[f32; 2]> = Vec::new();
        let mut cum_lengths: Vec<f32> = Vec::new();
        for &pt in raw_points {
            if !pt[0].is_finite() || !pt[1].is_finite() {
                continue;
            }
            if let Some(&prev) = points.last() {
                let dx = pt[0] - prev[0];
                let dy = pt[1] - prev[1];
                let seg_len = (dx * dx + dy * dy).sqrt();
                if seg_len <= 1e-6 {
                    continue;
                }
                let prev_len = cum_lengths.last().copied().unwrap_or(0.0);
                points.push(pt);
                cum_lengths.push(prev_len + seg_len);
            } else {
                points.push(pt);
                cum_lengths.push(0.0);
            }
        }
        Self {
            points,
            cum_lengths,
        }
    }

    /// Flattens Bezier/SVG vector commands using the shared [`flatten_vector_commands`] kernel
    /// and indexes the first resulting subpath by arc length.
    #[must_use]
    pub fn from_commands(commands: &[UiVectorPathCmd], tolerance_px: f32) -> Self {
        let subpaths = flatten_vector_commands(commands, tolerance_px);
        let Some(first) = subpaths.first() else {
            return Self::default();
        };
        Self::from_polyline(&first.points)
    }

    /// Total arc length of the indexed path (`0.0` when fewer than 2 valid points exist).
    #[must_use]
    pub fn total_length(&self) -> f32 {
        self.cum_lengths.last().copied().unwrap_or(0.0)
    }

    /// Samples position, unit tangent, and tangent angle at `distance`, clamped to `[0, total]`.
    #[must_use]
    pub fn sample_at_distance(&self, distance: f32) -> Option<PathSample> {
        if self.points.len() < 2 {
            return None;
        }
        let total = self.total_length();
        let d = if distance.is_finite() {
            distance.clamp(0.0, total)
        } else {
            0.0
        };
        let seg_idx = match self.cum_lengths.binary_search_by(|l| l.total_cmp(&d)) {
            Ok(i) => i.saturating_sub(1),
            Err(i) => i.saturating_sub(1),
        }
        .min(self.points.len() - 2);

        let p0 = self.points[seg_idx];
        let p1 = self.points[seg_idx + 1];
        let l0 = self.cum_lengths[seg_idx];
        let l1 = self.cum_lengths[seg_idx + 1];
        let seg_len = (l1 - l0).max(1e-6);
        let t = ((d - l0) / seg_len).clamp(0.0, 1.0);
        let dx = p1[0] - p0[0];
        let dy = p1[1] - p0[1];
        let tx = dx / seg_len;
        let ty = dy / seg_len;

        Some(PathSample {
            position: [p0[0] + dx * t, p0[1] + dy * t],
            tangent: [tx, ty],
            angle_rad: ty.atan2(tx),
            arc_length: d,
        })
    }

    /// Places sequential glyphs by advance width along the path starting at `start_offset`.
    ///
    /// Returns an empty vector cleanly if the path has fewer than 2 valid points.
    #[must_use]
    pub fn place_glyphs(
        &self,
        glyph_advances: &[f32],
        start_offset: f32,
        baseline_offset: f32,
    ) -> Vec<TextOnPathPlacement> {
        if self.points.len() < 2 {
            return Vec::new();
        }
        let mut cursor = if start_offset.is_finite() {
            start_offset
        } else {
            0.0
        };
        let normal_off = if baseline_offset.is_finite() {
            baseline_offset
        } else {
            0.0
        };
        let mut out = Vec::with_capacity(glyph_advances.len());
        for &raw_adv in glyph_advances {
            let adv = if raw_adv.is_finite() {
                raw_adv.max(0.0)
            } else {
                0.0
            };
            let mid = cursor + adv * 0.5;
            if let Some(sample) = self.sample_at_distance(mid) {
                let nx = -sample.tangent[1];
                let ny = sample.tangent[0];
                out.push(TextOnPathPlacement {
                    position: [
                        sample.position[0] + nx * normal_off,
                        sample.position[1] + ny * normal_off,
                    ],
                    angle_rad: sample.angle_rad,
                    distance: mid,
                });
            }
            cursor += adv;
        }
        out
    }
}
