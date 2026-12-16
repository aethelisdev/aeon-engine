// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Orthographic 2D viewport pan and exponential cursor-anchored scroll zoom.

use ae_camera::{Camera, ProjectionMode};

/// Minimum allowed orthographic viewport height in world units.
pub const MIN_ORTHO_SCALE: f32 = 0.05;

/// Maximum allowed orthographic viewport height in world units.
pub const MAX_ORTHO_SCALE: f32 = 5000.0;

const DEFAULT_SAFE_ORTHO_SCALE: f32 = 10.0;
const ORTHO_ZOOM_RATE_PER_SPEED: f32 = 0.10;
const ORTHO_BOOST_MULTIPLIER: f32 = 2.5;
const MAX_SCROLL_NOTCHES_PER_EVENT: f32 = 16.0;

/// Viewport-normalized cursor anchor (`[-1, 1]` NDC) for cursor-pinned orthographic zooming.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct OrthoCursorAnchor {
    /// Horizontal normalized device coordinate (`-1.0` left edge .. `+1.0` right edge).
    pub ndc_x: f32,
    /// Vertical normalized device coordinate (`-1.0` bottom edge .. `+1.0` top edge).
    pub ndc_y: f32,
}

impl OrthoCursorAnchor {
    /// Converts a cursor position inside a viewport rectangle into `[-1, 1]` NDC coordinates.
    ///
    /// Returns `None` if the viewport dimensions are collapsed (`<= 1.0`), any input is non-finite,
    /// or the cursor lies outside the viewport bounds.
    #[must_use]
    pub fn from_viewport_cursor(
        cursor_pos: [f32; 2],
        viewport_origin: [f32; 2],
        viewport_size: [f32; 2],
    ) -> Option<Self> {
        let [cx, cy] = cursor_pos;
        let [ox, oy] = viewport_origin;
        let [vw, vh] = viewport_size;
        if !cx.is_finite()
            || !cy.is_finite()
            || !ox.is_finite()
            || !oy.is_finite()
            || !vw.is_finite()
            || !vh.is_finite()
            || vw <= 1.0
            || vh <= 1.0
        {
            return None;
        }
        let u = (cx - ox) / vw;
        let v = (cy - oy) / vh;
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        Some(Self {
            ndc_x: u * 2.0 - 1.0,
            ndc_y: 1.0 - v * 2.0,
        })
    }
}

/// Pans an orthographic camera in pixel-proportional world units while preserving depth.
///
/// Ignores non-finite pointer deltas cleanly without mutating camera coordinates.
pub fn pan_orthographic_camera(
    camera: &mut Camera,
    dx_px: f64,
    dy_px: f64,
    viewport_height_px: f32,
) {
    if !dx_px.is_finite() || !dy_px.is_finite() || !viewport_height_px.is_finite() {
        return;
    }
    let vp_h = viewport_height_px.max(1.0);
    let safe_scale = if camera.ortho_scale.is_finite() && camera.ortho_scale > 0.0 {
        camera.ortho_scale
    } else {
        DEFAULT_SAFE_ORTHO_SCALE
    };
    let world_per_pixel = safe_scale / vp_h;
    let shift = camera.get_right() * (-(dx_px as f32) * world_per_pixel)
        + camera.get_up() * ((dy_px as f32) * world_per_pixel);
    camera.position += shift;
    camera.target += shift;
}

/// Applies smooth exponential scroll zoom to an [`ProjectionMode::Orthographic`] camera.
///
/// Positive `scroll_notches` zooms in (shrinks `ortho_scale`), negative zooms out. Uses an
/// exponential factor proportional to current `ortho_scale` so zoom steps feel uniform from
/// macro overview (`5000.0`) down to pixel inspection (`0.05`). When `cursor_anchor` is `Some`,
/// shifts `camera.position` and `camera.target` to keep the world point under the cursor fixed.
pub fn apply_ortho_scroll_zoom(
    camera: &mut Camera,
    scroll_notches: f32,
    boost: bool,
    scroll_speed: f32,
    cursor_anchor: Option<OrthoCursorAnchor>,
) {
    if camera.mode != ProjectionMode::Orthographic
        || !scroll_notches.is_finite()
        || scroll_notches == 0.0
    {
        return;
    }

    let old_scale = if camera.ortho_scale.is_finite() && camera.ortho_scale > 0.0 {
        camera.ortho_scale.clamp(MIN_ORTHO_SCALE, MAX_ORTHO_SCALE)
    } else {
        DEFAULT_SAFE_ORTHO_SCALE
    };

    let safe_speed = if scroll_speed.is_finite() {
        scroll_speed.clamp(0.1, 10.0)
    } else {
        1.5
    };
    let boost_mult = if boost { ORTHO_BOOST_MULTIPLIER } else { 1.0 };
    let rate = safe_speed * ORTHO_ZOOM_RATE_PER_SPEED * boost_mult;
    let clamped_notches =
        scroll_notches.clamp(-MAX_SCROLL_NOTCHES_PER_EVENT, MAX_SCROLL_NOTCHES_PER_EVENT);
    let new_scale =
        (old_scale * (-clamped_notches * rate).exp()).clamp(MIN_ORTHO_SCALE, MAX_ORTHO_SCALE);

    if let Some(anchor) = cursor_anchor
        && anchor.ndc_x.is_finite()
        && anchor.ndc_y.is_finite()
    {
        let clamped_x = anchor.ndc_x.clamp(-1.0, 1.0);
        let clamped_y = anchor.ndc_y.clamp(-1.0, 1.0);
        let safe_aspect = if camera.aspect.is_finite() {
            camera.aspect.max(0.0001)
        } else {
            1.0
        };
        let scale_delta = old_scale - new_scale;
        let world_shift = camera.get_right() * (clamped_x * scale_delta * 0.5 * safe_aspect)
            + camera.get_up() * (clamped_y * scale_delta * 0.5);
        camera.position += world_shift;
        camera.target += world_shift;
    }

    camera.ortho_scale = new_scale;
}

#[cfg(test)]
mod tests {
    use super::*;
    use cgmath::{Point3, Rad};

    fn make_2d_camera(ortho_scale: f32) -> Camera {
        Camera {
            position: Point3::new(0.0, 0.0, 10.0),
            yaw: Rad(-std::f32::consts::FRAC_PI_2),
            pitch: Rad(0.0),
            aspect: 16.0 / 9.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 1000.0,
            mode: ProjectionMode::Orthographic,
            ortho_scale,
            target: Point3::new(0.0, 0.0, 0.0),
        }
    }

    #[test]
    fn test_exponential_zoom_is_smooth_around_near_range_and_reversible() {
        let mut cam = make_2d_camera(2.0);
        apply_ortho_scroll_zoom(&mut cam, 1.0, false, 1.5, None);
        // exp(-0.15) * 2.0 == 1.721416..., smooth intermediate steps instead of snapping to 1.0!
        assert!(
            cam.ortho_scale > 1.65 && cam.ortho_scale < 1.80,
            "Expected smooth intermediate step near ~1.72, got {}",
            cam.ortho_scale
        );

        for _ in 0..8 {
            apply_ortho_scroll_zoom(&mut cam, 1.0, false, 1.5, None);
        }
        assert!(
            cam.ortho_scale < 1.0 && cam.ortho_scale > MIN_ORTHO_SCALE,
            "Zoom must cross smoothly below 1.0, got {}",
            cam.ortho_scale
        );

        for _ in 0..9 {
            apply_ortho_scroll_zoom(&mut cam, -1.0, false, 1.5, None);
        }
        assert!(
            (cam.ortho_scale - 2.0).abs() < 1e-4,
            "Equal zoom-in/out steps must restore original scale 2.0, got {}",
            cam.ortho_scale
        );
    }

    #[test]
    fn test_zoom_to_cursor_pins_world_point_under_pointer() {
        let mut cam = make_2d_camera(10.0);
        let anchor = OrthoCursorAnchor {
            ndc_x: 0.5,
            ndc_y: -0.5,
        };
        let world_before_x = cam.position.x + anchor.ndc_x * cam.ortho_scale * 0.5 * cam.aspect;
        let world_before_y = cam.position.y + anchor.ndc_y * cam.ortho_scale * 0.5;

        apply_ortho_scroll_zoom(&mut cam, 3.0, false, 1.5, Some(anchor));

        let world_after_x = cam.position.x + anchor.ndc_x * cam.ortho_scale * 0.5 * cam.aspect;
        let world_after_y = cam.position.y + anchor.ndc_y * cam.ortho_scale * 0.5;
        assert!((world_after_x - world_before_x).abs() < 1e-4);
        assert!((world_after_y - world_before_y).abs() < 1e-4);
        assert!((cam.target.x - cam.position.x).abs() < 1e-4);
        assert!((cam.target.y - cam.position.y).abs() < 1e-4);
    }

    #[test]
    fn test_ortho_zoom_clamping_and_negative_fault_guards() {
        // Clamps cleanly at MIN_ORTHO_SCALE and MAX_ORTHO_SCALE.
        let mut cam = make_2d_camera(10.0);
        for _ in 0..10 {
            apply_ortho_scroll_zoom(&mut cam, 16.0, true, 2.0, None);
        }
        assert_eq!(cam.ortho_scale, MIN_ORTHO_SCALE);

        for _ in 0..10 {
            apply_ortho_scroll_zoom(&mut cam, -16.0, true, 2.0, None);
        }
        assert_eq!(cam.ortho_scale, MAX_ORTHO_SCALE);

        // Negative cases: non-finite scroll, zero scroll, perspective mode, collapsed viewport.
        let before = cam.ortho_scale;
        apply_ortho_scroll_zoom(&mut cam, f32::NAN, false, 1.5, None);
        assert_eq!(cam.ortho_scale, before);
        apply_ortho_scroll_zoom(&mut cam, 0.0, false, 1.5, None);
        assert_eq!(cam.ortho_scale, before);

        cam.mode = ProjectionMode::Perspective;
        apply_ortho_scroll_zoom(&mut cam, 5.0, false, 1.5, None);
        assert_eq!(cam.ortho_scale, before);

        assert!(
            OrthoCursorAnchor::from_viewport_cursor([50.0, 50.0], [0.0, 0.0], [0.0, 0.0]).is_none()
        );
        assert!(
            OrthoCursorAnchor::from_viewport_cursor([150.0, 50.0], [0.0, 0.0], [100.0, 100.0])
                .is_none()
        );
        assert_eq!(
            OrthoCursorAnchor::from_viewport_cursor([100.0, 150.0], [100.0, 100.0], [200.0, 100.0]),
            Some(OrthoCursorAnchor {
                ndc_x: -1.0,
                ndc_y: 0.0
            })
        );
    }
}
