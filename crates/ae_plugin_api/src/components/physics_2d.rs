// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure ECS 2D rigid body, velocity, collider, shape, and joint component definitions (no backend handles).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::identity::{AssetGuid, EntityGuid};

use super::physics_2d_settings::ColliderMaterial2D;

/// Simulation integration mode for a 2D rigid body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RigidBodyType2D {
    /// Simulated under forces, gravity, and impulses.
    #[default]
    Dynamic,
    /// Infinite-mass immovable world geometry.
    Fixed,
    /// User-controlled velocity kinematics.
    KinematicVelocity,
    /// User-controlled sweep/target-pose kinematics.
    KinematicPosition,
}

/// Axis motion locks for a 2D rigid body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BodyConstraints2D {
    /// Prevents linear translation along world X.
    pub freeze_x: bool,
    /// Prevents linear translation along world Y.
    pub freeze_y: bool,
    /// Prevents planar Z-axis angular rotation.
    pub freeze_rotation: bool,
}

/// Visual transform smoothing mode applied between fixed 2D physics steps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum InterpolationMode2D {
    /// Uses the latest simulated pose directly without visual blending.
    #[default]
    None,
    /// Linearly blends between `prev_isometry` and `curr_isometry` by the frame alpha.
    Interpolate,
    /// Predicts ahead from velocity over the fractional frame remainder.
    Extrapolate,
}

/// Pure ECS rigid body specification component for 2D physics entities.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RigidBody2D {
    /// Body integration type.
    pub body_type: RigidBodyType2D,
    /// Enables or suspends simulation participation without destroying ECS components.
    pub simulated: bool,
    /// Per-axis linear and rotational constraints.
    pub constraints: BodyConstraints2D,
    /// Render-frame transform interpolation mode.
    pub interpolation: InterpolationMode2D,
    /// Multiplier applied to global gravity.
    pub gravity_scale: f32,
    /// Linear velocity exponential damping factor (`>= 0.0`).
    pub linear_damping: f32,
    /// Angular velocity exponential damping factor (`>= 0.0`).
    pub angular_damping: f32,
    /// Enables continuous collision detection against fast-moving tunnel scenarios.
    pub ccd_enabled: bool,
    /// Spawns the rigid body in an initial sleeping state until disturbed or woken.
    pub start_asleep: bool,
    /// Allows the island solver to put this body to sleep when idle.
    pub sleep_enabled: bool,
    /// Normalized linear speed threshold below which sleeping may begin.
    pub sleep_linear_threshold: f32,
    /// Angular speed threshold (rad/s) below which sleeping may begin.
    pub sleep_angular_threshold: f32,
    /// Minimum idle duration (seconds) before transitioning to sleep.
    pub sleep_time_until_sleep: f32,
    /// Optional explicit mass override (`kg`); if `None`, computed from collider density * area.
    pub mass_override: Option<f32>,
    /// Optional center-of-mass override in body-local coordinates.
    pub center_of_mass_override: Option<[f32; 2]>,
    /// Optional moment-of-inertia override about the body's local origin.
    pub inertia_override: Option<f32>,
}

impl Default for RigidBody2D {
    fn default() -> Self {
        Self {
            body_type: RigidBodyType2D::Dynamic,
            simulated: true,
            constraints: BodyConstraints2D::default(),
            interpolation: InterpolationMode2D::None,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.05,
            ccd_enabled: false,
            start_asleep: false,
            sleep_enabled: true,
            sleep_linear_threshold: 0.4,
            sleep_angular_threshold: 0.5,
            sleep_time_until_sleep: 2.0,
            mass_override: None,
            center_of_mass_override: None,
            inertia_override: None,
        }
    }
}

/// Planar linear and angular velocity state for a 2D rigid body.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Velocity2D {
    /// Linear velocity in world units per second.
    pub linear: [f32; 2],
    /// Angular velocity in radians per second.
    pub angular: f32,
}

/// Persistent external force and torque applied every fixed step to a 2D rigid body.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConstantForce2D {
    /// Force vector in world space.
    pub force: [f32; 2],
    /// Force vector rotated by the body's world orientation.
    pub relative_force: [f32; 2],
    /// Continuous planar torque around the Z axis.
    pub torque: f32,
    /// Toggles application of this constant force without removing the component.
    pub enabled: bool,
}

impl Default for ConstantForce2D {
    fn default() -> Self {
        Self {
            force: [0.0, 0.0],
            relative_force: [0.0, 0.0],
            torque: 0.0,
            enabled: true,
        }
    }
}

/// Geometry generation mode for grid-based tilemap composite colliders.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompositeGeometryMode2D {
    /// Generates merged exterior/hole boundary contour chains with zero internal tile seams.
    #[default]
    Outlines,
    /// Generates solid interior merged convex polygons capable of pushing embedded bodies outward.
    Polygons,
}

/// Cell geometry shape descriptor within a [`ColliderShape2D::CompositeGrid`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TileShape2D {
    /// Empty non-colliding tile.
    #[default]
    Empty,
    /// Full unit square occupying `[0..=256, 0..=256]`.
    Full,
    /// Lower half tile `[0..=256, 0..=128]`.
    HalfBottom,
    /// Upper half tile `[0..=256, 128..=256]`.
    HalfTop,
    /// Left half tile `[0..=128, 0..=256]`.
    HalfLeft,
    /// Right half tile `[128..=256, 0..=256]`.
    HalfRight,
    /// Right-ascending 45-degree wedge (`(0,0) -> (256,0) -> (256,256)`).
    Slope45UpRight,
    /// Left-ascending 45-degree wedge (`(0,0) -> (256,0) -> (0,256)`).
    Slope45UpLeft,
    /// Custom fixed-point polygon referencing `custom_palette[index]` (units of `1/256` cell).
    Custom(u16),
}

/// Sub-shape entry inside a [`ColliderShape2D::Compound`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompoundPart2D {
    /// Local translation offset relative to parent collider frame.
    pub position: [f32; 2],
    /// Local rotation angle (radians).
    pub rotation_rad: f32,
    /// Child shape geometry.
    pub shape: ColliderShape2D,
}

/// Collision shape variants for 2D colliders; every variant carries a uniform `edge_radius` skin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ColliderShape2D {
    /// Axis-aligned box defined by half extents plus rounding margin.
    Cuboid {
        half_extents: [f32; 2],
        edge_radius: f32,
    },
    /// Disc defined by radius plus uniform `edge_radius` inflation.
    Circle { radius: f32, edge_radius: f32 },
    /// Capsule aligned vertically (`horizontal == false`) or horizontally (`horizontal == true`).
    Capsule {
        half_height: f32,
        radius: f32,
        horizontal: bool,
        edge_radius: f32,
    },
    /// Line segment between two local points with thickness `edge_radius`.
    Segment {
        a: [f32; 2],
        b: [f32; 2],
        edge_radius: f32,
    },
    /// Solid 2D triangle with optional rounded skin.
    Triangle {
        a: [f32; 2],
        b: [f32; 2],
        c: [f32; 2],
        edge_radius: f32,
    },
    /// Convex polygon hull defined by counter-clockwise local vertices.
    ConvexPolygon {
        points: Vec<[f32; 2]>,
        edge_radius: f32,
    },
    /// General (possibly concave) polygon decomposed via convex decomposition.
    Polygon {
        points: Vec<[f32; 2]>,
        edge_radius: f32,
    },
    /// Open or closed polyline chain with optional capsule ribbon thickness (`edge_radius > 0`).
    Polyline {
        vertices: Vec<[f32; 2]>,
        closed: bool,
        edge_radius: f32,
    },
    /// Chunked grid tilemap composite supporting slopes, half-blocks, and custom fixed-point tiles.
    CompositeGrid {
        /// Physical size `[width, height]` of a single tile cell.
        cell_size: [f32; 2],
        /// Tile count `[cols, rows]` per independently rebuilt chunk.
        chunk_size: [u16; 2],
        /// Shared custom tile polygons in fixed-point `[0..=256]` sub-cell integer units.
        custom_palette: Vec<Vec<[i32; 2]>>,
        /// Per-chunk dense tile buffers keyed deterministically by `[chunk_x, chunk_y]`.
        #[serde(with = "chunk_map_serde")]
        occupied_chunks: BTreeMap<[i32; 2], Vec<TileShape2D>>,
        /// Selects hollow contour outlines vs solid convex decomposition.
        mode: CompositeGeometryMode2D,
        /// Rounding / thickness margin applied to extracted composite geometry.
        edge_radius: f32,
    },
    /// Explicit compound hierarchy of transformed sub-shapes.
    Compound { parts: Vec<CompoundPart2D> },
}

impl Default for ColliderShape2D {
    fn default() -> Self {
        Self::Cuboid {
            half_extents: [0.5, 0.5],
            edge_radius: 0.0,
        }
    }
}

impl ColliderShape2D {
    /// Returns the non-negative finite `edge_radius` configured on this shape (or `true` across compound parts).
    #[must_use]
    pub fn has_valid_edge_radius(&self) -> bool {
        let valid = |r: f32| r.is_finite() && r >= 0.0;
        match self {
            Self::Cuboid { edge_radius, .. }
            | Self::Circle { edge_radius, .. }
            | Self::Capsule { edge_radius, .. }
            | Self::Segment { edge_radius, .. }
            | Self::Triangle { edge_radius, .. }
            | Self::ConvexPolygon { edge_radius, .. }
            | Self::Polygon { edge_radius, .. }
            | Self::Polyline { edge_radius, .. }
            | Self::CompositeGrid { edge_radius, .. } => valid(*edge_radius),
            Self::Compound { parts } => parts.iter().all(|p| p.shape.has_valid_edge_radius()),
        }
    }

    /// Returns the shape's direct `edge_radius` margin (`0.0` for `Compound` container).
    #[must_use]
    pub fn edge_radius(&self) -> f32 {
        match self {
            Self::Cuboid { edge_radius, .. }
            | Self::Circle { edge_radius, .. }
            | Self::Capsule { edge_radius, .. }
            | Self::Segment { edge_radius, .. }
            | Self::Triangle { edge_radius, .. }
            | Self::ConvexPolygon { edge_radius, .. }
            | Self::Polygon { edge_radius, .. }
            | Self::Polyline { edge_radius, .. }
            | Self::CompositeGrid { edge_radius, .. } => *edge_radius,
            Self::Compound { .. } => 0.0,
        }
    }
}

/// 2D collider component attached to a rigid body entity, descendant, or body-less static entity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Collider2D {
    /// Geometric shape definition.
    pub shape: ColliderShape2D,
    /// Collision matrix layer index in `0..32`.
    pub layer: u8,
    /// Optional explicit bitmask intersected with `Physics2DSettings::layer_matrix[layer]`.
    pub filter_override: Option<u32>,
    /// Marks collider as a trigger volume generating intersection events without physical response.
    pub is_sensor: bool,
    /// Local position offset relative to entity or parent body frame.
    pub offset: [f32; 2],
    /// Local rotation offset in radians.
    pub rotation_offset_rad: f32,
    /// Optional shared [`crate::PhysicsMaterial2DAsset`] GUID for cross-collider hot-reload.
    pub material_asset: Option<AssetGuid>,
    /// Optional per-collider surface material override taking precedence over `material_asset`.
    pub material_override: Option<ColliderMaterial2D>,
    /// Opt-in flag enabling `CollisionEnter2D` / `CollisionExit2D` (and `ContactForce2D`) emission.
    pub report_collision_events: bool,
    /// Opt-in flag enabling steady-frame `CollisionStay2D` / `TriggerStay2D` emission for this collider.
    pub report_stay_events: bool,
    /// Impulse/force threshold above which `ContactForce2D` events trigger when collision events are opted in.
    pub contact_force_threshold: f32,
    /// Enables or suspends this collider without detaching it from the entity.
    pub enabled: bool,
}

impl Default for Collider2D {
    fn default() -> Self {
        Self {
            shape: ColliderShape2D::default(),
            layer: 0,
            filter_override: None,
            is_sensor: false,
            offset: [0.0, 0.0],
            rotation_offset_rad: 0.0,
            material_asset: None,
            material_override: None,
            report_collision_events: false,
            report_stay_events: false,
            contact_force_threshold: 0.0,
            enabled: true,
        }
    }
}

/// Variant-specific constraint geometry, limits, motors, and spring tuning for [`Joint2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum JointKind2D {
    /// Planar hinge joint locking both linear axes and optionally limiting/motorizing angle.
    Revolute {
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        reference_angle_rad: f32,
        enable_limits: bool,
        lower_angle_rad: f32,
        upper_angle_rad: f32,
        enable_motor: bool,
        motor_speed_rad_s: f32,
        max_motor_torque: f32,
    },
    /// Rigid or rope-like distance constraint keeping anchors within `[min_distance, max_distance]`.
    Distance {
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        min_distance: f32,
        max_distance: f32,
        is_rope: bool,
        auto_configure_distance: bool,
    },
    /// Mass-independent damped spring using natural `frequency_hz` and `damping_ratio`.
    Spring {
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        rest_length: f32,
        frequency_hz: f32,
        damping_ratio: f32,
        auto_configure_distance: bool,
    },
    /// Linear slider constraint along `local_axis` with optional translation limits and linear motor.
    Prismatic {
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        local_axis: [f32; 2],
        enable_limits: bool,
        lower_translation: f32,
        upper_translation: f32,
        enable_motor: bool,
        motor_speed: f32,
        max_motor_force: f32,
    },
    /// Weld constraint rigidly locking linear and rotational offsets between two bodies.
    Fixed {
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        reference_angle_rad: f32,
    },
    /// Vehicle wheel suspension combining sliding spring travel along `local_axis` with wheel rotation drive.
    Wheel {
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        local_axis: [f32; 2],
        frequency_hz: f32,
        damping_ratio: f32,
        min_travel: f32,
        max_travel: f32,
        enable_motor: bool,
        motor_speed_rad_s: f32,
        max_motor_torque: f32,
    },
    /// Single-body world target spring/damper attached via sentinel anchor body (ideal for cursor dragging).
    Target {
        local_anchor: [f32; 2],
        target: [f32; 2],
        max_force: f32,
        frequency_hz: f32,
        damping_ratio: f32,
    },
    /// Top-down linear and angular friction damper bounded by `max_force` and `max_torque`.
    Friction {
        local_anchor_a: [f32; 2],
        local_anchor_b: [f32; 2],
        max_force: f32,
        max_torque: f32,
    },
    /// Compliant relative offset/angle servo maintaining target pose between two bodies.
    Relative {
        linear_offset: [f32; 2],
        angular_offset_rad: f32,
        correction_factor: f32,
        max_force: f32,
        max_torque: f32,
        auto_configure_offset: bool,
    },
}

impl Default for JointKind2D {
    fn default() -> Self {
        Self::Revolute {
            local_anchor_a: [0.0, 0.0],
            local_anchor_b: [0.0, 0.0],
            reference_angle_rad: 0.0,
            enable_limits: false,
            lower_angle_rad: -core::f32::consts::FRAC_PI_2,
            upper_angle_rad: core::f32::consts::FRAC_PI_2,
            enable_motor: false,
            motor_speed_rad_s: 0.0,
            max_motor_torque: 100.0,
        }
    }
}

/// Breakable 2D constraint joint component with world reaction telemetry outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Joint2D {
    /// Target entity GUID (`None` binds world-space joints such as `Target` or ground `Friction`).
    pub connected_entity: Option<EntityGuid>,
    /// Automatically computes `local_anchor_b` (or relative offset) from scene placements when true.
    pub auto_configure_connected_anchor: bool,
    /// Allows contacts between the two connected bodies while active.
    pub collide_connected: bool,
    /// Optional force threshold (Newtons) above which the joint breaks and emits `JointBroken2D`.
    pub break_force: Option<f32>,
    /// Optional torque threshold (N·m) above which the joint breaks and emits `JointBroken2D`.
    pub break_torque: Option<f32>,
    /// Runtime broken state once thresholds are exceeded or `BreakJoint2D` is issued.
    pub broken: bool,
    /// Solver reaction force vector in world space measured after the last step (Newtons).
    pub reaction_force: [f32; 2],
    /// Solver reaction torque around Z measured after the last step (N·m).
    pub reaction_torque: f32,
    /// Runtime relative joint angle (radians).
    pub current_angle_rad: f32,
    /// Runtime joint linear/angular speed along the primary axis.
    pub joint_speed: f32,
    /// Runtime linear translation offset along prismatic/wheel axes.
    pub current_translation: f32,
    /// Joint constraint type and specific tuning fields.
    pub kind: JointKind2D,
}

impl Default for Joint2D {
    fn default() -> Self {
        Self {
            connected_entity: None,
            auto_configure_connected_anchor: true,
            collide_connected: false,
            break_force: None,
            break_torque: None,
            broken: false,
            reaction_force: [0.0, 0.0],
            reaction_torque: 0.0,
            current_angle_rad: 0.0,
            joint_speed: 0.0,
            current_translation: 0.0,
            kind: JointKind2D::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_physics_2d_shapes_and_all_joints_postcard_roundtrip() {
        let mut chunks = BTreeMap::new();
        chunks.insert(
            [0, 0],
            vec![
                TileShape2D::Full,
                TileShape2D::HalfBottom,
                TileShape2D::Slope45UpRight,
                TileShape2D::Custom(0),
            ],
        );

        let composite = Collider2D {
            shape: ColliderShape2D::CompositeGrid {
                cell_size: [1.0, 1.0],
                chunk_size: [16, 16],
                custom_palette: vec![vec![[0, 0], [256, 0], [128, 256]]],
                occupied_chunks: chunks,
                mode: CompositeGeometryMode2D::Outlines,
                edge_radius: 0.05,
            },
            layer: 3,
            report_collision_events: true,
            contact_force_threshold: 10.0,
            ..Default::default()
        };
        let encoded_col = postcard::to_allocvec(&composite).expect("encode collider");
        let decoded_col: Collider2D = postcard::from_bytes(&encoded_col).expect("decode collider");
        assert_eq!(composite, decoded_col);
        assert!(decoded_col.shape.has_valid_edge_radius());

        let joints = [
            JointKind2D::Revolute {
                local_anchor_a: [0.0, 0.5],
                local_anchor_b: [0.0, -0.5],
                reference_angle_rad: 0.1,
                enable_limits: true,
                lower_angle_rad: -1.0,
                upper_angle_rad: 1.0,
                enable_motor: true,
                motor_speed_rad_s: 2.0,
                max_motor_torque: 50.0,
            },
            JointKind2D::Distance {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [1.0, 0.0],
                min_distance: 0.5,
                max_distance: 2.0,
                is_rope: true,
                auto_configure_distance: false,
            },
            JointKind2D::Spring {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 1.0],
                rest_length: 1.0,
                frequency_hz: 6.0,
                damping_ratio: 0.7,
                auto_configure_distance: false,
            },
            JointKind2D::Prismatic {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                local_axis: [1.0, 0.0],
                enable_limits: true,
                lower_translation: -2.0,
                upper_translation: 2.0,
                enable_motor: false,
                motor_speed: 0.0,
                max_motor_force: 25.0,
            },
            JointKind2D::Fixed {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.2, 0.3],
                reference_angle_rad: 0.5,
            },
            JointKind2D::Wheel {
                local_anchor_a: [0.0, -0.4],
                local_anchor_b: [0.0, 0.0],
                local_axis: [0.0, 1.0],
                frequency_hz: 8.0,
                damping_ratio: 0.5,
                min_travel: -0.3,
                max_travel: 0.3,
                enable_motor: true,
                motor_speed_rad_s: 12.0,
                max_motor_torque: 80.0,
            },
            JointKind2D::Target {
                local_anchor: [0.1, 0.2],
                target: [5.0, 3.0],
                max_force: 500.0,
                frequency_hz: 5.0,
                damping_ratio: 1.0,
            },
            JointKind2D::Friction {
                local_anchor_a: [0.0, 0.0],
                local_anchor_b: [0.0, 0.0],
                max_force: 20.0,
                max_torque: 5.0,
            },
            JointKind2D::Relative {
                linear_offset: [1.0, 0.5],
                angular_offset_rad: 0.25,
                correction_factor: 0.4,
                max_force: 100.0,
                max_torque: 30.0,
                auto_configure_offset: false,
            },
        ];

        for kind in joints {
            let joint = Joint2D {
                kind,
                break_force: Some(150.0),
                ..Default::default()
            };
            let bytes = postcard::to_allocvec(&joint).expect("encode joint");
            let back: Joint2D = postcard::from_bytes(&bytes).expect("decode joint");
            assert_eq!(joint, back);
        }
    }

    #[test]
    fn test_negative_edge_radius_and_nan_validation() {
        let neg_circle = ColliderShape2D::Circle {
            radius: 1.0,
            edge_radius: -0.05,
        };
        assert!(!neg_circle.has_valid_edge_radius());

        let nan_compound = ColliderShape2D::Compound {
            parts: vec![CompoundPart2D {
                position: [0.0, 0.0],
                rotation_rad: 0.0,
                shape: ColliderShape2D::Capsule {
                    half_height: 0.5,
                    radius: 0.2,
                    horizontal: false,
                    edge_radius: f32::NAN,
                },
            }],
        };
        assert!(!nan_compound.has_valid_edge_radius());
    }

    #[test]
    fn test_composite_grid_json_and_binary_roundtrip_plus_invalid_key_rejection() {
        let mut chunks = BTreeMap::new();
        chunks.insert(
            [-1, 0],
            vec![TileShape2D::Full, TileShape2D::Slope45UpRight],
        );
        chunks.insert(
            [2, -3],
            vec![TileShape2D::HalfBottom, TileShape2D::Custom(0)],
        );

        let original = ColliderShape2D::CompositeGrid {
            cell_size: [1.0, 1.0],
            chunk_size: [2, 1],
            custom_palette: vec![vec![[0, 0], [256, 0], [256, 128]]],
            occupied_chunks: chunks,
            mode: CompositeGeometryMode2D::Outlines,
            edge_radius: 0.02,
        };

        let bin = postcard::to_allocvec(&original).expect("postcard encode");
        let bin_back: ColliderShape2D = postcard::from_bytes(&bin).expect("postcard decode");
        assert_eq!(original, bin_back);

        let json = serde_json::to_string(&original).expect("json encode");
        let json_back: ColliderShape2D = serde_json::from_str(&json).expect("json decode");
        assert_eq!(original, json_back);

        let bracket_json = json.replace("\"-1,0\"", "\"[-1, 0]\"");
        let bracket_back: ColliderShape2D =
            serde_json::from_str(&bracket_json).expect("bracket key decode");
        assert_eq!(original, bracket_back);

        let invalid = json.replace("\"2,-3\"", "\"bad_key\"");
        assert!(
            serde_json::from_str::<ColliderShape2D>(&invalid).is_err(),
            "malformed composite chunk coordinate key must be rejected"
        );
    }
}

mod chunk_map_serde {
    use std::collections::BTreeMap;
    use std::fmt;

    use serde::de::{Error as DeError, MapAccess, SeqAccess, Visitor};
    use serde::ser::SerializeMap;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::TileShape2D;

    fn parse_chunk_key(raw: &str) -> Option<[i32; 2]> {
        let trimmed = raw
            .trim()
            .strip_prefix('[')
            .and_then(|s| s.strip_suffix(']'))
            .unwrap_or(raw.trim());
        let (x_str, y_str) = trimmed.split_once(',')?;
        let x = x_str.trim().parse::<i32>().ok()?;
        let y = y_str.trim().parse::<i32>().ok()?;
        Some([x, y])
    }

    pub fn serialize<S>(
        chunks: &BTreeMap<[i32; 2], Vec<TileShape2D>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        if !serializer.is_human_readable() {
            return chunks.serialize(serializer);
        }
        let mut map = serializer.serialize_map(Some(chunks.len()))?;
        for (&[cx, cy], tiles) in chunks {
            map.serialize_entry(&format!("{cx},{cy}"), tiles)?;
        }
        map.end()
    }

    pub fn deserialize<'de, D>(
        deserializer: D,
    ) -> Result<BTreeMap<[i32; 2], Vec<TileShape2D>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        if !deserializer.is_human_readable() {
            return BTreeMap::<[i32; 2], Vec<TileShape2D>>::deserialize(deserializer);
        }

        struct HumanReadableChunksVisitor;

        impl<'de> Visitor<'de> for HumanReadableChunksVisitor {
            type Value = BTreeMap<[i32; 2], Vec<TileShape2D>>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a map of 'x,y' keys or sequence of ([x,y], tiles) pairs")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut out = BTreeMap::new();
                while let Some((k, v)) = map.next_entry::<String, Vec<TileShape2D>>()? {
                    let coords = parse_chunk_key(&k).ok_or_else(|| {
                        DeError::custom(format!("invalid composite chunk coordinate '{k}'"))
                    })?;
                    out.insert(coords, v);
                }
                Ok(out)
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut out = BTreeMap::new();
                while let Some((coords, v)) = seq.next_element::<([i32; 2], Vec<TileShape2D>)>()? {
                    out.insert(coords, v);
                }
                Ok(out)
            }
        }

        deserializer.deserialize_any(HumanReadableChunksVisitor)
    }
}
