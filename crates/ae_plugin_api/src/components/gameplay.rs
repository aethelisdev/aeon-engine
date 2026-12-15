// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Gameplay mechanics, combat actors, interactive triggers, and entity tags.

use serde::{Deserialize, Serialize};

/// Zero-cost marker tag identifying the player-controlled entity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerTag;

/// Human-readable display name for an entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Name(pub String);

impl Default for Name {
    fn default() -> Self {
        Self("Entity".to_string())
    }
}

/// Continuous rotational behavior component for rotating entities around a 3D axis.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Rotator {
    /// Angular rotation speed in radians per second.
    pub speed: f32,
    /// 3D rotational unit axis (e.g. `[0.0, 1.0, 0.0]` for Y-axis rotation).
    pub axis: [f32; 3],
}

impl Rotator {
    /// Creates a new `Rotator` with the specified rotation speed and axis.
    pub fn new(speed: f32, axis: [f32; 3]) -> Self {
        Self { speed, axis }
    }
}

impl Default for Rotator {
    fn default() -> Self {
        Self {
            speed: 1.5,
            axis: [0.0, 1.0, 0.0],
        }
    }
}

/// Waypoint interpolation behavior component for moving entities back and forth between two points.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MovingPlatform {
    /// Linear movement speed in units per second.
    pub speed: f32,
    /// Initial starting or rest position.
    pub original_position: [f32; 3],
    /// Target waypoint position for the entity to move toward.
    pub target_position: [f32; 3],
    /// Direction flag for ping-pong movement (`true` moving to target, `false` returning).
    pub ping_pong_forward: bool,
}

impl MovingPlatform {
    /// Creates a new `MovingPlatform` between two 3D positions.
    pub fn new(speed: f32, original_position: [f32; 3], target_position: [f32; 3]) -> Self {
        Self {
            speed,
            original_position,
            target_position,
            ping_pong_forward: true,
        }
    }
}

impl Default for MovingPlatform {
    fn default() -> Self {
        Self {
            speed: 2.5,
            original_position: [0.0, 0.0, 0.0],
            target_position: [0.0, 5.0, 0.0],
            ping_pong_forward: true,
        }
    }
}

/// Proximity sensor and mechanism behavior component for reactive trigger areas, doors, and elevators.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TriggerZone {
    /// Flag indicating whether the trigger zone is currently activated by an overlapping actor.
    pub is_triggered: bool,
    /// Movement speed for attached mechanism transitions (e.g. door opening/closing).
    pub speed: f32,
    /// Primary motion axis vector for the activated mechanism.
    pub axis: [f32; 3],
    /// Target position when fully triggered.
    pub target_position: [f32; 3],
    /// Original rest position when un-triggered.
    pub original_position: [f32; 3],
    /// Direction flag for mechanism movement.
    pub ping_pong_forward: bool,
}

impl TriggerZone {
    /// Creates a default `TriggerZone` for proximity detection and mechanism activation.
    pub fn new() -> Self {
        Self {
            is_triggered: false,
            speed: 3.0,
            axis: [0.0, 1.0, 0.0],
            target_position: [0.0, 4.0, 0.0],
            original_position: [0.0, 0.0, 0.0],
            ping_pong_forward: true,
        }
    }
}

impl Default for TriggerZone {
    fn default() -> Self {
        Self::new()
    }
}

/// Destructible combat target behavior component managing health, damage reaction, and hit flash effects.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DestructibleTarget {
    /// Current health points of the target entity.
    pub health: f32,
    /// Maximum health points capacity of the target entity.
    pub max_health: f32,
    /// Remaining duration in seconds for the visual damage hit-flash tint.
    pub hit_flash_timer: f32,
    /// Original RGBA color of the target entity restored after hit-flash decay.
    pub original_color: [f32; 4],
}

impl DestructibleTarget {
    /// Creates a new `DestructibleTarget` with the specified maximum health pool.
    pub fn new(max_health: f32) -> Self {
        Self {
            health: max_health,
            max_health,
            hit_flash_timer: 0.0,
            original_color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

impl Default for DestructibleTarget {
    fn default() -> Self {
        Self::new(100.0)
    }
}

const fn default_origin_offset() -> [f32; 3] {
    [0.0, 1.5, 0.0]
}

const fn default_max_range() -> f32 {
    100.0
}

const fn default_damage() -> f32 {
    25.0
}

const fn default_impulse() -> f32 {
    17.5
}

const fn default_use_camera_aim() -> bool {
    true
}

const fn default_spawn_projectile() -> bool {
    true
}

const fn default_projectile_radius() -> f32 {
    0.2
}

const fn default_projectile_color() -> [f32; 4] {
    [1.0, 0.85, 0.15, 1.0]
}

const fn default_projectile_lifetime() -> f32 {
    1.5
}

/// Configurable character combat/interaction component supporting hitscan raycasts, physical
/// impulses, and optional spawned projectiles.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CharacterAction {
    /// Projectile ejection speed in world units per second.
    pub speed: f32,
    /// Local or world fire direction axis used when `use_camera_aim` is `false`.
    pub axis: [f32; 3],
    /// Cooldown period between consecutive actions in seconds.
    pub cooldown: f32,
    /// Remaining cooldown accumulator in seconds.
    pub timer: f32,
    /// Local origin offset from entity position where raycasts/projectiles originate.
    #[serde(default = "default_origin_offset")]
    pub origin_offset: [f32; 3],
    /// Maximum raycast range in world units (`0.0` disables hitscan raycast).
    #[serde(default = "default_max_range")]
    pub max_range: f32,
    /// Damage payload emitted in `RaycastHitEvent`.
    #[serde(default = "default_damage")]
    pub damage: f32,
    /// Linear impulse magnitude applied to dynamic hit targets.
    #[serde(default = "default_impulse")]
    pub impulse: f32,
    /// Fires along active camera forward when `true`, or along entity-rotated `axis` when `false`.
    #[serde(default = "default_use_camera_aim")]
    pub use_camera_aim: bool,
    /// Spawns a visual sensor projectile entity when `true`, or acts as pure hitscan/melee when `false`.
    #[serde(default = "default_spawn_projectile")]
    pub spawn_projectile: bool,
    /// Radius of the spawned projectile sphere and collider.
    #[serde(default = "default_projectile_radius")]
    pub projectile_radius: f32,
    /// RGBA tint applied to spawned projectiles.
    #[serde(default = "default_projectile_color")]
    pub projectile_color: [f32; 4],
    /// Maximum flight lifetime in seconds when the raycast misses.
    #[serde(default = "default_projectile_lifetime")]
    pub projectile_lifetime: f32,
    /// Gravity multiplier applied to spawned projectiles (`0.0` for straight trajectories).
    #[serde(default)]
    pub projectile_gravity_scale: f32,
}

impl CharacterAction {
    /// Creates a new `CharacterAction` component with default configurable weapon parameters.
    pub fn new() -> Self {
        Self {
            speed: 50.0,
            axis: [0.0, 0.0, -1.0],
            cooldown: 0.2,
            timer: 0.0,
            origin_offset: default_origin_offset(),
            max_range: default_max_range(),
            damage: default_damage(),
            impulse: default_impulse(),
            use_camera_aim: true,
            spawn_projectile: true,
            projectile_radius: default_projectile_radius(),
            projectile_color: default_projectile_color(),
            projectile_lifetime: default_projectile_lifetime(),
            projectile_gravity_scale: 0.0,
        }
    }
}

impl Default for CharacterAction {
    fn default() -> Self {
        Self::new()
    }
}

/// Ephemeral projectile marker component that despawns an entity after its lifetime expires.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EphemeralProjectile {
    /// Remaining lifetime in seconds before automatic entity destruction.
    pub lifetime_remaining: f32,
}

impl EphemeralProjectile {
    /// Creates a new `EphemeralProjectile` with the specified lifetime in seconds.
    pub fn new(lifetime_remaining: f32) -> Self {
        Self { lifetime_remaining }
    }
}

impl Default for EphemeralProjectile {
    fn default() -> Self {
        Self::new(0.7)
    }
}
