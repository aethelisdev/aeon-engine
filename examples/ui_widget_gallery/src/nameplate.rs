// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! World-anchored entity Nameplate placement reusing [`ae_ui::core::project_world_anchor`].

use ae_plugin_api::{UiRect, UiWorldAnchor};
use ae_ui::core::{UiWorldAnchorProjectionInput, project_world_anchor};

/// Parameters positioning one floating Nameplate + health/status bar above a 3D world target.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NameplateInput {
    /// Column-major camera view-projection matrix.
    pub view_proj_col_major: [f32; 16],
    /// Logical viewport rectangle.
    pub viewport_rect: UiRect,
    /// Anchor target world coordinate in meters.
    pub target_world_pos: [f32; 3],
    /// Vertical world offset (`m`) positioning the plate above the target.
    pub height_offset_m: f32,
    /// Normalized fill ratio in `[0.0, 1.0]`.
    pub fill_ratio: f32,
    /// Plate logical dimensions `[width, height]`.
    pub size_px: [f32; 2],
}

/// Resolved screen-space Nameplate geometry emitted by [`build_nameplate_placement`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NameplatePlacement {
    /// Outer plate bounding box in logical pixels.
    pub plate_rect: UiRect,
    /// Inner fill bar bounding box scaled by clamped `fill_ratio`.
    pub fill_rect: UiRect,
    /// `true` when the target lies in front of the camera and inside valid projection bounds.
    pub visible: bool,
}

/// Projects a Nameplate onto the screen by delegating strictly to [`project_world_anchor`].
#[must_use]
pub fn build_nameplate_placement(input: &NameplateInput) -> NameplatePlacement {
    let projected = project_world_anchor(&UiWorldAnchorProjectionInput {
        view_proj_col_major: input.view_proj_col_major,
        viewport_rect: input.viewport_rect,
        base_world_pos: input.target_world_pos,
        anchor: UiWorldAnchor {
            target_entity: None,
            world_offset: [0.0, input.height_offset_m, 0.0],
            screen_offset: [0.0, 0.0],
            clamp_to_screen: false,
            hide_when_behind_camera: true,
        },
    });
    let w = if input.size_px[0].is_finite() {
        input.size_px[0].max(0.0)
    } else {
        0.0
    };
    let h = if input.size_px[1].is_finite() {
        input.size_px[1].max(0.0)
    } else {
        0.0
    };
    let ratio = if input.fill_ratio.is_finite() {
        input.fill_ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x0 = projected.screen_pos[0] - w * 0.5;
    let y0 = projected.screen_pos[1] - h * 0.5;
    let plate_rect = UiRect::new(x0, y0, x0 + w, y0 + h);
    let fill_rect = UiRect::new(
        x0 + 2.0,
        y0 + 2.0,
        x0 + 2.0 + (w - 4.0).max(0.0) * ratio,
        y0 + h - 2.0,
    );
    NameplatePlacement {
        plate_rect,
        fill_rect,
        visible: projected.visible,
    }
}
