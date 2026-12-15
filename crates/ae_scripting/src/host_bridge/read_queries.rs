// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Immutable ECS, transform, physics, input, tag, and cross-script property queries on
//! [`crate::ScriptHostContext`].

use super::write_context::{ScriptHostContext, entity_from_bits, is_finite3};
use crate::symbols::SymbolId;
use ae_ecs::Entity;
use ae_input::{InputManager, KeyCode, MouseButton};
use ae_light::Light;
use ae_plugin_api::{
    CameraRig, Children, EntityGuid, GlobalTransform, Parent, PlayerTag, Position, RaycastHit,
    Rotation, Scale, ScriptPropertyValue, ScriptStack, ScriptTag, Velocity,
};

impl<'a> ScriptHostContext<'a> {
    /// Returns `true` when `entity_bits` corresponds to a currently live entity.
    #[must_use]
    pub fn is_alive(&self, entity_bits: u64) -> bool {
        entity_from_bits(entity_bits).is_some_and(|e| self.read.world.contains(e))
    }

    /// Returns local `Position` `[x, y, z]` of `entity_bits`.
    #[must_use]
    pub fn get_position(&self, entity_bits: u64) -> Option<[f32; 3]> {
        let ent = entity_from_bits(entity_bits)?;
        self.read
            .world
            .get_copied::<Position>(ent)
            .ok()
            .map(|p| [p.x, p.y, p.z])
    }

    /// Returns world-space translation `[x, y, z]` from cached `GlobalTransform`, falling back to
    /// local `Position` if no hierarchy matrix has been computed yet.
    #[must_use]
    pub fn get_world_position(&self, entity_bits: u64) -> Option<[f32; 3]> {
        let ent = entity_from_bits(entity_bits)?;
        if let Ok(global) = self.read.world.get_copied::<GlobalTransform>(ent) {
            return Some([global.0.w.x, global.0.w.y, global.0.w.z]);
        }
        self.get_position(entity_bits)
    }

    /// Returns local `Rotation` quaternion `[x, y, z, w]` of `entity_bits`.
    #[must_use]
    pub fn get_rotation_quat(&self, entity_bits: u64) -> Option<[f32; 4]> {
        let ent = entity_from_bits(entity_bits)?;
        self.read
            .world
            .get_copied::<Rotation>(ent)
            .ok()
            .map(|r| [r.x, r.y, r.z, r.w])
    }

    /// Returns local `Rotation` decomposed into `[pitch_deg, yaw_deg, roll_deg]` (`YXZ` Euler).
    #[must_use]
    pub fn get_rotation_euler_deg(&self, entity_bits: u64) -> Option<[f32; 3]> {
        let [x, y, z, w] = self.get_rotation_quat(entity_bits)?;
        let q = glam::Quat::from_xyzw(x, y, z, w).normalize();
        let (yaw, pitch, roll) = q.to_euler(glam::EulerRot::YXZ);
        Some([pitch.to_degrees(), yaw.to_degrees(), roll.to_degrees()])
    }

    /// Returns local non-uniform `Scale` `[x, y, z]` of `entity_bits`.
    #[must_use]
    pub fn get_scale(&self, entity_bits: u64) -> Option<[f32; 3]> {
        let ent = entity_from_bits(entity_bits)?;
        self.read
            .world
            .get_copied::<Scale>(ent)
            .ok()
            .map(|s| [s.x, s.y, s.z])
    }

    /// Returns normalized world forward (`-Z` in Aeon local space) direction for `entity_bits`.
    #[must_use]
    pub fn get_forward(&self, entity_bits: u64) -> Option<[f32; 3]> {
        self.rotated_axis(entity_bits, glam::Vec3::NEG_Z)
    }

    /// Returns normalized world right (`+X`) direction for `entity_bits`.
    #[must_use]
    pub fn get_right(&self, entity_bits: u64) -> Option<[f32; 3]> {
        self.rotated_axis(entity_bits, glam::Vec3::X)
    }

    /// Returns normalized world up (`+Y`) direction for `entity_bits`.
    #[must_use]
    pub fn get_up(&self, entity_bits: u64) -> Option<[f32; 3]> {
        self.rotated_axis(entity_bits, glam::Vec3::Y)
    }

    fn rotated_axis(&self, entity_bits: u64, local_axis: glam::Vec3) -> Option<[f32; 3]> {
        let [x, y, z, w] = self.get_rotation_quat(entity_bits)?;
        let q = glam::Quat::from_xyzw(x, y, z, w).normalize();
        let axis = (q * local_axis).normalize_or_zero();
        Some([axis.x, axis.y, axis.z])
    }

    /// Returns packed entity bits of `entity_bits`'s hierarchy parent, if any.
    #[must_use]
    pub fn get_parent(&self, entity_bits: u64) -> Option<u64> {
        let ent = entity_from_bits(entity_bits)?;
        self.read
            .world
            .get_copied::<Parent>(ent)
            .ok()
            .map(|p| p.0.to_bits().get())
    }

    /// Returns packed entity bits for all direct children of `entity_bits`.
    #[must_use]
    pub fn get_children(&self, entity_bits: u64) -> Vec<u64> {
        let Some(ent) = entity_from_bits(entity_bits) else {
            return Vec::new();
        };
        self.read
            .world
            .inspect::<Children, Vec<u64>>(ent, |children| {
                children.0.iter().map(|c| c.to_bits().get()).collect()
            })
            .unwrap_or_default()
    }

    /// Returns ECS `Velocity` `[vx, vy, vz]` of `entity_bits`.
    #[must_use]
    pub fn get_linear_velocity(&self, entity_bits: u64) -> Option<[f32; 3]> {
        let ent = entity_from_bits(entity_bits)?;
        self.read
            .world
            .get_copied::<Velocity>(ent)
            .ok()
            .map(|v| [v.x, v.y, v.z])
    }

    /// Returns point/spot/directional `Light` RGB color and HDR intensity of `entity_bits`.
    #[must_use]
    pub fn get_light_params(&self, entity_bits: u64) -> Option<([f32; 3], f32)> {
        let ent = entity_from_bits(entity_bits)?;
        self.read
            .world
            .inspect::<Light, ([f32; 3], f32)>(ent, |light| (light.color, light.intensity))
            .ok()
    }

    /// Returns vertical field-of-view (`CameraRig::fov_y`) in degrees of `entity_bits`.
    #[must_use]
    pub fn get_camera_fov(&self, entity_bits: u64) -> Option<f32> {
        let ent = entity_from_bits(entity_bits)?;
        self.read
            .world
            .inspect::<CameraRig, f32>(ent, |rig| rig.fov_y)
            .ok()
    }

    /// Casts a physics ray with optional exclusion entity and sensor skip, returning [`RaycastHit`].
    #[must_use]
    pub fn raycast_filtered(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        max_distance: f32,
        exclude_entity_bits: Option<u64>,
        exclude_sensors: bool,
    ) -> Option<RaycastHit> {
        if !is_finite3(origin)
            || !is_finite3(direction)
            || !max_distance.is_finite()
            || max_distance <= 0.0
        {
            return None;
        }
        let dir = glam::Vec3::from_array(direction).normalize_or_zero();
        if dir.length_squared() < 1e-10 {
            return None;
        }
        let physics = self.read.physics?;
        let exclude = exclude_entity_bits.and_then(entity_from_bits);
        physics.raycast_filtered(
            glam::Vec3::from_array(origin),
            dir,
            max_distance,
            exclude,
            exclude_sensors,
        )
    }

    /// Returns packed entity bits for all distinct entities overlapping a sphere at `center`.
    #[must_use]
    pub fn overlap_sphere(&self, center: [f32; 3], radius: f32, exclude_sensors: bool) -> Vec<u64> {
        let Some(physics) = self.read.physics else {
            return Vec::new();
        };
        physics
            .overlap_sphere(glam::Vec3::from_array(center), radius, exclude_sensors)
            .into_iter()
            .map(|e| e.to_bits().get())
            .collect()
    }

    /// Returns the first entity carrying [`PlayerTag`], ordered deterministically by bits.
    #[must_use]
    pub fn find_player(&self) -> Option<u64> {
        match self.read.player_cache {
            super::commands::PlayerLookupCache::Entity(bits) => Some(bits),
            super::commands::PlayerLookupCache::Missing => None,
            super::commands::PlayerLookupCache::Uncached => self
                .read
                .world
                .query::<(Entity, &PlayerTag)>()
                .iter()
                .map(|(ent, _)| ent.to_bits().get())
                .min(),
        }
    }

    /// Resolves a persistent [`EntityGuid`] back to live packed entity bits.
    #[must_use]
    pub fn find_by_guid(&self, guid: EntityGuid) -> Option<u64> {
        if guid.is_nil() {
            return None;
        }
        self.read
            .world
            .query::<(Entity, &EntityGuid)>()
            .iter()
            .find(|(_, g)| **g == guid)
            .map(|(ent, _)| ent.to_bits().get())
    }

    /// Finds all entities explicitly carrying a [`ScriptTag`] matching `tag_sym`, sorted
    /// deterministically by entity bits without inspecting display `Name` strings.
    #[must_use]
    pub fn find_by_tag(&self, tag_sym: SymbolId) -> Vec<u64> {
        let Some(expected_tag) = self.resolve_symbol(tag_sym) else {
            return Vec::new();
        };
        let mut matches: Vec<u64> = self
            .read
            .world
            .query::<(Entity, &ScriptTag)>()
            .iter()
            .filter(|(_, tag)| tag.tag == expected_tag)
            .map(|(ent, _)| ent.to_bits().get())
            .collect();
        matches.sort_unstable();
        matches
    }

    /// Reads an exported or Inspector-configured script property directly from `target_entity_bits`.
    #[must_use]
    pub fn get_script_property(
        &self,
        target_entity_bits: u64,
        prop_sym: SymbolId,
    ) -> Option<ScriptPropertyValue> {
        let prop_name = self.resolve_symbol(prop_sym)?;
        if let Some(live) = self
            .read
            .properties
            .get_script_property(target_entity_bits, prop_name)
        {
            return Some(live);
        }
        let ent = entity_from_bits(target_entity_bits)?;
        self.read
            .world
            .inspect::<ScriptStack, Option<ScriptPropertyValue>>(ent, |stack| {
                stack
                    .entries
                    .iter()
                    .filter(|a| a.enabled)
                    .find_map(|a| a.overrides.get(prop_name).cloned())
            })
            .ok()
            .flatten()
    }

    /// Queries whether logical `action_sym` is held down this frame.
    #[must_use]
    pub fn is_action_pressed(&self, action_sym: SymbolId) -> bool {
        let Some(name) = self.resolve_symbol(action_sym) else {
            return false;
        };
        self.read
            .input
            .is_some_and(|input| input.is_action_pressed(name))
    }

    /// Queries whether logical `action_sym` transitioned to pressed this frame.
    #[must_use]
    pub fn is_action_just_pressed(&self, action_sym: SymbolId) -> bool {
        let Some(name) = self.resolve_symbol(action_sym) else {
            return false;
        };
        self.read
            .input
            .is_some_and(|input| input.is_action_just_pressed(name))
    }

    /// Queries whether logical `action_sym` transitioned to released this frame.
    #[must_use]
    pub fn is_action_just_released(&self, action_sym: SymbolId) -> bool {
        let Some(name) = self.resolve_symbol(action_sym) else {
            return false;
        };
        self.read
            .input
            .is_some_and(|input| input.is_action_just_released(name))
    }

    /// Returns clamped analog `ActionMap` axis value in `[-1.0, 1.0]`.
    #[must_use]
    pub fn get_axis(&self, axis_sym: SymbolId) -> f32 {
        let Some(name) = self.resolve_symbol(axis_sym) else {
            return 0.0;
        };
        self.read.input.map_or(0.0, |input| input.get_axis(name))
    }

    /// Returns whether raw physical `keycode` is held down.
    #[must_use]
    pub fn is_key_pressed(&self, keycode: KeyCode) -> bool {
        self.read
            .input
            .is_some_and(|input| input.is_key_pressed(keycode))
    }

    /// Returns whether raw physical `keycode` transitioned to pressed this frame.
    #[must_use]
    pub fn is_key_just_pressed(&self, keycode: KeyCode) -> bool {
        self.read
            .input
            .is_some_and(|input| input.is_key_just_pressed(keycode))
    }

    /// Returns whether raw physical `button` is held down.
    #[must_use]
    pub fn is_mouse_button_pressed(&self, button: MouseButton) -> bool {
        self.read
            .input
            .is_some_and(|input| input.is_mouse_button_pressed(button))
    }

    /// Returns accumulated relative hardware mouse motion `(dx, dy)` this frame.
    #[must_use]
    pub fn mouse_delta(&self) -> [f32; 2] {
        let (dx, dy) = self
            .read
            .input
            .map_or((0.0, 0.0), InputManager::mouse_delta);
        [dx, dy]
    }
}
