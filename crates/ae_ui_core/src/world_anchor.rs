// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless 3D-world-to-2D-screen coordinate projection for [`UiWorldAnchor`] elements.
//!
//! Computes clamped or behind-camera-culled UI coordinates strictly using column-major `glam::Mat4`
//! projection math without pulling renderer, camera, or windowing crates into `ae_ui_core`.

use ae_ecs::World;
use ae_plugin_api::{EntityGuid, Position, UiRect, UiWorldAnchor};
use glam::{Mat4, Vec4};

/// Parameters required to project one 3D world point onto a 2D UI viewport rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiWorldAnchorProjectionInput {
    /// Column-major 4x4 camera view-projection matrix (`projection * view`).
    pub view_proj_col_major: [f32; 16],
    /// Target viewport rectangle in logical UI coordinates.
    pub viewport_rect: UiRect,
    /// Base world-space coordinate in meters (from tracked entity or world origin).
    pub base_world_pos: [f32; 3],
    /// ECS [`UiWorldAnchor`] configuration (`world_offset`, `screen_offset`, clamp/cull flags).
    pub anchor: UiWorldAnchor,
}

/// Resolved 2D screen coordinates and visibility state emitted by [`project_world_anchor`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiWorldAnchorOutput {
    /// Final projected screen coordinate `[x, y]` in logical UI pixels.
    pub screen_pos: [f32; 2],
    /// Normalized clip depth `z / w` (`[0.0..1.0]` inside WGPU frustum).
    pub ndc_depth: f32,
    /// `true` when the anchored widget should be rendered (`false` if hidden behind camera/invalid).
    pub visible: bool,
    /// `true` when `clamp_to_screen` adjusted the position to remain inside `viewport_rect`.
    pub was_clamped: bool,
}

/// Projects a 3D world point + [`UiWorldAnchor`] offsets through `view_proj_col_major` onto
/// `viewport_rect`, cleanly culling or clamping points behind the camera and guarding `NaN`.
#[must_use]
pub fn project_world_anchor(input: &UiWorldAnchorProjectionInput) -> UiWorldAnchorOutput {
    let vp = input.viewport_rect;
    let vp_w = vp.width();
    let vp_h = vp.height();
    if vp_w <= 0.0
        || vp_h <= 0.0
        || !vp_w.is_finite()
        || !vp_h.is_finite()
        || input.base_world_pos.iter().any(|v| !v.is_finite())
        || input.anchor.world_offset.iter().any(|v| !v.is_finite())
        || input.anchor.screen_offset.iter().any(|v| !v.is_finite())
        || input.view_proj_col_major.iter().any(|v| !v.is_finite())
    {
        return UiWorldAnchorOutput {
            screen_pos: [vp.min_x, vp.min_y],
            ndc_depth: 1.0,
            visible: false,
            was_clamped: false,
        };
    }

    let wx = input.base_world_pos[0] + input.anchor.world_offset[0];
    let wy = input.base_world_pos[1] + input.anchor.world_offset[1];
    let wz = input.base_world_pos[2] + input.anchor.world_offset[2];

    let view_proj = Mat4::from_cols_array(&input.view_proj_col_major);
    let clip = view_proj * Vec4::new(wx, wy, wz, 1.0);
    let behind_camera = clip.w <= 1e-5 || !clip.w.is_finite();

    if behind_camera && input.anchor.hide_when_behind_camera {
        return UiWorldAnchorOutput {
            screen_pos: [vp.min_x, vp.min_y],
            ndc_depth: 1.0,
            visible: false,
            was_clamped: false,
        };
    }

    let safe_w = if clip.w.abs() < 1e-5 {
        if clip.w < 0.0 { -1e-5 } else { 1e-5 }
    } else {
        clip.w
    };

    let mut ndc_x = clip.x / safe_w;
    let mut ndc_y = clip.y / safe_w;
    let ndc_depth = clip.z / safe_w;

    if behind_camera {
        // Flip across screen center and push toward viewport border so clamped edge indicators point cleanly.
        ndc_x = -ndc_x;
        ndc_y = -ndc_y;
        let len = (ndc_x * ndc_x + ndc_y * ndc_y).sqrt().max(1e-4);
        ndc_x /= len;
        ndc_y /= len;
    }

    let raw_x = vp.min_x + (ndc_x * 0.5 + 0.5) * vp_w + input.anchor.screen_offset[0];
    let raw_y = vp.min_y + (0.5 - ndc_y * 0.5) * vp_h + input.anchor.screen_offset[1];

    if input.anchor.clamp_to_screen || behind_camera {
        let clamped_x = raw_x.clamp(vp.min_x, vp.max_x);
        let clamped_y = raw_y.clamp(vp.min_y, vp.max_y);
        let was_clamped =
            (clamped_x - raw_x).abs() > 1e-4 || (clamped_y - raw_y).abs() > 1e-4 || behind_camera;
        UiWorldAnchorOutput {
            screen_pos: [clamped_x, clamped_y],
            ndc_depth,
            visible: true,
            was_clamped,
        }
    } else {
        UiWorldAnchorOutput {
            screen_pos: [raw_x, raw_y],
            ndc_depth,
            visible: true,
            was_clamped: false,
        }
    }
}

/// Resolves the target entity world position `[x, y, z]` for `anchor`, falling back to
/// `[0.0, 0.0, 0.0]` when `anchor.target_entity` is `None`.
///
/// Returns `None` when `target_entity` is set to a non-existent/unspawned entity GUID.
#[must_use]
pub fn resolve_world_anchor_world_pos(world: &World, anchor: &UiWorldAnchor) -> Option<[f32; 3]> {
    let Some(target_guid) = anchor.target_entity else {
        return Some([0.0, 0.0, 0.0]);
    };
    if target_guid.is_nil() {
        return None;
    }
    for (guid, pos) in world.query::<(&EntityGuid, &Position)>().iter() {
        if *guid == target_guid {
            return Some([pos.x, pos.y, pos.z]);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn test_project_world_anchor_frustum_behind_camera_and_clamp() {
        // Camera at (0, 0, 10) looking toward origin (0, 0, 0), WGPU perspective [0..1] depth
        let view =
            glam::camera::rh::view::look_at_mat4(Vec3::new(0.0, 0.0, 10.0), Vec3::ZERO, Vec3::Y);
        let proj = glam::camera::rh::proj::directx::perspective(
            60.0_f32.to_radians(),
            16.0 / 9.0,
            0.1,
            100.0,
        );
        let vp_mat = (proj * view).to_cols_array();
        let viewport = UiRect::new(0.0, 0.0, 1280.0, 720.0);

        let center_out = project_world_anchor(&UiWorldAnchorProjectionInput {
            view_proj_col_major: vp_mat,
            viewport_rect: viewport,
            base_world_pos: [0.0, 0.0, 0.0],
            anchor: UiWorldAnchor::default(),
        });
        assert!(center_out.visible);
        assert!(!center_out.was_clamped);
        assert!((center_out.screen_pos[0] - 640.0).abs() < 1e-2);
        assert!((center_out.screen_pos[1] - 360.0).abs() < 1e-2);

        // Behind camera (z = 20.0 > camera z = 10.0) with hide_when_behind_camera = true
        let hidden = project_world_anchor(&UiWorldAnchorProjectionInput {
            view_proj_col_major: vp_mat,
            viewport_rect: viewport,
            base_world_pos: [1.0, 0.0, 20.0],
            anchor: UiWorldAnchor {
                hide_when_behind_camera: true,
                ..Default::default()
            },
        });
        assert!(!hidden.visible);

        // Negative / collapsed viewport safely hides without NaN
        let bad = project_world_anchor(&UiWorldAnchorProjectionInput {
            view_proj_col_major: vp_mat,
            viewport_rect: UiRect::new(0.0, 0.0, 0.0, 0.0),
            base_world_pos: [f32::NAN, 0.0, 0.0],
            anchor: UiWorldAnchor::default(),
        });
        assert!(!bad.visible);
        assert!(bad.screen_pos[0].is_finite());
    }
}
