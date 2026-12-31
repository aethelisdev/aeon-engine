// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared scene lifecycle types, lossless `i64`-safe identifiers, persistence policies,
//! runtime scene ownership markers, and active-scene environment snapshots.

use crate::identity::EntityGuid;
use serde::{Deserialize, Serialize};

/// Largest identifier representable losslessly as a positive signed `i64` across Rhai and WASM.
///
/// Both [`SceneHandle`] and [`SceneOpId`] are allocated strictly monotonically within
/// `1..=MAX_SAFE_I64_SCENE_ID` (never hashed) so sign bits never flip across scripting ABIs.
pub const MAX_SAFE_I64_SCENE_ID: u64 = i64::MAX as u64;

#[inline]
fn next_checked_i64_id(next: &mut u64) -> Option<u64> {
    if *next == 0 || *next > MAX_SAFE_I64_SCENE_ID {
        return None;
    }
    let allocated = *next;
    *next = next.checked_add(1).unwrap_or(MAX_SAFE_I64_SCENE_ID + 1);
    Some(allocated)
}

#[inline]
const fn to_i64_lossless_raw(raw: u64) -> Option<i64> {
    if raw <= MAX_SAFE_I64_SCENE_ID {
        Some(raw as i64)
    } else {
        None
    }
}

#[inline]
const fn from_i64_lossless_raw(raw: i64) -> Option<u64> {
    if raw >= 0 { Some(raw as u64) } else { None }
}

/// Stable runtime handle identifying a loaded scene instance (`1..=i64::MAX`).
#[repr(transparent)]
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct SceneHandle(pub u64);

impl SceneHandle {
    /// Sentinel value denoting an unassigned or invalid scene handle.
    pub const INVALID: Self = Self(0);

    /// Reserved handle owning entities preserved via [`PersistAcrossScenes`].
    pub const PERSISTENT: Self = Self(1);

    /// First dynamically allocated scene handle reserved for loaded worlds.
    pub const FIRST_DYNAMIC: u64 = 2;

    /// Returns `true` when this handle is non-zero and strictly within `1..=i64::MAX`.
    #[inline]
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.0 != 0 && self.0 <= MAX_SAFE_I64_SCENE_ID
    }

    /// Returns `true` when this handle equals [`Self::PERSISTENT`].
    #[inline]
    #[must_use]
    pub const fn is_persistent(self) -> bool {
        self.0 == Self::PERSISTENT.0
    }

    /// Converts this handle into a non-negative `i64` for Rhai/WASM ABIs without loss.
    #[inline]
    #[must_use]
    pub const fn to_i64_lossless(self) -> Option<i64> {
        to_i64_lossless_raw(self.0)
    }

    /// Converts a non-negative `i64` from Rhai/WASM ABIs back into a [`SceneHandle`].
    ///
    /// Returns `Some(Self::INVALID)` for `0` so ABI roundtrips remain lossless; callers requiring
    /// an active scene handle must verify [`Self::is_valid`].
    #[inline]
    #[must_use]
    pub const fn from_i64_lossless(raw: i64) -> Option<Self> {
        match from_i64_lossless_raw(raw) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// Wraps a raw `u64` only if it fits within `0..=i64::MAX` (never setting the sign bit).
    #[inline]
    #[must_use]
    pub const fn from_u64_checked(raw: u64) -> Option<Self> {
        if raw <= MAX_SAFE_I64_SCENE_ID {
            Some(Self(raw))
        } else {
            None
        }
    }
}

/// Monotonic operation identifier tracking async scene preload, activation, or unload jobs
/// strictly within `1..=i64::MAX` for lossless Rhai and WASM ABI transport.
#[repr(transparent)]
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
pub struct SceneOpId(pub u64);

impl SceneOpId {
    /// Sentinel value denoting an unassigned or rejected operation.
    pub const INVALID: Self = Self(0);

    /// Returns `true` when this identifier is non-zero and strictly within `1..=i64::MAX`.
    #[inline]
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.0 != 0 && self.0 <= MAX_SAFE_I64_SCENE_ID
    }

    /// Converts this operation identifier into a non-negative `i64` without loss.
    #[inline]
    #[must_use]
    pub const fn to_i64_lossless(self) -> Option<i64> {
        to_i64_lossless_raw(self.0)
    }

    /// Converts a non-negative `i64` from Rhai/WASM ABIs back into a [`SceneOpId`].
    ///
    /// Returns `Some(Self::INVALID)` for `0` so ABI roundtrips remain lossless; callers requiring
    /// an active operation identifier must verify [`Self::is_valid`].
    #[inline]
    #[must_use]
    pub const fn from_i64_lossless(raw: i64) -> Option<Self> {
        match from_i64_lossless_raw(raw) {
            Some(v) => Some(Self(v)),
            None => None,
        }
    }

    /// Wraps a raw `u64` only if it fits within `0..=i64::MAX` (never setting the sign bit).
    #[inline]
    #[must_use]
    pub const fn from_u64_checked(raw: u64) -> Option<Self> {
        if raw <= MAX_SAFE_I64_SCENE_ID {
            Some(Self(raw))
        } else {
            None
        }
    }
}

/// Single-source monotonic allocator guaranteeing lossless `1..=i64::MAX` scene and operation IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SceneIdAllocator {
    next_handle: u64,
    next_op_id: u64,
}

impl Default for SceneIdAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl SceneIdAllocator {
    /// Creates an allocator starting dynamic scene handles at [`SceneHandle::FIRST_DYNAMIC`]
    /// and operation IDs at `1`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            next_handle: SceneHandle::FIRST_DYNAMIC,
            next_op_id: 1,
        }
    }

    /// Allocates the next dynamic [`SceneHandle`], returning `None` if `i64::MAX` is exhausted.
    pub fn allocate_scene_handle(&mut self) -> Option<SceneHandle> {
        next_checked_i64_id(&mut self.next_handle).map(SceneHandle)
    }

    /// Allocates the next [`SceneOpId`], returning `None` if `i64::MAX` is exhausted.
    pub fn allocate_op_id(&mut self) -> Option<SceneOpId> {
        next_checked_i64_id(&mut self.next_op_id).map(SceneOpId)
    }

    /// Returns the next candidate raw operation ID (`1..=MAX_SAFE_I64_SCENE_ID + 1`).
    #[must_use]
    pub const fn next_op_id(&self) -> u64 {
        self.next_op_id
    }

    /// Monotonically advances the internal operation ID floor to at least `min_next`
    /// (clamped at `MAX_SAFE_I64_SCENE_ID + 1`) so host- and script-allocated IDs never collide.
    pub fn raise_op_id_floor(&mut self, min_next: u64) {
        let clamped = min_next.min(MAX_SAFE_I64_SCENE_ID + 1);
        if self.next_op_id < clamped {
            self.next_op_id = clamped;
        }
    }
}

/// Mode controlling whether loading a scene replaces existing non-persistent scenes or stacks them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SceneLoadMode {
    /// Unloads all non-persistent loaded scenes before activating the new target scene.
    #[default]
    Single,
    /// Loads the target scene alongside currently loaded scenes without unloading them.
    Additive,
}

/// Deduplication policy governing [`PersistAcrossScenes`] entities when a scene is reloaded.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PersistPolicy {
    /// Skips spawning an incoming duplicate entity and its subtree when another live persistent
    /// entity already shares the same source [`EntityGuid`] (singleton protection).
    #[default]
    UniqueBySourceGuid,
    /// Allows spawning multiple persistent copies by deterministically remapping colliding GUIDs.
    AllowDuplicateRemap,
}

/// Component marking an entity subtree to survive `Single` scene transitions and scene unloads.
///
/// `source_guid` is strictly runtime-only (`#[serde(skip)]`) so editor duplication (`Ctrl+D`)
/// never copies an existing singleton identity across distinct entities. It is populated
/// automatically with the entity's own [`EntityGuid`] on first spawn or when marked persistent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PersistAcrossScenes {
    /// Deduplication policy applied when the originating scene is reloaded later.
    pub policy: PersistPolicy,
    /// Runtime-only original entity GUID captured on first spawn or persistence opt-in.
    #[serde(skip)]
    pub source_guid: Option<EntityGuid>,
}

impl PersistAcrossScenes {
    /// Creates a [`PersistAcrossScenes`] marker with explicit deduplication `policy`.
    #[must_use]
    pub const fn new(policy: PersistPolicy) -> Self {
        Self {
            policy,
            source_guid: None,
        }
    }

    /// Creates a singleton-protected marker using [`PersistPolicy::UniqueBySourceGuid`].
    #[must_use]
    pub const fn unique() -> Self {
        Self::new(PersistPolicy::UniqueBySourceGuid)
    }

    /// Creates a duplicate-permitting marker using [`PersistPolicy::AllowDuplicateRemap`].
    #[must_use]
    pub const fn allow_duplicate() -> Self {
        Self::new(PersistPolicy::AllowDuplicateRemap)
    }

    /// Returns the recorded source GUID, falling back to `entity_guid` when not yet initialized.
    #[inline]
    #[must_use]
    pub fn effective_source_guid(self, entity_guid: EntityGuid) -> EntityGuid {
        self.source_guid.unwrap_or(entity_guid)
    }

    /// Records `entity_guid` as `source_guid` only if unset and non-nil.
    pub fn ensure_source_guid(&mut self, entity_guid: EntityGuid) {
        if self.source_guid.is_none() && !entity_guid.is_nil() {
            self.source_guid = Some(entity_guid);
        }
    }

    /// Preserves the live entity's runtime-only `source_guid` across deserialized component
    /// updates (e.g. Inspector `PersistPolicy` edits or Undo/Redo) where `#[serde(skip)]` omits it.
    pub fn preserve_source_guid_on_apply(prev: Option<&Self>, next: &mut Self) {
        if next.source_guid.is_none()
            && let Some(existing) = prev
        {
            next.source_guid = existing.source_guid;
        }
    }
}

/// Runtime-only single-source-of-truth component tagging which scene owns an entity.
///
/// Deliberately omitted from `ComponentRegistry` so it is never serialized into `.aeworld` files;
/// assigned dynamically during scoped spawning and runtime entity moves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct SceneMembership {
    /// Authoritative owning scene handle (`SceneHandle::PERSISTENT` for persistent subtrees).
    pub scene: SceneHandle,
}

impl SceneMembership {
    /// Constructs a membership tag bound to `scene`.
    #[inline]
    #[must_use]
    pub const fn new(scene: SceneHandle) -> Self {
        Self { scene }
    }
}

/// Global atmosphere, lighting, post-processing, and gravity snapshot owned by each loaded scene.
///
/// Applied to `RenderHost` and physics worlds whenever the active scene changes (`Single`,
/// `SetActiveScene`, or active-scene `Unload` promotion).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SceneEnvironmentSettings {
    /// Linear RGB ambient fill color.
    pub ambient_color: [f32; 3],
    /// Ambient light intensity multiplier.
    pub ambient_intensity: f32,
    /// Normalized world-space direction vector pointing **towards** the sun (matching
    /// `ae_light::atmosphere::sun_direction_from_angles`; positive `y` = daytime above horizon).
    pub sun_direction: [f32; 3],
    /// Linear RGB directional sun color.
    pub sun_color: [f32; 3],
    /// Directional sun intensity multiplier.
    pub sun_intensity: f32,
    /// Optional VFS-relative skybox / environment map path.
    pub skybox_path: Option<String>,
    /// Image-based lighting intensity multiplier.
    pub ibl_intensity: f32,
    /// Whether atmospheric fog is enabled for 3D rendering.
    pub fog_enabled: bool,
    /// Linear RGB atmospheric fog tint.
    pub fog_color: [f32; 3],
    /// Exponential fog density coefficient.
    pub fog_density: f32,
    /// Linear fog start distance in world units.
    pub fog_start: f32,
    /// Linear fog end distance in world units.
    pub fog_end: f32,
    /// Camera tonemapping exposure scale.
    pub exposure: f32,
    /// Whether HDR bloom post-processing is enabled.
    pub bloom_enabled: bool,
    /// Bloom intensity scale when enabled.
    pub bloom_intensity: f32,
    /// 2D physics gravity vector in world units per second squared.
    pub gravity_2d: [f32; 2],
    /// 3D physics gravity vector in world units per second squared.
    pub gravity_3d: [f32; 3],
}

impl Default for SceneEnvironmentSettings {
    fn default() -> Self {
        Self {
            ambient_color: [1.0, 1.0, 1.0],
            ambient_intensity: 0.25,
            // Unit-length direction pointing towards the daytime sun (+Y above horizon).
            sun_direction: [0.349_128_27, 0.847_882_9, 0.399_003_74],
            sun_color: [1.0, 0.98, 0.94],
            sun_intensity: 3.0,
            skybox_path: None,
            ibl_intensity: 1.0,
            fog_enabled: false,
            fog_color: [0.65, 0.72, 0.82],
            fog_density: 0.01,
            fog_start: 25.0,
            fog_end: 250.0,
            exposure: 1.0,
            bloom_enabled: true,
            bloom_intensity: 0.25,
            gravity_2d: [0.0, -9.81],
            gravity_3d: [0.0, -9.81, 0.0],
        }
    }
}

fn sanitize_rgb(c: [f32; 3], fallback: [f32; 3]) -> [f32; 3] {
    [
        if c[0].is_finite() {
            c[0].max(0.0)
        } else {
            fallback[0]
        },
        if c[1].is_finite() {
            c[1].max(0.0)
        } else {
            fallback[1]
        },
        if c[2].is_finite() {
            c[2].max(0.0)
        } else {
            fallback[2]
        },
    ]
}

fn sanitize_vec_finite<const N: usize>(v: [f32; N], fallback: [f32; N]) -> [f32; N] {
    let mut out = fallback;
    let mut i = 0;
    while i < N {
        if v[i].is_finite() {
            out[i] = v[i];
        }
        i += 1;
    }
    out
}

fn sanitize_non_negative(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v.max(0.0) } else { fallback }
}

impl SceneEnvironmentSettings {
    /// Returns a sanitized copy with unit-length `sun_direction`, finite non-negative lighting
    /// and fog parameters, ordered `fog_end >= fog_start`, positive `exposure`, and control-free
    /// non-empty `skybox_path`.
    #[must_use]
    pub fn sanitized(&self) -> Self {
        let def = Self::default();
        let raw_dir = sanitize_vec_finite(self.sun_direction, def.sun_direction);
        let len_sq = raw_dir[0] * raw_dir[0] + raw_dir[1] * raw_dir[1] + raw_dir[2] * raw_dir[2];
        let sun_direction = if len_sq > 1e-8 {
            let inv = len_sq.sqrt().recip();
            [raw_dir[0] * inv, raw_dir[1] * inv, raw_dir[2] * inv]
        } else {
            def.sun_direction
        };
        let fog_start = sanitize_non_negative(self.fog_start, def.fog_start);
        let fog_end = sanitize_non_negative(self.fog_end, def.fog_end).max(fog_start);
        let exposure = if self.exposure.is_finite() && self.exposure > 0.0 {
            self.exposure
        } else {
            def.exposure
        };
        let skybox_path = self.skybox_path.as_deref().and_then(|raw| {
            let t = raw.trim();
            (!t.is_empty() && !t.chars().any(char::is_control)).then(|| t.to_string())
        });
        Self {
            ambient_color: sanitize_rgb(self.ambient_color, def.ambient_color),
            ambient_intensity: sanitize_non_negative(self.ambient_intensity, def.ambient_intensity),
            sun_direction,
            sun_color: sanitize_rgb(self.sun_color, def.sun_color),
            sun_intensity: sanitize_non_negative(self.sun_intensity, def.sun_intensity),
            skybox_path,
            ibl_intensity: sanitize_non_negative(self.ibl_intensity, def.ibl_intensity),
            fog_enabled: self.fog_enabled,
            fog_color: sanitize_rgb(self.fog_color, def.fog_color),
            fog_density: sanitize_non_negative(self.fog_density, def.fog_density),
            fog_start,
            fog_end,
            exposure,
            bloom_enabled: self.bloom_enabled,
            bloom_intensity: sanitize_non_negative(self.bloom_intensity, def.bloom_intensity),
            gravity_2d: sanitize_vec_finite(self.gravity_2d, def.gravity_2d),
            gravity_3d: sanitize_vec_finite(self.gravity_3d, def.gravity_3d),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::engine_component_registry;
    use ae_ecs::World;

    #[test]
    fn test_scene_ids_lossless_i64_and_exhaustion_bounds() {
        let mut alloc = SceneIdAllocator::new();
        let h1 = alloc.allocate_scene_handle().expect("first dynamic handle");
        let h2 = alloc
            .allocate_scene_handle()
            .expect("second dynamic handle");
        assert_eq!(h1.0, SceneHandle::FIRST_DYNAMIC);
        assert_eq!(h2.0, SceneHandle::FIRST_DYNAMIC + 1);
        assert!(h1.is_valid());
        assert!(!SceneHandle::INVALID.is_valid());
        assert!(SceneHandle::PERSISTENT.is_persistent());
        assert_eq!(
            SceneHandle::from_i64_lossless(h1.to_i64_lossless().expect("i64")),
            Some(h1)
        );
        assert_eq!(SceneHandle::from_i64_lossless(-1), None);
        assert_eq!(
            SceneHandle::from_u64_checked(MAX_SAFE_I64_SCENE_ID + 1),
            None
        );

        let op1 = alloc.allocate_op_id().expect("first op");
        assert_eq!(op1.0, 1);
        assert!(op1.is_valid());
        assert!(!SceneOpId::INVALID.is_valid());
        assert_eq!(SceneOpId::from_i64_lossless(-42), None);
        assert_eq!(SceneOpId::from_u64_checked(u64::MAX), None);

        let mut near_max = SceneIdAllocator {
            next_handle: MAX_SAFE_I64_SCENE_ID,
            next_op_id: MAX_SAFE_I64_SCENE_ID,
        };
        let last_h = near_max.allocate_scene_handle().expect("max handle");
        assert_eq!(last_h.to_i64_lossless(), Some(i64::MAX));
        assert_eq!(near_max.allocate_scene_handle(), None);

        let last_op = near_max.allocate_op_id().expect("max op");
        assert_eq!(last_op.to_i64_lossless(), Some(i64::MAX));
        assert_eq!(near_max.allocate_op_id(), None);
    }

    #[test]
    fn test_persist_across_scenes_skips_source_guid_on_serde_and_registry_isolation() {
        let mut marker = PersistAcrossScenes::unique();
        marker.ensure_source_guid(EntityGuid::NIL);
        assert_eq!(marker.source_guid, None);

        let first = EntityGuid::from_raw(0x1111_2222);
        let second = EntityGuid::from_raw(0x3333_4444);
        marker.ensure_source_guid(first);
        marker.ensure_source_guid(second);
        assert_eq!(marker.source_guid, Some(first));
        assert_eq!(marker.effective_source_guid(second), first);

        let json_bytes = serde_json::to_vec(&marker).expect("serialize json");
        let from_json: PersistAcrossScenes =
            serde_json::from_slice(&json_bytes).expect("deserialize json");
        assert_eq!(from_json.policy, PersistPolicy::UniqueBySourceGuid);
        assert_eq!(from_json.source_guid, None);

        let bin_bytes = postcard::to_stdvec(&PersistAcrossScenes {
            policy: PersistPolicy::AllowDuplicateRemap,
            source_guid: Some(first),
        })
        .expect("serialize postcard");
        let from_bin: PersistAcrossScenes =
            postcard::from_bytes(&bin_bytes).expect("deserialize postcard");
        assert_eq!(from_bin.policy, PersistPolicy::AllowDuplicateRemap);
        assert_eq!(from_bin.source_guid, None);

        let registry = engine_component_registry();
        assert!(
            registry.get_by_name("SceneMembership").is_none(),
            "SceneMembership must remain runtime-only and excluded from serialization registry"
        );
        let handler = registry
            .get_by_name("PersistAcrossScenes")
            .expect("PersistAcrossScenes must be registered");
        let mut world = World::new();
        let ent = world.spawn((marker,));
        let captured = handler.capture(&world, ent).expect("capture");
        let dst = world.spawn(());
        handler
            .apply_versioned(&mut world, dst, handler.schema_version(), &captured)
            .expect("apply");
        let restored = world
            .get_copied::<PersistAcrossScenes>(dst)
            .expect("restored");
        assert_eq!(restored.policy, PersistPolicy::UniqueBySourceGuid);
        assert_eq!(restored.source_guid, None);
    }

    #[test]
    fn test_scene_environment_default_is_unit_length_and_sanitizes_malformed_inputs() {
        let def = SceneEnvironmentSettings::default();
        let d = def.sun_direction;
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        assert!((len - 1.0).abs() < 1e-6, "expected unit length, got {len}");

        let dirty = SceneEnvironmentSettings {
            ambient_color: [-1.0, f32::NAN, f32::INFINITY],
            ambient_intensity: -2.0,
            sun_direction: [0.0, 0.0, 0.0],
            sun_color: [f32::NAN, 1.0, 2.0],
            sun_intensity: f32::INFINITY,
            skybox_path: Some("sky\0.hdr".to_string()),
            ibl_intensity: -0.5,
            fog_enabled: true,
            fog_color: [-0.2, 0.5, 0.8],
            fog_density: -1.0,
            fog_start: 50.0,
            fog_end: 10.0,
            exposure: 0.0,
            bloom_enabled: true,
            bloom_intensity: f32::NAN,
            gravity_2d: [f32::NAN, -12.0],
            gravity_3d: [1.0, f32::INFINITY, -2.0],
        };
        let clean = dirty.sanitized();
        assert_eq!(clean.ambient_color, [0.0, 1.0, 1.0]);
        assert_eq!(clean.ambient_intensity, 0.0);
        assert_eq!(clean.sun_direction, def.sun_direction);
        assert_eq!(clean.sun_color, [1.0, 1.0, 2.0]);
        assert_eq!(clean.sun_intensity, def.sun_intensity);
        assert_eq!(clean.skybox_path, None);
        assert_eq!(clean.ibl_intensity, 0.0);
        assert_eq!(clean.fog_color, [0.0, 0.5, 0.8]);
        assert_eq!(clean.fog_density, 0.0);
        assert_eq!(clean.fog_start, 50.0);
        assert_eq!(clean.fog_end, 50.0);
        assert_eq!(clean.exposure, def.exposure);
        assert_eq!(clean.bloom_intensity, def.bloom_intensity);
        assert_eq!(clean.gravity_2d, [0.0, -12.0]);
        assert_eq!(clean.gravity_3d, [1.0, -9.81, -2.0]);
    }
}
