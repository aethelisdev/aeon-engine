// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure headless 9-slice border clamping, edge-drag solving, and preview line projection
//! for [`UiImage`] assets.

use crate::anchors::{sanitize_finite, sanitize_non_neg};
use ae_ecs::Entity;
use ae_plugin_api::{UiImage, UiRect, UiSliceMode};

/// One of the four draggable border edges dividing a 9-slice [`UiImage`] texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NineSliceEdge {
    /// Left vertical slice border (`slice_border[0]`).
    Left,
    /// Top horizontal slice border (`slice_border[1]`).
    Top,
    /// Right vertical slice border (`slice_border[2]`).
    Right,
    /// Bottom horizontal slice border (`slice_border[3]`).
    Bottom,
}

impl NineSliceEdge {
    /// Canonical ordering of all four draggable 9-slice borders.
    pub const ALL: [Self; 4] = [Self::Left, Self::Top, Self::Right, Self::Bottom];

    /// Short display label for border lines and tooltips.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Top => "Top",
            Self::Right => "Right",
            Self::Bottom => "Bottom",
        }
    }
}

/// Active interactive drag snapshot capturing pre-drag [`UiImage`] bytes for atomic Undo/Redo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NineSliceDragState {
    /// Entity owning the edited [`UiImage`].
    pub entity: Entity,
    /// Border edge currently being dragged.
    pub edge: NineSliceEdge,
    /// Snapshot captured when dragging began (used to emit Undo/Redo diff on release).
    pub initial_image: UiImage,
    /// Most recent post-drag [`UiImage`] borders (used to emit exact Undo/Redo diff on release).
    pub latest_image: UiImage,
    /// Texture pixel extent `[width, height]` bounding border clamping.
    pub texture_size: [f32; 2],
}

impl NineSliceDragState {
    /// Applies an edge drag offset from [`Self::initial_image`], stores the clamped result inside
    /// [`Self::latest_image`], and returns it.
    #[must_use]
    pub fn compute_and_track(&mut self, edge: NineSliceEdge, delta_px: f32) -> UiImage {
        let next =
            apply_nine_slice_edge_drag(&self.initial_image, edge, delta_px, self.texture_size);
        self.latest_image = next;
        next
    }
}

/// Clamps `[left, top, right, bottom]` texture-pixel borders inside `texture_size` ensuring
/// `left + right <= width`, `top + bottom <= height`, and non-finite/negative inputs zero out.
#[must_use]
pub fn clamp_nine_slice_border(border: [f32; 4], texture_size: [f32; 2]) -> [f32; 4] {
    let tw = sanitize_non_neg(texture_size[0]);
    let th = sanitize_non_neg(texture_size[1]);
    if tw <= 0.0 || th <= 0.0 {
        return [0.0; 4];
    }
    let left = sanitize_non_neg(border[0]).min(tw);
    let top = sanitize_non_neg(border[1]).min(th);
    let right = sanitize_non_neg(border[2]).min((tw - left).max(0.0));
    let bottom = sanitize_non_neg(border[3]).min((th - top).max(0.0));
    [left, top, right, bottom]
}

/// Applies a texture-pixel drag displacement to one `edge` on `image`, switching `slice_mode`
/// to [`UiSliceMode::NineSlice`] and clamping strictly against the opposite edge and texture size.
///
/// Positive `delta_px` shifts the border line right (for `Left`/`Right`) or down (for `Top`/`Bottom`).
#[must_use]
pub fn apply_nine_slice_edge_drag(
    image: &UiImage,
    edge: NineSliceEdge,
    delta_px: f32,
    texture_size: [f32; 2],
) -> UiImage {
    let tw = sanitize_non_neg(texture_size[0]);
    let th = sanitize_non_neg(texture_size[1]);
    let delta = sanitize_finite(delta_px, 0.0);
    let mut border = clamp_nine_slice_border(image.slice_border, [tw, th]);
    match edge {
        NineSliceEdge::Left => {
            border[0] = (border[0] + delta).clamp(0.0, (tw - border[2]).max(0.0))
        }
        NineSliceEdge::Top => border[1] = (border[1] + delta).clamp(0.0, (th - border[3]).max(0.0)),
        NineSliceEdge::Right => {
            border[2] = (border[2] - delta).clamp(0.0, (tw - border[0]).max(0.0))
        }
        NineSliceEdge::Bottom => {
            border[3] = (border[3] - delta).clamp(0.0, (th - border[1]).max(0.0))
        }
    }
    UiImage {
        slice_mode: UiSliceMode::NineSlice,
        slice_border: border,
        ..*image
    }
}

/// Computes preview-box screen line segments `[(edge, start, end); 4]` for a clamped 9-slice border.
#[must_use]
pub fn nine_slice_line_positions(
    preview: UiRect,
    border: [f32; 4],
    texture_size: [f32; 2],
) -> [(NineSliceEdge, [f32; 2], [f32; 2]); 4] {
    let tw = sanitize_non_neg(texture_size[0]).max(1.0);
    let th = sanitize_non_neg(texture_size[1]).max(1.0);
    let [l, t, r, b] = clamp_nine_slice_border(border, texture_size);
    let pw = preview.width();
    let ph = preview.height();
    let lx = preview.min_x + (l / tw) * pw;
    let rx = preview.max_x - (r / tw) * pw;
    let ty = preview.min_y + (t / th) * ph;
    let by = preview.max_y - (b / th) * ph;
    [
        (
            NineSliceEdge::Left,
            [lx, preview.min_y],
            [lx, preview.max_y],
        ),
        (NineSliceEdge::Top, [preview.min_x, ty], [preview.max_x, ty]),
        (
            NineSliceEdge::Right,
            [rx, preview.min_y],
            [rx, preview.max_y],
        ),
        (
            NineSliceEdge::Bottom,
            [preview.min_x, by],
            [preview.max_x, by],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_slice_clamp_edge_drag_and_negative_bounds() {
        let tex = [64.0, 64.0];
        let img = UiImage {
            slice_mode: UiSliceMode::NineSlice,
            slice_border: [12.0, 10.0, 16.0, 8.0],
            ..UiImage::default()
        };

        // Dragging Left +10 moves it from 12 -> 22; dragging past Right (64 - 16 = 48) clamps at 48.
        let moved_l = apply_nine_slice_edge_drag(&img, NineSliceEdge::Left, 10.0, tex);
        assert_eq!(moved_l.slice_border, [22.0, 10.0, 16.0, 8.0]);
        let clamped_l = apply_nine_slice_edge_drag(&img, NineSliceEdge::Left, 500.0, tex);
        assert_eq!(clamped_l.slice_border[0], 48.0);

        // Dragging Right -10 moves the right border inward (increases thickness 16 -> 26).
        let moved_r = apply_nine_slice_edge_drag(&img, NineSliceEdge::Right, -10.0, tex);
        assert_eq!(moved_r.slice_border[2], 26.0);

        // Dragging Top/Bottom past opposing border clamps cleanly.
        let clamped_b = apply_nine_slice_edge_drag(&img, NineSliceEdge::Bottom, -999.0, tex);
        assert_eq!(clamped_b.slice_border[3], 54.0);

        // Negative/NaN/zero-texture guards never produce NaN or negative borders.
        assert_eq!(
            clamp_nine_slice_border([f32::NAN, -5.0, 999.0, 999.0], tex),
            [0.0, 0.0, 64.0, 64.0]
        );
        assert_eq!(
            clamp_nine_slice_border([10.0, 10.0, 10.0, 10.0], [0.0, 0.0]),
            [0.0; 4]
        );

        let preview = UiRect::new(100.0, 50.0, 228.0, 178.0);
        let lines = nine_slice_line_positions(preview, [16.0, 8.0, 16.0, 32.0], tex);
        assert!((lines[0].1[0] - 132.0).abs() < 1e-4); // 100 + (16/64)*128
        assert!((lines[2].1[0] - 196.0).abs() < 1e-4); // 228 - (16/64)*128
        assert!((lines[3].1[1] - 114.0).abs() < 1e-4); // 178 - (32/64)*128
    }
}
