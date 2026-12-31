// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven ECS camera rig and projection configuration components.
//!
//! Enables arbitrary game camera styles (first-person, third-person orbit, 2D/3D planar
//! follow, fixed scene cameras, or script-driven manual control) directly from scene data.

use serde::{Deserialize, Serialize};

/// Projection mode override on an ECS [`CameraRig`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraProjectionMode {
    /// Respect the active scene's default 2D/3D projection.
    #[default]
    Auto,
    /// Force 3D perspective projection using [`CameraRig::fov_y`].
    Perspective,
    /// Force 2D/isometric orthographic projection using [`CameraRig::ortho_scale`].
    Orthographic,
}

/// Tracking and input behavior applied by [`CameraRig`] during Play mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CameraFollowMode {
    /// Spring-arm orbit camera revolving around a target offset using pointer look deltas.
    #[default]
    ThirdPersonOrbit,
    /// First-person view anchored at `target_offset` with direct yaw/pitch pointer look.
    FirstPerson,
    /// Fixed-orientation tracking camera positioned at `target + follow_offset` with optional smoothing.
    PlanarFollow,
    /// Stationary or entity-transform-driven camera using the camera entity's own `Position` and `Rotation`.
    Fixed,
    /// Disables built-in camera automation so game scripts or plugins control the viewport camera directly.
    Manual,
}

fn default_bounds_min() -> [f32; 2] {
    [-1000.0, -1000.0]
}

fn default_bounds_max() -> [f32; 2] {
    [1000.0, 1000.0]
}

fn default_true() -> bool {
    true
}

/// Attachable ECS camera configuration component driving Play-mode viewport behavior.
///
/// When an active `CameraRig` (`is_active == true`) exists in the world, Play-mode camera
/// updates follow its configuration instead of falling back to engine defaults.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CameraRig {
    /// Selects this camera rig as the primary Play-mode viewport driver.
    pub is_active: bool,
    /// Camera tracking and look strategy.
    pub mode: CameraFollowMode,
    /// Projection mode override (`Auto` preserves the scene's 2D/3D projection).
    pub projection: CameraProjectionMode,
    /// Vertical field of view in degrees when using Perspective projection.
    pub fov_y: f32,
    /// Full vertical orthographic viewport height when using Orthographic projection.
    pub ortho_scale: f32,
    /// Near clipping plane distance.
    pub z_near: f32,
    /// Far clipping plane distance.
    pub z_far: f32,
    /// Spring-arm standoff distance behind the target in `ThirdPersonOrbit` mode.
    pub arm_distance: f32,
    /// Local look-target offset from the tracked entity origin (e.g. eye height `[0, 1.5, 0]`).
    pub target_offset: [f32; 3],
    /// Camera world offset relative to the tracked entity in `PlanarFollow` mode.
    pub follow_offset: [f32; 3],
    /// Multiplier applied to incoming look sensitivity.
    pub sensitivity_scale: f32,
    /// Maximum vertical look pitch angle in degrees (`0.0..89.5`).
    pub max_pitch_deg: f32,
    /// Exponential interpolation rate in `PlanarFollow` (`0.0` snaps immediately).
    pub smooth_speed: f32,
    /// Tracks the scene's player/controller entity when `true`, or this entity's own `Position` when `false`.
    pub follow_player: bool,
    /// Whether Play mode should lock the OS cursor for mouselook when this rig is active.
    pub lock_cursor: bool,
    /// Planar `[x, y]` half-extents around camera center where target motion does not pull the camera (`0.0` disables).
    #[serde(default)]
    pub deadzone_half_extents: [f32; 2],
    /// Clamps planar camera XY inside [`Self::bounds_min`]..=[`Self::bounds_max`] when `true`.
    #[serde(default)]
    pub bounds_enabled: bool,
    /// Minimum planar world coordinate `[min_x, min_y]` for [`CameraFollowMode::PlanarFollow`].
    #[serde(default = "default_bounds_min")]
    pub bounds_min: [f32; 2],
    /// Maximum planar world coordinate `[max_x, max_y]` for [`CameraFollowMode::PlanarFollow`].
    #[serde(default = "default_bounds_max")]
    pub bounds_max: [f32; 2],
    /// Shrinks bounds by orthographic half-viewport extents so screen edges never leave the level bounds.
    #[serde(default = "default_true")]
    pub bounds_clamp_viewport: bool,
}

impl Default for CameraRig {
    fn default() -> Self {
        Self {
            is_active: true,
            mode: CameraFollowMode::ThirdPersonOrbit,
            projection: CameraProjectionMode::Auto,
            fov_y: 45.0,
            ortho_scale: 10.0,
            z_near: 0.1,
            z_far: 1000.0,
            arm_distance: 6.0,
            target_offset: [0.0, 1.5, 0.0],
            follow_offset: [0.0, 0.0, 10.0],
            sensitivity_scale: 1.0,
            max_pitch_deg: 75.0,
            smooth_speed: 0.0,
            follow_player: true,
            lock_cursor: true,
            deadzone_half_extents: [0.0, 0.0],
            bounds_enabled: false,
            bounds_min: default_bounds_min(),
            bounds_max: default_bounds_max(),
            bounds_clamp_viewport: true,
        }
    }
}
