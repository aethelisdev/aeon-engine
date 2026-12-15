// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 2D physics effector component definitions (`AreaForce`, `PointGravity`, `Buoyancy`, `PlatformOneWay`, `SurfaceConveyor`).

use serde::{Deserialize, Serialize};

/// Distance attenuation curve applied by [`EffectorKind2D::PointGravity`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PointForceMode2D {
    /// Constant force magnitude regardless of distance.
    #[default]
    Constant,
    /// Force scales inversely with distance (`magnitude / max(d * scale, eps)`).
    InverseLinear,
    /// Force scales inversely with squared distance (`magnitude / max((d * scale)^2, eps)`).
    InverseSquare,
}

/// Specific 2D effector behavior variant.
///
/// Volumes (`AreaForce`, `PointGravity`, `Buoyancy`) require a sensor [`crate::Collider2D`]
/// (`is_sensor == true`) on the same entity or a child to define their spatial region, whereas
/// contact effectors (`PlatformOneWay`, `SurfaceConveyor`) operate on solid (`is_sensor == false`) colliders.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum EffectorKind2D {
    /// Directional force and fluid drag applied across bodies intersecting the sensor volume.
    AreaForce {
        direction: [f32; 2],
        magnitude: f32,
        force_angle_global: bool,
        linear_drag: f32,
        angular_drag: f32,
    },
    /// Radial attractor/repulsor centered at the effector's origin.
    PointGravity {
        force_mode: PointForceMode2D,
        distance_scale: f32,
        force_magnitude: f32,
        linear_drag: f32,
        angular_drag: f32,
    },
    /// Local-surface fluid buoyancy computing submerged area and centroid righting torque.
    Buoyancy {
        /// Fluid surface height relative to the effector entity's local Y axis.
        surface_level_y: f32,
        density: f32,
        linear_drag: f32,
        angular_drag: f32,
        flow_angle_deg: f32,
        flow_magnitude: f32,
    },
    /// Directional semi-solid surface allowing pass-through from below without apex popping.
    PlatformOneWay {
        surface_arc_deg: f32,
        rotational_offset_deg: f32,
        allow_drop_through: bool,
        penetration_skin: f32,
        use_side_friction: bool,
        use_side_bounce: bool,
        use_one_way_grouping: bool,
    },
    /// Tangential belt speed injected into solver contact manifolds.
    SurfaceConveyor {
        speed: f32,
        max_force: f32,
        surface_scale: f32,
    },
}

impl Default for EffectorKind2D {
    fn default() -> Self {
        Self::PlatformOneWay {
            surface_arc_deg: 180.0,
            rotational_offset_deg: 0.0,
            allow_drop_through: true,
            penetration_skin: 0.02,
            use_side_friction: false,
            use_side_bounce: false,
            use_one_way_grouping: false,
        }
    }
}

/// 2D physics effector component attached to sensor volumes or solid surface colliders.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Effector2D {
    /// Enables or suspends effector force/hook processing.
    pub enabled: bool,
    /// When true, restricts affected targets to layers matching `collider_mask`.
    pub use_collider_mask: bool,
    /// 32-bit layer mask tested against overlapping/contacting colliders.
    pub collider_mask: u32,
    /// Multiplier applied to effector force output.
    pub force_scale: f32,
    /// Effector mode and variant parameters.
    pub kind: EffectorKind2D,
}

impl Default for Effector2D {
    fn default() -> Self {
        Self {
            enabled: true,
            use_collider_mask: true,
            collider_mask: u32::MAX,
            force_scale: 1.0,
            kind: EffectorKind2D::default(),
        }
    }
}

impl Effector2D {
    /// Returns true if this effector defines its region via a `Collider2D { is_sensor: true }`.
    #[must_use]
    pub const fn requires_sensor_volume(&self) -> bool {
        matches!(
            self.kind,
            EffectorKind2D::AreaForce { .. }
                | EffectorKind2D::PointGravity { .. }
                | EffectorKind2D::Buoyancy { .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_effector_sensor_volume_rules_and_roundtrip() {
        let sensor_kinds = [
            EffectorKind2D::AreaForce {
                direction: [1.0, 0.0],
                magnitude: 15.0,
                force_angle_global: false,
                linear_drag: 1.0,
                angular_drag: 0.2,
            },
            EffectorKind2D::PointGravity {
                force_mode: PointForceMode2D::InverseSquare,
                distance_scale: 1.0,
                force_magnitude: -40.0,
                linear_drag: 0.5,
                angular_drag: 0.1,
            },
            EffectorKind2D::Buoyancy {
                surface_level_y: 0.25,
                density: 2.0,
                linear_drag: 3.0,
                angular_drag: 1.5,
                flow_angle_deg: 0.0,
                flow_magnitude: 2.0,
            },
        ];
        for kind in sensor_kinds {
            let eff = Effector2D {
                kind,
                ..Default::default()
            };
            assert!(eff.requires_sensor_volume());
            let bytes = postcard::to_allocvec(&eff).expect("encode effector");
            let decoded: Effector2D = postcard::from_bytes(&bytes).expect("decode effector");
            assert_eq!(eff, decoded);
        }

        let solid_kinds = [
            EffectorKind2D::PlatformOneWay {
                surface_arc_deg: 170.0,
                rotational_offset_deg: 0.0,
                allow_drop_through: true,
                penetration_skin: 0.02,
                use_side_friction: true,
                use_side_bounce: false,
                use_one_way_grouping: true,
            },
            EffectorKind2D::SurfaceConveyor {
                speed: 4.5,
                max_force: 200.0,
                surface_scale: 1.0,
            },
        ];
        for kind in solid_kinds {
            let eff = Effector2D {
                kind,
                ..Default::default()
            };
            assert!(!eff.requires_sensor_volume());
        }
    }
}
