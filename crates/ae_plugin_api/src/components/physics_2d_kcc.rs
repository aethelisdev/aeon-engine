// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 2D kinematic character controller configuration and grounded/coyote-time telemetry outputs.

use serde::{Deserialize, Serialize};

/// Pure ECS 2D kinematic character controller component with slope, autostep, corner correction, and coyote time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CharacterController2D {
    /// Vertical capsule half-height (excludes hemispherical end caps).
    pub half_height: f32,
    /// Capsule radius.
    pub radius: f32,
    /// Maximum surface slope angle (degrees) the character can walk up.
    pub max_slope_climb_deg: f32,
    /// Minimum surface slope angle (degrees) on which the character slides down.
    pub min_slope_slide_deg: f32,
    /// Maximum vertical step height the character automatically steps onto.
    pub autostep_max_height: f32,
    /// Minimum horizontal tread width required for autostepping.
    pub autostep_min_width: f32,
    /// Allows autostepping onto dynamic rigid bodies when true.
    pub autostep_include_dynamic: bool,
    /// Maximum downward distance snapped to remain grounded when descending slopes/stairs.
    pub snap_to_ground: f32,
    /// Safety margin skin width kept between character shape and obstacles.
    pub skin_width: f32,
    /// Normal nudge bias resolving grazing parallel wall contacts cleanly.
    pub normal_nudge_factor: f32,
    /// 32-bit layer mask tested for ground support and sweeps.
    pub ground_layer_mask: u32,
    /// Applies mass-proportional contact impulses to dynamic bodies pushed by the character.
    pub push_dynamic_bodies: bool,
    /// Virtual character mass used when computing dynamic body push impulses.
    pub push_mass: f32,
    /// Maximum lateral head-nudge distance used to glide past ceiling corners during upward jumps.
    pub corner_correction_distance: f32,
    /// Runtime output: true when supported by a walkable ground contact after the latest move step.
    pub is_grounded: bool,
    /// Runtime output: true when an upward jump collided with a solid non-correctable ceiling.
    pub ceiling_blocked: bool,
    /// Runtime output: elapsed airborne seconds since last grounded state (`0.0` when grounded) for coyote time.
    pub time_since_grounded: f32,
    /// Runtime output: latest walkable ground contact normal (`[0.0, 1.0]` fallback).
    pub ground_normal: [f32; 2],
    /// Runtime output: encoded `Entity::to_bits()` of supporting ground entity, if any.
    pub ground_entity_bits: Option<u64>,
    /// Runtime countdown timer (seconds) during which `PlatformOneWay` contacts stay ignored.
    pub drop_through_timer: f32,
}

impl Default for CharacterController2D {
    fn default() -> Self {
        Self {
            half_height: 0.45,
            radius: 0.3,
            max_slope_climb_deg: 45.0,
            min_slope_slide_deg: 55.0,
            autostep_max_height: 0.25,
            autostep_min_width: 0.2,
            autostep_include_dynamic: false,
            snap_to_ground: 0.2,
            skin_width: 0.02,
            normal_nudge_factor: 1e-4,
            ground_layer_mask: u32::MAX,
            push_dynamic_bodies: true,
            push_mass: 70.0,
            corner_correction_distance: 0.15,
            is_grounded: false,
            ceiling_blocked: false,
            time_since_grounded: 0.0,
            ground_normal: [0.0, 1.0],
            ground_entity_bits: None,
            drop_through_timer: 0.0,
        }
    }
}
