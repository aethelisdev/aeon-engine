// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure snapshot data contracts for the live 2D Physics Debugger and `curr_isometry` wireframes.

use std::collections::BTreeSet;

/// Maximum retained transient debug query rays across frames to cap overlay cost cleanly.
pub const MAX_DEBUG_RAYS_2D: usize = 128;

/// Visualization toggles and selection filters controlling [`crate::extract_debug_snapshot_2d`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Physics2DDebugOptions {
    /// Emits exact `curr_isometry` collider boundary outlines.
    pub show_colliders: bool,
    /// Includes all scene colliders instead of limiting to `selected_entities`.
    pub show_all_colliders: bool,
    /// Draws Rapier world-space broadphase AABB rectangles around colliders.
    pub show_aabbs: bool,
    /// Draws narrowphase contact points, normals, and impulse magnitudes (`normal_impulse`).
    pub show_contacts: bool,
    /// Draws active joint anchor links and live connection segments.
    pub show_joints: bool,
    /// Draws dynamic/kinematic linear velocity arrows.
    pub show_velocities: bool,
    /// Draws rigid body world center-of-mass crosshairs.
    pub show_centers_of_mass: bool,
    /// Draws recently executed spatial query rays/sweeps and impact normals.
    pub show_query_rays: bool,
    /// Colors colliders by body sleep state (`Awake` vs `Sleeping` vs `Fixed` vs `Kinematic`).
    pub color_by_sleep_state: bool,
    /// Packed `Entity::to_bits().get()` identifiers highlighted as selected in the editor.
    pub selected_entities: BTreeSet<u64>,
}

impl Default for Physics2DDebugOptions {
    fn default() -> Self {
        Self {
            show_colliders: true,
            show_all_colliders: false,
            show_aabbs: false,
            show_contacts: false,
            show_joints: true,
            show_velocities: false,
            show_centers_of_mass: false,
            show_query_rays: false,
            color_by_sleep_state: false,
            selected_entities: BTreeSet::new(),
        }
    }
}

/// Solver sleep / simulation activity classification for a 2D rigid body or standalone collider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Physics2DBodySleepState {
    /// Immovable static collider or `RigidBodyType::Fixed`.
    #[default]
    Fixed,
    /// Velocity or position kinematic body.
    Kinematic,
    /// Dynamic rigid body currently active in the solver island.
    Awake,
    /// Dynamic rigid body sleeping cleanly inside the island manager.
    Sleeping,
    /// Collider or body currently suspended (`simulated == false` or `enabled == false`).
    Disabled,
}

/// Materialized Rapier sub-shape primitive positioned at `curr_isometry` in world space.
#[derive(Debug, Clone, PartialEq)]
pub enum Physics2DDebugShape {
    /// Oriented rectangle with half extents `[hx, hy]`.
    Box {
        center: [f32; 2],
        angle_rad: f32,
        half_extents: [f32; 2],
        edge_radius: f32,
    },
    /// Oriented circle centered at `center`.
    Circle { center: [f32; 2], radius: f32 },
    /// Capsule segment spanning world endpoints `[a, b]` with `radius`.
    Capsule {
        a: [f32; 2],
        b: [f32; 2],
        radius: f32,
    },
    /// Single segment `[a, b]`.
    Segment {
        a: [f32; 2],
        b: [f32; 2],
        edge_radius: f32,
    },
    /// Closed convex or concave triangle in world space.
    Polygon {
        vertices: Vec<[f32; 2]>,
        edge_radius: f32,
    },
    /// Open/closed vertex segments (`CompositeGrid::Outlines`, `Polyline`).
    Segments { pairs: Vec<([f32; 2], [f32; 2])> },
}

/// Extracted collider wireframe entry sourced from authoritative Rapier `Collider::position()`.
#[derive(Debug, Clone, PartialEq)]
pub struct Physics2DDebugCollider {
    /// Packed `Entity::to_bits().get()` when known (`0` if orphaned).
    pub entity_bits: u64,
    /// Authoritative body sleep / simulation classification.
    pub sleep_state: Physics2DBodySleepState,
    /// True if collider is a trigger sensor volume.
    pub is_sensor: bool,
    /// True if entity belongs to `options.selected_entities`.
    pub is_selected: bool,
    /// World-space AABB `[min_xy, max_xy]`.
    pub aabb: [[f32; 2]; 2],
    /// Concrete world-space sub-shape primitives matching `curr_isometry`.
    pub shapes: Vec<Physics2DDebugShape>,
}

/// Active narrowphase manifold contact sample emitted by [`crate::extract_debug_snapshot_2d`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics2DDebugContact {
    /// World-space contact witness position.
    pub point: [f32; 2],
    /// Unit contact normal pointing from collider 1 toward collider 2.
    pub normal: [f32; 2],
    /// Solved normal impulse along `normal`.
    pub normal_impulse: f32,
    /// Solved tangential friction impulse perpendicular to `normal`.
    pub tangent_impulse: f32,
    /// True when the contact pair is a sensor overlap (zero solver impulse).
    pub is_sensor: bool,
}

/// Active joint constraint link evaluated from live Rapier `RigidBody::position()` anchors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics2DDebugJoint {
    /// Owning joint entity packed 64-bit ID.
    pub entity_bits: u64,
    /// Authoritative world anchor on body A.
    pub anchor_a_world: [f32; 2],
    /// Authoritative world anchor on body B (or sentinel world target).
    pub anchor_b_world: [f32; 2],
    /// True when the joint has exceeded break limits or was broken.
    pub broken: bool,
    /// True when `entity_bits` is currently selected in the editor.
    pub is_selected: bool,
}

/// Transient debug record for raycasts, linecasts, or sweep casts retained for `ttl_frames`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics2DDebugRay {
    /// Ray or cast start position in world space.
    pub origin: [f32; 2],
    /// Ray end point (`hit_point` if struck, otherwise `origin + dir * max_dist`).
    pub end: [f32; 2],
    /// Optional contact point where the cast hit a collider.
    pub hit_point: Option<[f32; 2]>,
    /// Optional surface normal at `hit_point`.
    pub hit_normal: Option<[f32; 2]>,
    /// Remaining render frames before eviction from `Physics2DWorld::debug_rays`.
    pub ttl_frames: u8,
}

/// Per-body linear velocity and center-of-mass diagnostic entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics2DDebugBodyMetrics {
    /// Owning rigid body entity packed 64-bit ID.
    pub entity_bits: u64,
    /// World center-of-mass position.
    pub world_com: [f32; 2],
    /// World linear velocity vector.
    pub linear_velocity: [f32; 2],
    /// Sleep/body activity state.
    pub sleep_state: Physics2DBodySleepState,
}

/// Aggregate step-timing and island occupancy counters for live 2D debugger readouts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Physics2DDebugStats {
    /// Total active rigid bodies registered in Rapier.
    pub body_count: usize,
    /// Number of awake dynamic bodies.
    pub awake_bodies: usize,
    /// Number of sleeping dynamic bodies.
    pub sleeping_bodies: usize,
    /// Total colliders in `ColliderSet`.
    pub collider_count: usize,
    /// Narrowphase pairs currently touching (`has_any_active_contact()`).
    pub active_contact_pairs: usize,
    /// Active materialized impulse joints.
    pub active_joints: usize,
    /// Duration of the last executed physics step in milliseconds.
    pub last_step_ms: f32,
    /// Cumulative external ECS teleport detections since last reset.
    pub teleport_count: u64,
}

/// Complete live 2D physics debug frame extracted strictly from Rapier `curr_isometry`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Physics2DDebugSnapshot {
    /// Collider wireframes and world AABBs.
    pub colliders: Vec<Physics2DDebugCollider>,
    /// Narrowphase contact points and impulse vectors.
    pub contacts: Vec<Physics2DDebugContact>,
    /// Live joint anchor connections.
    pub joints: Vec<Physics2DDebugJoint>,
    /// Rigid body velocity vectors and center-of-mass markers.
    pub bodies: Vec<Physics2DDebugBodyMetrics>,
    /// Retained recent spatial query rays.
    pub rays: Vec<Physics2DDebugRay>,
    /// Aggregate solver telemetry counters.
    pub stats: Physics2DDebugStats,
}

impl Physics2DDebugSnapshot {
    /// Clears all extracted vectors while keeping backing heap allocations for reuse.
    pub fn clear(&mut self) {
        self.colliders.clear();
        self.contacts.clear();
        self.joints.clear();
        self.bodies.clear();
        self.rays.clear();
        self.stats = Physics2DDebugStats::default();
    }
}
