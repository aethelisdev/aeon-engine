// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Local environment reflection probe ECS component for interior and local IBL overrides.

use serde::{Deserialize, Serialize};

/// Influence volume shape evaluated when assigning a [`ReflectionProbe`] to nearby geometry.
#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ProbeInfluenceShape {
    /// Axis-aligned bounding box around the probe center supporting parallax box-projection.
    #[default]
    Box = 0,
    /// Radial sphere of radius `extents[0]` centered at the probe world position.
    Sphere = 1,
}

/// Optional local environment cubemap capture volume providing interior or localized Split-Sum IBL.
///
/// Entities outside every active probe fall back to the global procedural sky IBL.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReflectionProbe {
    /// Influence boundary volume geometry (`Box` or `Sphere`).
    pub shape: ProbeInfluenceShape,
    /// Half-extents `[hx, hy, hz]` in meters (`extents[0]` serves as radius when `Sphere`).
    pub extents: [f32; 3],
    /// Smooth falloff margin inside the influence boundary in meters.
    pub blend_distance: f32,
    /// Target cubemap resolution per face (`64`, `128`, or `256`).
    pub resolution: u32,
    /// Indirect reflection intensity multiplier (`>= 0.0`, default `1.0`).
    pub intensity: f32,
    /// Overlapping probe precedence (higher priority wins when multiple probes enclose an object).
    pub priority: i32,
    /// Requests GPU re-capture and IBL convolution on the next render pass.
    pub dirty: bool,
    /// Enables box-projected parallax correction for local room reflections.
    pub box_projection: bool,
}

impl Default for ReflectionProbe {
    fn default() -> Self {
        Self {
            shape: ProbeInfluenceShape::Box,
            extents: [10.0, 5.0, 10.0],
            blend_distance: 1.0,
            resolution: 128,
            intensity: 1.0,
            priority: 0,
            dirty: true,
            box_projection: true,
        }
    }
}

impl ReflectionProbe {
    /// Returns a sanitized copy clamping extents, resolution (`64`/`128`/`256`), and intensity to valid ranges.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let clamp_extent = |v: f32, fb: f32| {
            if v.is_finite() && v > 0.05 {
                v.clamp(0.05, 10_000.0)
            } else {
                fb
            }
        };
        let resolution = match self.resolution {
            0..=95 => 64,
            96..=191 => 128,
            _ => 256,
        };
        Self {
            shape: self.shape,
            extents: [
                clamp_extent(self.extents[0], 10.0),
                clamp_extent(self.extents[1], 5.0),
                clamp_extent(self.extents[2], 10.0),
            ],
            blend_distance: if self.blend_distance.is_finite() {
                self.blend_distance.clamp(0.0, 100.0)
            } else {
                1.0
            },
            resolution,
            intensity: if self.intensity.is_finite() && self.intensity >= 0.0 {
                self.intensity.clamp(0.0, 64.0)
            } else {
                1.0
            },
            priority: self.priority,
            dirty: self.dirty,
            box_projection: self.box_projection,
        }
    }

    /// Returns `true` when `point` falls inside this probe's influence volume centered at `center`.
    #[must_use]
    pub fn contains_point(&self, center: [f32; 3], point: [f32; 3]) -> bool {
        if !point.iter().all(|v| v.is_finite()) || !center.iter().all(|v| v.is_finite()) {
            return false;
        }
        let s = self.sanitized();
        let dx = (point[0] - center[0]).abs();
        let dy = (point[1] - center[1]).abs();
        let dz = (point[2] - center[2]).abs();
        match s.shape {
            ProbeInfluenceShape::Box => {
                dx <= s.extents[0] && dy <= s.extents[1] && dz <= s.extents[2]
            }
            ProbeInfluenceShape::Sphere => {
                let r = s.extents[0];
                dx * dx + dy * dy + dz * dz <= r * r
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ProbeInfluenceShape, ReflectionProbe};

    #[test]
    fn test_reflection_probe_sanitization_and_containment_bounds() {
        let malformed = ReflectionProbe {
            shape: ProbeInfluenceShape::Box,
            extents: [-5.0, f32::NAN, 0.0],
            blend_distance: f32::INFINITY,
            resolution: 999,
            intensity: -2.0,
            priority: 3,
            dirty: false,
            box_projection: true,
        };
        let clean = malformed.sanitized();
        assert_eq!(clean.extents, [10.0, 5.0, 10.0]);
        assert_eq!(clean.blend_distance, 1.0);
        assert_eq!(clean.resolution, 256);
        assert_eq!(clean.intensity, 1.0);

        let box_probe = ReflectionProbe::default();
        assert!(box_probe.contains_point([0.0, 0.0, 0.0], [9.9, 4.9, -9.9]));
        assert!(!box_probe.contains_point([0.0, 0.0, 0.0], [10.1, 0.0, 0.0]));
        assert!(!box_probe.contains_point([0.0, 0.0, 0.0], [f32::NAN, 0.0, 0.0]));

        let sphere_probe = ReflectionProbe {
            shape: ProbeInfluenceShape::Sphere,
            extents: [5.0, 5.0, 5.0],
            ..ReflectionProbe::default()
        };
        assert!(sphere_probe.contains_point([1.0, 0.0, 0.0], [4.0, 3.0, 0.0]));
        assert!(!sphere_probe.contains_point([1.0, 0.0, 0.0], [5.0, 4.0, 0.0]));
    }
}
