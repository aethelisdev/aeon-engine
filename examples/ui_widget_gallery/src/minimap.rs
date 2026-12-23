// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rotation-aware world XZ minimap projection with circular edge clamping.

use ae_plugin_api::UiRect;

/// Configuration mapping world XZ meters onto a square/circular minimap widget rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinimapConfig {
    /// Center world position `[x, z]` anchored at the minimap center.
    pub center_xz: [f32; 2],
    /// Camera yaw angle in radians rotating world north relative to the radar.
    pub yaw_rad: f32,
    /// Visible world radius in meters represented by half the minimap width.
    pub radius_meters: f32,
    /// Target UI rectangle in logical screen pixels.
    pub widget_rect: UiRect,
    /// When `true`, clamps distant blips onto the inscribed circle edge instead of a square.
    pub circular_clamp: bool,
}

/// World-space radar marker input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinimapBlip {
    /// Caller-assigned marker identifier.
    pub id: u64,
    /// World-space XZ coordinate in meters.
    pub world_xz: [f32; 2],
    /// Straight RGBA display tint.
    pub color: [f32; 4],
    /// Marker radius in logical pixels.
    pub size_px: f32,
}

/// Screen-space minimap blip computed by [`project_minimap_blips`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinimapProjectedBlip {
    /// Marker identifier echoed from [`MinimapBlip::id`].
    pub id: u64,
    /// Center position `[x, y]` in logical screen pixels inside `widget_rect`.
    pub screen_pos: [f32; 2],
    /// `true` when the blip lay beyond `radius_meters` and was clamped to the border.
    pub clamped_to_edge: bool,
    /// Straight RGBA display tint.
    pub color: [f32; 4],
    /// Marker radius in logical pixels.
    pub size_px: f32,
}

/// Projects `blips` into `config.widget_rect`, skipping non-finite coordinates cleanly.
#[must_use]
pub fn project_minimap_blips(
    config: &MinimapConfig,
    blips: &[MinimapBlip],
) -> Vec<MinimapProjectedBlip> {
    let radius = if config.radius_meters.is_finite() && config.radius_meters > 1e-4 {
        config.radius_meters
    } else {
        return Vec::new();
    };
    let half_w = config.widget_rect.width() * 0.5;
    let half_h = config.widget_rect.height() * 0.5;
    if half_w <= 0.0 || half_h <= 0.0 {
        return Vec::new();
    }
    let cx = config.widget_rect.min_x + half_w;
    let cy = config.widget_rect.min_y + half_h;
    let (sin_y, cos_y) = if config.yaw_rad.is_finite() {
        config.yaw_rad.sin_cos()
    } else {
        (0.0, 1.0)
    };

    let mut out = Vec::with_capacity(blips.len());
    for blip in blips {
        if !blip.world_xz[0].is_finite() || !blip.world_xz[1].is_finite() {
            continue;
        }
        let dx = (blip.world_xz[0] - config.center_xz[0]) / radius;
        let dz = (blip.world_xz[1] - config.center_xz[1]) / radius;
        let mut rx = dx * cos_y - dz * sin_y;
        let mut ry = dx * sin_y + dz * cos_y;
        let mut clamped = false;

        if config.circular_clamp {
            let dist = (rx * rx + ry * ry).sqrt();
            if dist > 1.0 {
                rx /= dist;
                ry /= dist;
                clamped = true;
            }
        } else {
            if rx.abs() > 1.0 {
                rx = rx.signum();
                clamped = true;
            }
            if ry.abs() > 1.0 {
                ry = ry.signum();
                clamped = true;
            }
        }

        out.push(MinimapProjectedBlip {
            id: blip.id,
            screen_pos: [cx + rx * half_w, cy + ry * half_h],
            clamped_to_edge: clamped,
            color: blip.color,
            size_px: if blip.size_px.is_finite() {
                blip.size_px.max(1.0)
            } else {
                2.0
            },
        });
    }
    out
}
