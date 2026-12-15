// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe `#![no_std]` wrappers for zero-ABI `FrameContext`, ECS transforms, hierarchy reparenting,
//! batched transform exchange, prefab/entity spawning, and synchronous cross-script calls.

use crate::ffi::{self, BatchTransformEntry, FRAME_SLAB, FrameContext, HOST_SCRATCH};

/// Strongly typed entity handle (`Entity::to_bits().get()` on the host).
///
/// Both `Entity` and raw `u64` convert  into public SDK functions via `Into<Entity>`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entity(pub u64);

impl Entity {
    /// Sentinel invalid/null entity handle (`0`).
    pub const NULL: Self = Self(0);

    /// Wraps packed host bits into an [`Entity`].
    #[must_use]
    pub const fn from_bits(bits: u64) -> Self {
        Self(bits)
    }

    /// Returns raw packed `u64` bits for C ABI storage.
    #[must_use]
    pub const fn to_bits(self) -> u64 {
        self.0
    }

    /// Returns `true` when this handle is non-null (`bits != 0`).
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.0 != 0
    }
}

impl From<u64> for Entity {
    fn from(bits: u64) -> Self {
        Self(bits)
    }
}

impl From<Entity> for u64 {
    fn from(entity: Entity) -> Self {
        entity.0
    }
}

/// Interned string symbol identifier (`u32`) cached on the host engine.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Symbol(pub u32);

/// Returns linear-memory byte pointer exported by `ae_frame_context_ptr`.
#[must_use]
pub fn frame_context_ptr() -> i32 {
    FRAME_SLAB.ptr_i32()
}

/// Returns linear-memory byte pointer exported by `ae_host_scratch_ptr`.
#[must_use]
pub fn host_scratch_ptr() -> i32 {
    HOST_SCRATCH.ptr_i32()
}

/// Reads the current frame's zero-ABI [`FrameContext`] populated by the host prior to script invocation.
#[must_use]
pub fn frame_context() -> FrameContext {
    FRAME_SLAB.load()
}

/// Sets local `Position` on `entity` (queued deterministically at end of step).
pub fn set_position(entity: impl Into<Entity>, x: f32, y: f32, z: f32) {
    ffi::ae_set_position(entity.into().0, x, y, z);
}

/// Translates `entity` by `(dx, dy, dz)` in local space.
pub fn translate(entity: impl Into<Entity>, dx: f32, dy: f32, dz: f32) {
    ffi::ae_translate(entity.into().0, dx, dy, dz);
}

/// Sets non-uniform local `Scale` on `entity`.
pub fn set_scale(entity: impl Into<Entity>, sx: f32, sy: f32, sz: f32) {
    ffi::ae_set_scale(entity.into().0, sx, sy, sz);
}

/// Sets local quaternion orientation `(x, y, z, w)` on `entity`.
pub fn set_rotation_quat(entity: impl Into<Entity>, x: f32, y: f32, z: f32, w: f32) {
    ffi::ae_set_rotation_quat(entity.into().0, x, y, z, w);
}

/// Sets local Euler orientation in degrees `(pitch, yaw, roll)` on `entity`.
pub fn set_rotation_euler(entity: impl Into<Entity>, pitch_deg: f32, yaw_deg: f32, roll_deg: f32) {
    ffi::ae_set_rotation_euler(entity.into().0, pitch_deg, yaw_deg, roll_deg);
}

/// Orients `entity` toward `target` using `up_hint`.
pub fn look_at(entity: impl Into<Entity>, target: [f32; 3], up_hint: [f32; 3]) {
    ffi::ae_look_at(
        entity.into().0,
        target[0],
        target[1],
        target[2],
        up_hint[0],
        up_hint[1],
        up_hint[2],
    );
}

/// Reparents `child` under `parent` (`Entity::NULL` detaches to world root).
pub fn set_parent(child: impl Into<Entity>, parent: impl Into<Entity>) {
    ffi::ae_set_parent(child.into().0, parent.into().0);
}

/// Reads local `Position` for `entity`, returning `None` if absent/dead.
#[must_use]
pub fn get_position(entity: impl Into<Entity>) -> Option<[f32; 3]> {
    let mut out = [0.0_f32; 3];
    ffi::get_position_raw(entity.into().0, &mut out).then_some(out)
}

/// Reads composed world translation for `entity`.
#[must_use]
pub fn get_world_position(entity: impl Into<Entity>) -> Option<[f32; 3]> {
    let mut out = [0.0_f32; 3];
    ffi::get_world_position_raw(entity.into().0, &mut out).then_some(out)
}

/// Reads local rotation quaternion `[x, y, z, w]` for `entity`.
#[must_use]
pub fn get_rotation_quat(entity: impl Into<Entity>) -> Option<[f32; 4]> {
    let mut out = [0.0_f32; 4];
    ffi::get_rotation_quat_raw(entity.into().0, &mut out).then_some(out)
}

/// Reads local `Scale` `[x, y, z]` for `entity`.
#[must_use]
pub fn get_scale(entity: impl Into<Entity>) -> Option<[f32; 3]> {
    let mut out = [0.0_f32; 3];
    ffi::get_scale_raw(entity.into().0, &mut out).then_some(out)
}

/// Returns direct parent [`Entity`] or `None` at root.
#[must_use]
pub fn get_parent(entity: impl Into<Entity>) -> Option<Entity> {
    let raw = ffi::ae_get_parent(entity.into().0);
    (raw > 0).then_some(Entity(raw as u64))
}

/// Fills `out_children` with child handles of `entity`, returning total written count.
pub fn get_children(entity: impl Into<Entity>, out_children: &mut [Entity]) -> usize {
    let cap = i32::try_from(out_children.len()).unwrap_or(i32::MAX);
    let n = ffi::get_children_raw(
        entity.into().0,
        out_children.as_mut_ptr().cast::<u64>(),
        cap,
    );
    usize::try_from(n).unwrap_or(0)
}

/// Reads transforms for all `entities` into `out_entries` in a single host boundary call.
///
/// `out_entries.len()` must be `>= entities.len()`. Returns the number of live entities populated.
pub fn batch_get_transforms(entities: &[Entity], out_entries: &mut [BatchTransformEntry]) -> usize {
    let count = entities.len().min(out_entries.len());
    let Ok(count_i32) = i32::try_from(count) else {
        return 0;
    };
    if count_i32 <= 0 {
        return 0;
    }
    let res = ffi::batch_get_transforms_raw(
        entities.as_ptr().cast::<u64>(),
        out_entries.as_mut_ptr(),
        count_i32,
    );
    usize::try_from(res).unwrap_or(0)
}

/// Pushes a batch of mutated [`BatchTransformEntry`] structs back to the host in one boundary call.
pub fn batch_set_transforms(entries: &[BatchTransformEntry]) -> usize {
    let Ok(count_i32) = i32::try_from(entries.len()) else {
        return 0;
    };
    if count_i32 <= 0 {
        return 0;
    }
    let res = ffi::batch_set_transforms_raw(entries, count_i32);
    usize::try_from(res).unwrap_or(0)
}

/// Reads linear velocities for all `entities` into `out_entries` in a single host boundary call.
///
/// `out_entries.len()` must be `>= entities.len()`. Returns the number of live entities populated.
pub fn batch_get_velocities(
    entities: &[Entity],
    out_entries: &mut [crate::ffi::BatchVelocityEntry],
) -> usize {
    let count = entities.len().min(out_entries.len());
    let Ok(count_i32) = i32::try_from(count) else {
        return 0;
    };
    if count_i32 <= 0 {
        return 0;
    }
    let res = ffi::batch_get_velocities_raw(
        entities.as_ptr().cast::<u64>(),
        out_entries.as_mut_ptr(),
        count_i32,
    );
    usize::try_from(res).unwrap_or(0)
}

/// Pushes a batch of mutated [`crate::ffi::BatchVelocityEntry`] structs to the host in one call.
pub fn batch_set_velocities(entries: &[crate::ffi::BatchVelocityEntry]) -> usize {
    let Ok(count_i32) = i32::try_from(entries.len()) else {
        return 0;
    };
    if count_i32 <= 0 {
        return 0;
    }
    let res = ffi::batch_set_velocities_raw(entries, count_i32);
    usize::try_from(res).unwrap_or(0)
}

/// Interns a UTF-8 identifier on the host engine and caches/returns its integer [`Symbol`].
#[must_use]
pub fn intern(name: &str) -> u32 {
    ffi::intern_bytes(name.as_bytes())
}

/// Returns `true` when `entity` exists in the live ECS world.
#[must_use]
pub fn is_alive(entity: impl Into<Entity>) -> bool {
    ffi::ae_is_alive(entity.into().0) != 0
}

/// Reserves and spawns a new empty entity immediately usable within the same frame.
#[must_use]
pub fn spawn_empty() -> Entity {
    let bits = ffi::ae_spawn_empty();
    if bits > 0 {
        Entity(bits as u64)
    } else {
        Entity::NULL
    }
}

/// Spawns a prefab asset (`path`) at `position`.
#[must_use]
pub fn spawn_prefab(path: &str, position: [f32; 3]) -> Entity {
    let sym = intern(path);
    let bits = ffi::ae_spawn_prefab(sym, position[0], position[1], position[2]);
    if bits > 0 {
        Entity(bits as u64)
    } else {
        Entity::NULL
    }
}

/// Spawns a prefab asset (`path`) with explicit world position and quaternion rotation `[x, y, z, w]`.
#[must_use]
pub fn instantiate_prefab(path: &str, position: [f32; 3], rotation_quat: [f32; 4]) -> Entity {
    let sym = intern(path);
    let bits = ffi::instantiate_prefab_raw(sym, position, rotation_quat);
    if bits > 0 {
        Entity(bits as u64)
    } else {
        Entity::NULL
    }
}

/// Queues entity removal at frame end.
pub fn despawn(entity: impl Into<Entity>) {
    ffi::ae_despawn(entity.into().0);
}

/// Finds the active `PlayerTag` entity handle if present.
#[must_use]
pub fn find_player() -> Option<Entity> {
    let raw = ffi::ae_find_player();
    (raw > 0).then_some(Entity(raw as u64))
}

/// Resolves a persistent 128-bit `EntityGuid` `(lo, hi)` to a live entity handle.
#[must_use]
pub fn find_by_guid(guid_lo: u64, guid_hi: u64) -> Option<Entity> {
    let raw = ffi::ae_find_by_guid(guid_lo, guid_hi);
    (raw > 0).then_some(Entity(raw as u64))
}

/// Fills `out_entities` with entities bearing `ScriptTag == tag`, returning match count.
pub fn find_by_tag(tag: &str, out_entities: &mut [Entity]) -> usize {
    let sym = intern(tag);
    let cap = i32::try_from(out_entities.len()).unwrap_or(i32::MAX);
    let res = ffi::find_by_tag_raw(sym, out_entities.as_mut_ptr().cast::<u64>(), cap);
    usize::try_from(res).unwrap_or(0)
}

/// Queries raw encoded script property bytes on `entity` into `out_buf`, returning written byte length.
pub fn get_script_property(
    entity: impl Into<Entity>,
    prop_name: &str,
    out_buf: &mut [u8],
) -> Option<usize> {
    let prop_sym = intern(prop_name);
    let n = ffi::get_script_property_raw(entity.into().0, prop_sym, out_buf);
    (n > 0).then_some(n as usize)
}

/// Synchronously calls a custom exported function `fn_name` on another entity's attached script.
///
/// Pass `script_path = ""` to invoke on the first matching attachment on `target`.
pub fn call_script(
    target: impl Into<Entity>,
    script_path: &str,
    fn_name: &str,
    payload: &[u8],
) -> i32 {
    let script_sym = if script_path.is_empty() {
        0
    } else {
        intern(script_path)
    };
    let fn_sym = intern(fn_name);
    ffi::call_script_raw(target.into().0, script_sym, fn_sym, payload)
}

/// Configures which per-frame lifecycle callbacks (`Update`, `FixedUpdate`, `LateUpdate`) remain
/// active for the calling script instance.
///
/// Disabling unused hooks in `ae_on_start` eliminates host-side `FrameContextSlab` writes,
/// worker dispatch, and VM entry for passive entities while keeping collisions, signals, timers,
/// and custom calls active.
pub fn set_tick_hooks(update: bool, fixed_update: bool, late_update: bool) {
    let mut mask: i32 = 0;
    if update {
        mask |= 1 << 0;
    }
    if fixed_update {
        mask |= 1 << 1;
    }
    if late_update {
        mask |= 1 << 2;
    }
    ffi::ae_set_tick_hooks(mask);
}
