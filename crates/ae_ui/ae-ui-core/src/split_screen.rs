// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic split-screen viewport partitioning and edge-aware [`SafeAreaInsets`] slicing
//! for multi-local-player `UiCanvas` layouts (`U4.4a`).

use ae_plugin_api::UiRect;
use serde::{Deserialize, Serialize};

use crate::layout_solver::SafeAreaInsets;

/// Built-in local multiplayer screen partitioning topologies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub enum UiSplitScreenLayout {
    /// Single full-screen player (`player 0`).
    #[default]
    Single,
    /// Two players split side-by-side (`left = player 0`, `right = player 1`).
    Horizontal2,
    /// Two players split top-to-bottom (`top = player 0`, `bottom = player 1`).
    Vertical2,
    /// Four players arranged in a `2x2` quadrant grid (`TL=0, TR=1, BL=2, BR=3`).
    Grid4,
}

/// Computed logical viewport rectangle and screen-edge safe-area insets for one local player.
///
/// Interior split dividers always receive `0.0` safe-area inset so players are never double-padded
/// across the seam between sub-viewports.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiPlayerViewport {
    /// Local player slot owning this sub-viewport (`0..=3` for built-in topologies).
    pub player_index: u8,
    /// Logical sub-viewport rectangle in full-screen coordinates.
    pub rect: UiRect,
    /// Edge-clipped safe-area insets in local sub-viewport coordinates.
    pub safe_area: SafeAreaInsets,
}

impl UiPlayerViewport {
    /// Returns `true` when full-screen logical point `pos` falls inside `[rect.min, rect.max)`.
    #[must_use]
    pub fn contains_point(&self, pos: [f32; 2]) -> bool {
        pos[0].is_finite()
            && pos[1].is_finite()
            && pos[0] >= self.rect.min_x
            && pos[0] < self.rect.max_x
            && pos[1] >= self.rect.min_y
            && pos[1] < self.rect.max_y
    }

    /// Converts a full-screen logical point into coordinates local to this sub-viewport.
    #[must_use]
    pub fn screen_to_local(&self, screen_pos: [f32; 2]) -> [f32; 2] {
        [
            screen_pos[0] - self.rect.min_x,
            screen_pos[1] - self.rect.min_y,
        ]
    }

    /// Returns the logical dimensions `[width, height]` of this sub-viewport.
    #[must_use]
    pub fn size(&self) -> [f32; 2] {
        [self.rect.width().max(0.0), self.rect.height().max(0.0)]
    }
}

/// Partitions `screen_size` into deterministic per-player [`UiPlayerViewport`] regions while
/// preserving physical `outer_safe_area` insets strictly on outer display edges.
///
/// Non-finite or non-positive screen dimensions clamp cleanly to `0.0` rects without panicking.
#[must_use]
pub fn compute_split_screen_viewports(
    layout: UiSplitScreenLayout,
    screen_size: [f32; 2],
    outer_safe_area: SafeAreaInsets,
) -> Vec<UiPlayerViewport> {
    let w = sanitize_non_neg(screen_size[0]);
    let h = sanitize_non_neg(screen_size[1]);
    let safe = SafeAreaInsets {
        left: sanitize_non_neg(outer_safe_area.left).min(w),
        top: sanitize_non_neg(outer_safe_area.top).min(h),
        right: sanitize_non_neg(outer_safe_area.right).min(w),
        bottom: sanitize_non_neg(outer_safe_area.bottom).min(h),
    };
    let half_w = w * 0.5;
    let half_h = h * 0.5;

    match layout {
        UiSplitScreenLayout::Single => vec![UiPlayerViewport {
            player_index: 0,
            rect: UiRect::new(0.0, 0.0, w, h),
            safe_area: safe,
        }],
        UiSplitScreenLayout::Horizontal2 => vec![
            UiPlayerViewport {
                player_index: 0,
                rect: UiRect::new(0.0, 0.0, half_w, h),
                safe_area: clamp_insets_to_rect(safe.left, safe.top, 0.0, safe.bottom, half_w, h),
            },
            UiPlayerViewport {
                player_index: 1,
                rect: UiRect::new(half_w, 0.0, w, h),
                safe_area: clamp_insets_to_rect(0.0, safe.top, safe.right, safe.bottom, half_w, h),
            },
        ],
        UiSplitScreenLayout::Vertical2 => vec![
            UiPlayerViewport {
                player_index: 0,
                rect: UiRect::new(0.0, 0.0, w, half_h),
                safe_area: clamp_insets_to_rect(safe.left, safe.top, safe.right, 0.0, w, half_h),
            },
            UiPlayerViewport {
                player_index: 1,
                rect: UiRect::new(0.0, half_h, w, h),
                safe_area: clamp_insets_to_rect(safe.left, 0.0, safe.right, safe.bottom, w, half_h),
            },
        ],
        UiSplitScreenLayout::Grid4 => vec![
            UiPlayerViewport {
                player_index: 0,
                rect: UiRect::new(0.0, 0.0, half_w, half_h),
                safe_area: clamp_insets_to_rect(safe.left, safe.top, 0.0, 0.0, half_w, half_h),
            },
            UiPlayerViewport {
                player_index: 1,
                rect: UiRect::new(half_w, 0.0, w, half_h),
                safe_area: clamp_insets_to_rect(0.0, safe.top, safe.right, 0.0, half_w, half_h),
            },
            UiPlayerViewport {
                player_index: 2,
                rect: UiRect::new(0.0, half_h, half_w, h),
                safe_area: clamp_insets_to_rect(safe.left, 0.0, 0.0, safe.bottom, half_w, half_h),
            },
            UiPlayerViewport {
                player_index: 3,
                rect: UiRect::new(half_w, half_h, w, h),
                safe_area: clamp_insets_to_rect(0.0, 0.0, safe.right, safe.bottom, half_w, half_h),
            },
        ],
    }
}

/// Resolves `(viewport_rect, safe_area)` for a `UiCanvas` given its optional `player_index`.
///
/// Shared canvases (`None`) span the full screen with full outer safe-area insets. Per-player
/// canvases (`Some(idx)`) bind strictly to the matching viewport entry (or fall back to the full
/// screen when `idx` has no split slot).
#[must_use]
pub fn resolve_canvas_viewport(
    canvas_player_index: Option<u8>,
    viewports: &[UiPlayerViewport],
    full_screen: UiRect,
    outer_safe_area: SafeAreaInsets,
) -> (UiRect, SafeAreaInsets) {
    if let Some(player_idx) = canvas_player_index
        && let Some(vp) = viewports.iter().find(|v| v.player_index == player_idx)
    {
        return (vp.rect, vp.safe_area);
    }
    (full_screen, outer_safe_area)
}

#[inline]
const fn sanitize_non_neg(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

fn clamp_insets_to_rect(
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    width: f32,
    height: f32,
) -> SafeAreaInsets {
    let max_l = left.min(width);
    let max_r = right.min((width - max_l).max(0.0));
    let max_t = top.min(height);
    let max_b = bottom.min((height - max_t).max(0.0));
    SafeAreaInsets {
        left: max_l,
        top: max_t,
        right: max_r,
        bottom: max_b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_screen_layouts_partition_cleanly_and_clip_interior_safe_areas() {
        let outer = SafeAreaInsets {
            left: 20.0,
            top: 40.0,
            right: 20.0,
            bottom: 30.0,
        };
        let h2 = compute_split_screen_viewports(
            UiSplitScreenLayout::Horizontal2,
            [1280.0, 720.0],
            outer,
        );
        assert_eq!(h2.len(), 2);
        assert_eq!(h2[0].rect, UiRect::new(0.0, 0.0, 640.0, 720.0));
        assert_eq!(h2[1].rect, UiRect::new(640.0, 0.0, 1280.0, 720.0));
        assert_eq!(h2[0].safe_area.right, 0.0);
        assert_eq!(h2[0].safe_area.left, 20.0);
        assert_eq!(h2[1].safe_area.left, 0.0);
        assert_eq!(h2[1].safe_area.right, 20.0);
        assert!(h2[0].contains_point([639.0, 100.0]));
        assert!(!h2[0].contains_point([640.0, 100.0]));
        assert_eq!(h2[1].screen_to_local([700.0, 50.0]), [60.0, 50.0]);

        let g4 = compute_split_screen_viewports(UiSplitScreenLayout::Grid4, [1000.0, 800.0], outer);
        assert_eq!(g4.len(), 4);
        assert_eq!(g4[0].safe_area.bottom, 0.0);
        assert_eq!(g4[3].safe_area.top, 0.0);
        assert_eq!(g4[3].safe_area.right, 20.0);
        assert_eq!(g4[3].safe_area.bottom, 30.0);

        let (shared_rect, shared_safe) =
            resolve_canvas_viewport(None, &h2, UiRect::new(0.0, 0.0, 1280.0, 720.0), outer);
        assert_eq!(shared_rect, UiRect::new(0.0, 0.0, 1280.0, 720.0));
        assert_eq!(shared_safe, outer);

        let (p1_rect, p1_safe) =
            resolve_canvas_viewport(Some(1), &h2, UiRect::new(0.0, 0.0, 1280.0, 720.0), outer);
        assert_eq!(p1_rect, h2[1].rect);
        assert_eq!(p1_safe, h2[1].safe_area);

        // Malformed NaN / negative dimensions collapse safely.
        let bad = compute_split_screen_viewports(
            UiSplitScreenLayout::Horizontal2,
            [f32::NAN, -100.0],
            outer,
        );
        assert_eq!(bad[0].size(), [0.0, 0.0]);
        assert_eq!(bad[0].safe_area.left, 0.0);
    }
}
