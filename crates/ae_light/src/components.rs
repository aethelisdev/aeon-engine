// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! ECS lighting component definitions shared across scene serialization, editor tools,
//! gizmo billboards, and rendering extraction.

use crate::uniforms::PointLightUniform;
use serde::{Deserialize, Serialize};

const fn default_light_intensity() -> f32 {
    1.0
}

const fn default_light_range() -> f32 {
    15.0
}

/// Point light ECS component storing local position offset, RGB color, HDR intensity, and attenuation range.
///
/// Serialized in `.aeworld` archives via `ComponentRegistry`, edited directly through
/// inspector cards with Undo/Redo support, and rendered both in 3D PBR illumination
/// and Edit-mode light billboards.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Light {
    /// Local offset added to the owning entity's world translation (`[x, y, z]`).
    pub position: [f32; 3],
    /// Linear/sRGB light emission tint (`[r, g, b]`).
    pub color: [f32; 3],
    /// HDR emission intensity multiplier (`>= 0.0`, default `1.0`).
    #[serde(default = "default_light_intensity")]
    pub intensity: f32,
    /// Maximum illumination radius in world meters (`> 0.0`, default `15.0`).
    #[serde(default = "default_light_range")]
    pub range: f32,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            position: [0.0, 0.0, 0.0],
            color: [1.0, 1.0, 1.0],
            intensity: default_light_intensity(),
            range: default_light_range(),
        }
    }
}

impl Light {
    /// Converts this component and owning entity world position into a sanitized GPU [`PointLightUniform`],
    /// returning `None` when disabled (`intensity <= 0.0`), collapsed (`range <= 0.001`), or non-finite.
    #[must_use]
    pub fn sanitized_point_params(&self, entity_world_pos: [f32; 3]) -> Option<PointLightUniform> {
        if !self.intensity.is_finite()
            || !self.range.is_finite()
            || self.intensity <= 0.0
            || self.range <= 0.001
        {
            return None;
        }
        let world_x = entity_world_pos[0] + sanitize_coord(self.position[0]);
        let world_y = entity_world_pos[1] + sanitize_coord(self.position[1]);
        let world_z = entity_world_pos[2] + sanitize_coord(self.position[2]);
        if !world_x.is_finite() || !world_y.is_finite() || !world_z.is_finite() {
            return None;
        }
        Some(PointLightUniform {
            position_range: [world_x, world_y, world_z, self.range],
            color_intensity: [
                sanitize_non_negative(self.color[0]),
                sanitize_non_negative(self.color[1]),
                sanitize_non_negative(self.color[2]),
                self.intensity,
            ],
        })
    }
}

const fn sanitize_coord(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

const fn sanitize_non_negative(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::Light;

    #[test]
    fn test_light_sanitized_point_params_accepts_hdr_and_rejects_invalid() {
        let valid = Light {
            position: [0.0, 1.5, -2.0],
            color: [1.0, 0.5, 0.25],
            intensity: 8.0,
            range: 20.0,
        };
        let gpu = valid
            .sanitized_point_params([10.0, 2.0, 5.0])
            .expect("valid point light must convert");
        assert_eq!(gpu.position_range, [10.0, 3.5, 3.0, 20.0]);
        assert_eq!(gpu.color_intensity, [1.0, 0.5, 0.25, 8.0]);

        // Zero intensity, negative range, and NaN fields must be rejected cleanly.
        assert!(
            Light {
                intensity: 0.0,
                ..valid
            }
            .sanitized_point_params([0.0; 3])
            .is_none()
        );
        assert!(
            Light {
                range: -5.0,
                ..valid
            }
            .sanitized_point_params([0.0; 3])
            .is_none()
        );
        assert!(
            Light {
                intensity: f32::NAN,
                ..valid
            }
            .sanitized_point_params([0.0; 3])
            .is_none()
        );
    }
}
