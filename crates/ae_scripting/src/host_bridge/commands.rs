// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deferred script command enums, read-only world snapshot views, and cross-script property
//! lookup traits.

use super::animator::AnimatorReadLookup;
use crate::symbols::{SymbolId, SymbolInterner};
use ae_ecs::{Entity, World};
use ae_input::InputManager;
use ae_physics::PhysicsWorld;
use ae_plugin_api::ScriptPropertyValue;

/// Read-only property lookup interface enabling cross-script field queries across live VMs
/// and static `ScriptStack` Inspector overrides from parallel worker threads.
pub trait ScriptPropertyLookup: Sync {
    /// Returns the value of property `prop_name` on `entity_bits`, if exposed by any enabled
    /// script attachment or its Inspector overrides.
    fn get_script_property(&self, entity_bits: u64, prop_name: &str)
    -> Option<ScriptPropertyValue>;
}

/// Deferred world, physics, rendering, UI, or audio command emitted by script callbacks.
///
/// Executed strictly in FIFO enqueue order so same-frame commands referencing newly reserved
/// entities from [`Self::SpawnEmpty`] or [`Self::SpawnPrefab`] apply .
#[derive(Debug, Clone, PartialEq)]
pub enum ScriptCommand {
    /// Materializes an empty spatial entity onto a pre-reserved `Entity` handle.
    SpawnEmpty {
        /// Reserved generational entity handle.
        entity: Entity,
    },
    /// Instantiates a binary `.aeprefab` onto a pre-reserved root `Entity` handle.
    SpawnPrefab {
        /// Reserved root entity handle.
        entity: Entity,
        /// Interned VFS path symbol to the `.aeprefab` asset.
        path_sym: SymbolId,
        /// World-space spawn position.
        position: [f32; 3],
        /// Optional normalized initial world rotation quaternion `[x, y, z, w]`.
        rotation: Option<[f32; 4]>,
    },
    /// Despawns `entity` and cleans up its children/components at phase flush.
    Despawn {
        /// Target entity handle.
        entity: Entity,
    },
    /// Overwrites local `Position` and marks `TransformDirty`.
    SetPosition {
        /// Target entity handle.
        entity: Entity,
        /// New `[x, y, z]` coordinates.
        pos: [f32; 3],
    },
    /// Adds `delta` to `Position` (inserting default `Position` if absent) and marks `TransformDirty`.
    Translate {
        /// Target entity handle.
        entity: Entity,
        /// World/local coordinate delta `[dx, dy, dz]`.
        delta: [f32; 3],
    },
    /// Overwrites local quaternion `Rotation` and marks `TransformDirty`.
    SetRotationQuat {
        /// Target entity handle.
        entity: Entity,
        /// Normalized quaternion `[x, y, z, w]`.
        quat: [f32; 4],
    },
    /// Overwrites non-uniform `Scale` and marks `TransformDirty`.
    SetScale {
        /// Target entity handle.
        entity: Entity,
        /// Scale factors `[sx, sy, sz]`.
        scale: [f32; 3],
    },
    /// Parents `child` under `parent` in the scene hierarchy.
    SetParent {
        /// Child entity.
        child: Entity,
        /// New parent entity.
        parent: Entity,
    },
    /// Detaches `child` from any parent entity.
    Unparent {
        /// Child entity.
        child: Entity,
    },
    /// Updates both ECS `Velocity` and dynamic/kinematic Rapier linear velocity if present.
    SetVelocity {
        /// Target entity handle.
        entity: Entity,
        /// Linear velocity `[vx, vy, vz]`.
        vel: [f32; 3],
    },
    /// Accumulates continuous force on a dynamic rigid body.
    AddForce {
        /// Target entity handle.
        entity: Entity,
        /// World force vector `[fx, fy, fz]`.
        force: [f32; 3],
    },
    /// Applies a single-frame impulse to a dynamic rigid body.
    ApplyImpulse {
        /// Target entity handle.
        entity: Entity,
        /// World impulse vector `[ix, iy, iz]`.
        impulse: [f32; 3],
    },
    /// Sets angular velocity (`rad/s`) on a rigid body.
    SetAngularVelocity {
        /// Target entity handle.
        entity: Entity,
        /// Angular velocity `[wx, wy, wz]`.
        ang_vel: [f32; 3],
    },
    /// Moves a `CharacterController` entity using Rapier's collision-sliding sweep.
    MoveCharacter {
        /// Character entity.
        entity: Entity,
        /// Desired frame displacement `[dx, dy, dz]`.
        desired_translation: [f32; 3],
    },
    /// Toggles entity visibility by inserting or removing the `Hidden` marker component.
    SetVisible {
        /// Target entity handle.
        entity: Entity,
        /// `true` visible, `false` hidden.
        visible: bool,
    },
    /// Updates a `Light` component's tint color and HDR intensity.
    SetLightParams {
        /// Target light entity.
        entity: Entity,
        /// Linear RGB tint `[r, g, b]`.
        color: [f32; 3],
        /// Emission intensity `>= 0.0`.
        intensity: f32,
    },
    /// Updates primary scalar fields on a `PbrMaterial` component.
    SetPbrScalarParams {
        /// Target mesh entity.
        entity: Entity,
        /// Linear RGBA albedo factor.
        base_color: [f32; 4],
        /// Metallic factor `[0.0, 1.0]`.
        metallic: f32,
        /// Roughness factor `[0.04, 1.0]`.
        roughness: f32,
        /// Emissive RGB color.
        emissive_color: [f32; 3],
        /// Emissive luminance multiplier `>= 0.0`.
        emissive_intensity: f32,
    },
    /// Adjusts `CameraRig::fov_y` in degrees (clamped to `[10.0, 160.0]`).
    SetCameraFov {
        /// Camera entity.
        entity: Entity,
        /// Vertical field of view in degrees.
        fov_y: f32,
    },
    /// Updates an in-game `UiText::text` string.
    SetUiText {
        /// HUD text entity.
        entity: Entity,
        /// Replacement label text.
        text: String,
    },
    /// Updates an in-game `UiProgressBar::value` scalar.
    SetUiProgress {
        /// HUD progress bar entity.
        entity: Entity,
        /// Target value.
        value: f32,
    },
    /// Plays an audio asset clip via the platform audio host.
    PlayAudio {
        /// Interned VFS clip path symbol.
        clip_sym: SymbolId,
        /// Linear gain clamped `[0.0, 4.0]`.
        volume: f32,
        /// Playback speed pitch clamped `[0.1, 4.0]`.
        pitch: f32,
    },
    /// Sends an `ae_core::events::NamedEvent` onto `DynamicEventBus`.
    EmitNamedEvent {
        /// Interned event name symbol.
        event_sym: SymbolId,
        /// Scalar payload forwarded in `NamedEvent::payload_f32`.
        payload_f32: f32,
    },
    /// Requests OS cursor lock/unlock state update on the active window host.
    SetCursorLocked(bool),
    /// Queues boolean animator parameter write.
    AnimSetBool {
        /// Target animator entity.
        entity: Entity,
        /// Interned parameter symbol.
        param_sym: SymbolId,
        /// Boolean value.
        value: bool,
    },
    /// Queues integer animator parameter write.
    AnimSetInt {
        /// Target animator entity.
        entity: Entity,
        /// Interned parameter symbol.
        param_sym: SymbolId,
        /// Integer value.
        value: i32,
    },
    /// Queues float animator parameter target write.
    AnimSetFloat {
        /// Target animator entity.
        entity: Entity,
        /// Interned parameter symbol.
        param_sym: SymbolId,
        /// Scalar value.
        value: f32,
    },
    /// Arms an animator trigger parameter.
    AnimSetTrigger {
        /// Target animator entity.
        entity: Entity,
        /// Interned trigger parameter symbol.
        param_sym: SymbolId,
    },
    /// Disarms an animator trigger parameter.
    AnimResetTrigger {
        /// Target animator entity.
        entity: Entity,
        /// Interned trigger parameter symbol.
        param_sym: SymbolId,
    },
    /// Starts or queues playback of a compiled animation montage.
    MontagePlay {
        /// Target animator entity.
        entity: Entity,
        /// Interned montage identifier/name symbol.
        montage_sym: SymbolId,
        /// Optional starting section symbol (`SymbolId::INVALID` for start).
        section_sym: SymbolId,
        /// Playback speed multiplier.
        play_rate: f32,
    },
    /// Jumps an active montage directly to `section_sym`.
    MontageJumpToSection {
        /// Target animator entity.
        entity: Entity,
        /// Interned montage identifier/name symbol.
        montage_sym: SymbolId,
        /// Destination section symbol.
        section_sym: SymbolId,
    },
    /// Redirects the next section following `from_sym`.
    MontageSetNextSection {
        /// Target animator entity.
        entity: Entity,
        /// Interned montage identifier/name symbol.
        montage_sym: SymbolId,
        /// Current section symbol.
        from_sym: SymbolId,
        /// Next section symbol (`SymbolId::INVALID` clears override).
        next_sym: SymbolId,
    },
    /// Stops an active montage cleanly.
    MontageStop {
        /// Target animator entity.
        entity: Entity,
        /// Interned montage identifier/name symbol.
        montage_sym: SymbolId,
        /// Optional blend-out duration override.
        blend_out: Option<f32>,
    },
    /// Registers or updates a world-space `MotionWarping` target on `entity`.
    AnimSetWarpTarget {
        /// Target animator entity.
        entity: Entity,
        /// Interned warp target symbol.
        target_sym: SymbolId,
        /// World-space translation target `[x, y, z]`.
        position: [f32; 3],
        /// Optional world-space quaternion target `[x, y, z, w]`.
        rotation: Option<[f32; 4]>,
    },
    /// Clears a named `MotionWarping` target on `entity`.
    AnimClearWarpTarget {
        /// Target animator entity.
        entity: Entity,
        /// Interned warp target symbol.
        target_sym: SymbolId,
    },
}

/// Optional per-wave cache for [`ae_plugin_api::PlayerTag`] entity resolution so parallel
/// scripts calling `find_player()` run in `O(1)` without rescanning ECS archetypes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlayerLookupCache {
    /// No cached scan was performed for the active wave; query live world archetypes directly.
    #[default]
    Uncached,
    /// Scanned the live world for the active wave and found zero [`ae_plugin_api::PlayerTag`] entities.
    Missing,
    /// Scanned the live world for the active wave and cached the deterministic player bits.
    Entity(u64),
}

impl PlayerLookupCache {
    /// Scans `world` once and captures an immutable per-wave player cache.
    #[must_use]
    pub fn from_world(world: &World) -> Self {
        match world
            .query::<(Entity, &ae_plugin_api::PlayerTag)>()
            .iter()
            .map(|(ent, _)| ent.to_bits().get())
            .min()
        {
            Some(bits) => Self::Entity(bits),
            None => Self::Missing,
        }
    }
}

/// Immutable world/physics/input/symbol snapshot view passed inside [`crate::ScriptHostContext`].
///
/// Fully `Sync` so `std::thread::scope` worker threads read engine state without locks.
pub struct ScriptReadView<'a> {
    /// Read-only ECS world storage.
    pub world: &'a World,
    /// Optional Rapier3D physics world for raycasts and sphere overlaps.
    pub physics: Option<&'a PhysicsWorld>,
    /// Optional unified keyboard/mouse/action input manager.
    pub input: Option<&'a InputManager>,
    /// Thread-safe lookup bridge for cross-script property inspection.
    pub properties: &'a (dyn ScriptPropertyLookup + Sync),
    /// Optional shared immutable snapshot of host-interned symbols for parallel worker reads.
    pub global_symbols: Option<&'a SymbolInterner>,
    /// Optional lock-free animator state/curve/parameter cache for parallel queries.
    pub animator_lookup: Option<&'a (dyn AnimatorReadLookup + Sync)>,
    /// Optional precomputed per-wave `PlayerTag` resolution cache.
    pub player_cache: PlayerLookupCache,
    /// Current step duration (`dt` or `fixed_dt`) in seconds.
    pub delta_time: f32,
    /// Latest fixed-timestep duration (`fixed_dt`) in seconds.
    pub fixed_delta_time: f32,
    /// Accumulated session Play time in seconds.
    pub total_time: f32,
    /// Monotonic variable simulation frame counter.
    pub frame_count: u64,
    /// Owning entity bits for the currently executing script callback.
    pub self_entity_bits: u64,
    /// Owning attachment identifier for the currently executing script callback.
    pub self_attachment_id: u64,
}