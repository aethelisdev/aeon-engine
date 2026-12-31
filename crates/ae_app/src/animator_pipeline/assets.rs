// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime registry mapping compiled `.aeanimctrl`, `.aeanimoverride`, `.aemontage`, 2D sprite
//! libraries, and authoring side-table names cleanly without polluting hot `ae_animator` loops.

#[cfg(feature = "2d")]
use ae_2d::animation::{CompiledSpriteClip2D, SpriteClip2D, SpriteClipLibrary};
#[cfg(feature = "2d")]
use ae_2d::skeleton::{
    BoneMask2D, SkeletalClip2DAsset, SkeletalClipLibrary2D, Skeleton2D, SpriteMesh2D,
};
use ae_animation::{
    AnimationClipAsset, BlendProfile, ClipAssetLookup, JointMask, PoseGraphLibrary,
};
use ae_animator::{
    AnimatorControllerAsset, AnimatorOverrideAsset, CompileDiagnostic, CompiledAnimatorController,
    CompiledClipOverrideTable, CompiledMontage, CurveId, EventId, LayerId, MontageAsset, MontageId,
    ParamId, StableNodeId, StateId, WarpTargetId, compile_controller, compile_override,
    stable_guid_from_bytes,
};
use ae_plugin_api::AssetGuid;
use std::collections::HashMap;
#[cfg(feature = "2d")]
use std::sync::Arc;

/// Authored clip root-motion velocity & yaw rate bound by persistent clip asset GUID (`u64`).
///
/// Supplies velocity/yaw rates to Step 3 root-motion integration for both 2D sprite clips and
/// pre-baked 3D motions prior to full 3D root track sampling.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RootMotionClipMotion {
    /// Local-space linear velocity in meters/second `[right, up, forward]`.
    pub linear_velocity_mps: [f32; 3],
    /// Local yaw angular velocity in radians/second around `+Y`.
    pub yaw_rate_rps: f32,
}

/// Authoring string side-table decoupled from zero-string [`CompiledAnimatorController`] eval.
#[derive(Debug, Clone, Default)]
pub struct ControllerNameTable {
    /// Parameter name indexed by dense `ParamId`.
    pub param_names: Vec<String>,
    /// State names keyed by persistent `StableNodeId`.
    pub state_names_by_guid: HashMap<StableNodeId, String>,
    /// Fallback root-machine state names keyed by `(LayerId, StateId)` for exit dispatches.
    pub root_state_names: HashMap<(LayerId, StateId), String>,
    /// Point and windowed event names keyed by compiled `EventId`.
    pub event_names: HashMap<EventId, String>,
    /// Scalar curve channel names keyed by compiled `CurveId`.
    pub curve_names: HashMap<CurveId, String>,
    /// Motion warping target names keyed by compiled `WarpTargetId`.
    pub warp_names: HashMap<WarpTargetId, String>,
}

/// Compiled controller paired with its authoring string lookup tables.
#[derive(Debug, Clone)]
pub struct RegisteredController {
    /// Zero-string runtime state machine asset.
    pub compiled: CompiledAnimatorController,
    /// Prebuilt default clip slot mapping used when no `.aeanimoverride` is bound.
    pub default_table: CompiledClipOverrideTable,
    /// Side-table used for Step-3 script read caches and Step-6 script callbacks.
    pub names: ControllerNameTable,
}

/// Centralized asset cache for runtime animator controllers, variant clip tables, montages,
/// root-motion velocity specs, and optional 2D sprite clip libraries.
#[derive(Debug, Clone, Default)]
pub struct AnimatorAssetStore {
    controllers: HashMap<AssetGuid, RegisteredController>,
    overrides: HashMap<AssetGuid, CompiledClipOverrideTable>,
    montages: Vec<CompiledMontage>,
    montage_by_name: HashMap<String, MontageId>,
    clip_root_motion: HashMap<u64, RootMotionClipMotion>,
    clips_3d: HashMap<u64, AnimationClipAsset>,
    masks_3d: HashMap<AssetGuid, Vec<JointMask>>,
    blend_profiles_3d: HashMap<AssetGuid, Vec<BlendProfile>>,
    morph_counts: HashMap<AssetGuid, usize>,
    pose_graphs: PoseGraphLibrary,
    #[cfg(feature = "2d")]
    sprite_libraries: HashMap<AssetGuid, SpriteClipLibrary>,
    #[cfg(feature = "2d")]
    texture_handles: HashMap<u128, ae_plugin_api::AssetHandle>,
    #[cfg(feature = "2d")]
    pending_texture_paths: HashMap<u128, String>,
    #[cfg(feature = "2d")]
    skeletons_2d: HashMap<u128, Arc<Skeleton2D>>,
    #[cfg(feature = "2d")]
    skeletal_clips_2d: HashMap<AssetGuid, SkeletalClipLibrary2D>,
    #[cfg(feature = "2d")]
    meshes_2d: HashMap<u128, Arc<SpriteMesh2D>>,
}

impl AnimatorAssetStore {
    /// Creates an empty runtime animator asset registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Compiles and registers an [`AnimatorControllerAsset`] under `guid`, returning any compiler
    /// diagnostics while retaining clean authoring names outside evaluation buffers.
    pub fn compile_and_register_controller(
        &mut self,
        guid: AssetGuid,
        asset: &AnimatorControllerAsset,
    ) -> Vec<CompileDiagnostic> {
        let (compiled, diags) = compile_controller(asset);
        let default_table = compiled.default_clip_table();
        let names = build_name_table(asset, &compiled);
        self.controllers.insert(
            guid,
            RegisteredController {
                compiled,
                default_table,
                names,
            },
        );
        diags
    }

    /// Registers an already-compiled [`CompiledAnimatorController`] with empty side-table names.
    pub fn register_compiled_controller(
        &mut self,
        guid: AssetGuid,
        compiled: CompiledAnimatorController,
        names: ControllerNameTable,
    ) {
        let default_table = compiled.default_clip_table();
        self.controllers.insert(
            guid,
            RegisteredController {
                compiled,
                default_table,
                names,
            },
        );
    }

    /// Compiles and registers a variant `.aeanimoverride` clip table against its base controller.
    pub fn compile_and_register_override(
        &mut self,
        override_guid: AssetGuid,
        base_controller_guid: AssetGuid,
        asset: &AnimatorOverrideAsset,
    ) -> Vec<CompileDiagnostic> {
        let Some(base) = self.controllers.get(&base_controller_guid) else {
            return Vec::new();
        };
        let (table, diags) = compile_override(asset, &base.compiled);
        self.overrides.insert(override_guid, table);
        diags
    }

    /// Registers a pre-compiled override table directly under `override_guid`.
    pub fn register_compiled_override(
        &mut self,
        override_guid: AssetGuid,
        table: CompiledClipOverrideTable,
    ) {
        self.overrides.insert(override_guid, table);
    }

    /// Compiles and registers a named [`MontageAsset`] against `base_controller_guid`.
    ///
    /// Replacing a montage with the same name updates its compiled entry in place, preserving its
    /// [`MontageId`] across hot-reloads.
    pub fn compile_and_register_montage(
        &mut self,
        name: impl Into<String>,
        base_controller_guid: AssetGuid,
        asset: &MontageAsset,
    ) -> (Option<MontageId>, Vec<CompileDiagnostic>) {
        let name = name.into();
        let Some(base) = self.controllers.get_mut(&base_controller_guid) else {
            return (None, Vec::new());
        };
        let (compiled, mut diags) = CompiledMontage::compile(asset, &base.compiled);
        record_montage_names(asset, &base.compiled, &mut base.names);
        let controller_empty = base.compiled.layers.is_empty();
        if let Some(&existing_id) = self.montage_by_name.get(&name)
            && let Some(slot) = existing_id
                .index()
                .and_then(|idx| self.montages.get_mut(idx))
        {
            *slot = compiled;
            return (Some(existing_id), diags);
        }
        let id = MontageId(self.montages.len() as u32);
        self.montages.push(compiled);
        self.montage_by_name.insert(name, id);
        if controller_empty {
            diags.clear();
        }
        (Some(id), diags)
    }

    /// Registers an already-compiled [`CompiledMontage`] by lookup name.
    pub fn register_compiled_montage(
        &mut self,
        name: impl Into<String>,
        compiled: CompiledMontage,
    ) -> MontageId {
        let name = name.into();
        if let Some(&existing_id) = self.montage_by_name.get(&name)
            && let Some(slot) = existing_id
                .index()
                .and_then(|idx| self.montages.get_mut(idx))
        {
            *slot = compiled;
            return existing_id;
        }
        let id = MontageId(self.montages.len() as u32);
        self.montages.push(compiled);
        self.montage_by_name.insert(name, id);
        id
    }

    /// Registers linear/angular root-motion parameters for a clip asset GUID (`clip.guid.raw()`).
    pub fn register_clip_root_motion(
        &mut self,
        clip_asset_guid: u64,
        motion: RootMotionClipMotion,
    ) {
        self.clip_root_motion.insert(clip_asset_guid, motion);
    }

    /// Registers a 3D `.aeanim` [`AnimationClipAsset`] keyed by `clip.guid.raw()`.
    pub fn register_clip_3d(&mut self, clip: AnimationClipAsset) {
        self.clips_3d.insert(clip.guid.0, clip);
    }

    /// Returns `true` when at least one 3D `.aeanim` clip is registered in this store.
    #[must_use]
    pub fn has_3d_clips(&self) -> bool {
        !self.clips_3d.is_empty()
    }

    /// Returns `true` when either 3D `.aeanim` clips or compiled [`PoseGraphLibrary`] graphs exist.
    #[must_use]
    pub fn has_3d_pose_assets(&self) -> bool {
        !self.clips_3d.is_empty() || self.pose_graphs.graph_count() > 0
    }

    /// Read-only access to registered 3D free pose graphs, Motion Matching databases, and masks.
    #[must_use]
    pub fn pose_graph_library(&self) -> &PoseGraphLibrary {
        &self.pose_graphs
    }

    /// Mutable access to register compiled 3D pose graphs, Motion Matching databases, and masks.
    pub fn pose_graph_library_mut(&mut self) -> &mut PoseGraphLibrary {
        &mut self.pose_graphs
    }

    /// Binds per-mask [`JointMask`] definitions indexed by compiled `MaskId` for `controller_guid`.
    pub fn register_controller_masks(&mut self, controller_guid: AssetGuid, masks: Vec<JointMask>) {
        self.masks_3d.insert(controller_guid, masks);
    }

    /// Binds per-profile [`BlendProfile`] definitions indexed by compiled `BlendProfileId`.
    pub fn register_controller_blend_profiles(
        &mut self,
        controller_guid: AssetGuid,
        profiles: Vec<BlendProfile>,
    ) {
        self.blend_profiles_3d.insert(controller_guid, profiles);
    }

    /// Declares mesh morph-target channel count allocated for 3D pose evaluation on `controller_guid`.
    pub fn register_controller_morph_count(
        &mut self,
        controller_guid: AssetGuid,
        morph_count: usize,
    ) {
        self.morph_counts.insert(controller_guid, morph_count);
    }

    /// Returns registered [`JointMask`] slice for `controller_guid`.
    #[must_use]
    pub fn controller_masks(&self, controller_guid: AssetGuid) -> &[JointMask] {
        self.masks_3d
            .get(&controller_guid)
            .map_or(&[], Vec::as_slice)
    }

    /// Returns registered [`BlendProfile`] slice for `controller_guid`.
    #[must_use]
    pub fn controller_blend_profiles(&self, controller_guid: AssetGuid) -> &[BlendProfile] {
        self.blend_profiles_3d
            .get(&controller_guid)
            .map_or(&[], Vec::as_slice)
    }

    /// Returns morph-target channel count configured for `controller_guid` (`0` by default).
    #[must_use]
    pub fn controller_morph_count(&self, controller_guid: AssetGuid) -> usize {
        self.morph_counts
            .get(&controller_guid)
            .copied()
            .unwrap_or(0)
    }

    /// Resolves registered root-motion parameters for `clip_asset_guid`.
    #[must_use]
    pub fn root_motion_for_clip(&self, clip_asset_guid: u64) -> Option<RootMotionClipMotion> {
        self.clip_root_motion.get(&clip_asset_guid).copied()
    }

    /// Resolves a registered 3D `.aeanim` [`AnimationClipAsset`] by clip GUID (`guid.0`).
    #[must_use]
    pub fn clip_3d(&self, clip_guid: u64) -> Option<&AnimationClipAsset> {
        self.clips_3d.get(&clip_guid)
    }

    /// Associates a compiled [`SpriteClipLibrary`] with `controller_guid` for Step-3 2D evaluation.
    #[cfg(feature = "2d")]
    pub fn register_sprite_library(&mut self, controller_guid: AssetGuid, lib: SpriteClipLibrary) {
        self.sprite_libraries.insert(controller_guid, lib);
    }

    /// Compiles and upserts a single [`SpriteClip2D`] into the [`SpriteClipLibrary`] bound to
    /// `controller_guid` (allocating the library if missing), returning compiler diagnostics.
    #[cfg(feature = "2d")]
    pub fn upsert_sprite_clip(
        &mut self,
        controller_guid: AssetGuid,
        clip: &SpriteClip2D,
    ) -> Vec<CompileDiagnostic> {
        let Some(reg) = self.controllers.get(&controller_guid) else {
            return Vec::new();
        };
        let (compiled, diags) = CompiledSpriteClip2D::compile(clip, &reg.compiled);
        let slot_id = reg
            .compiled
            .clip_guid_map
            .binary_search_by_key(&clip.guid, |(g, _)| *g)
            .ok()
            .map(|idx| reg.compiled.clip_guid_map[idx].1)
            .unwrap_or(ae_animator::ClipSlotId(0));
        let lib = self
            .sprite_libraries
            .entry(controller_guid)
            .or_insert_with(|| {
                SpriteClipLibrary::with_slot_count(reg.compiled.clip_guid_map.len())
            });
        lib.insert_slot(slot_id, compiled);
        diags
    }

    /// Associates a texture `u128` asset GUID with an engine [`ae_plugin_api::AssetHandle`] for
    /// standalone `.png` frame swaps on [`ae_plugin_api::SpriteRenderer`].
    #[cfg(feature = "2d")]
    pub fn register_texture_handle(
        &mut self,
        texture_guid: u128,
        handle: ae_plugin_api::AssetHandle,
    ) {
        self.pending_texture_paths.remove(&texture_guid);
        self.texture_handles.insert(texture_guid, handle);
    }

    /// Queues a texture virtual path to be lazily uploaded into GPU memory and bound under
    /// `texture_guid` before the next 2D animator evaluation.
    ///
    /// Already-registered GUIDs and empty paths are ignored.
    #[cfg(feature = "2d")]
    pub fn queue_texture_path(&mut self, texture_guid: u128, path: String) {
        if path.trim().is_empty() || self.texture_handles.contains_key(&texture_guid) {
            return;
        }
        self.pending_texture_paths
            .entry(texture_guid)
            .or_insert(path);
    }

    /// Returns `true` when at least one 2D sprite clip texture awaits GPU upload and binding.
    #[cfg(feature = "2d")]
    #[must_use]
    pub fn has_pending_texture_paths(&self) -> bool {
        !self.pending_texture_paths.is_empty()
    }

    /// Drains all queued `(texture_guid, virtual_path)` entries awaiting GPU upload.
    #[cfg(feature = "2d")]
    pub fn drain_pending_texture_paths(&mut self) -> Vec<(u128, String)> {
        self.pending_texture_paths.drain().collect()
    }

    /// Registers a reusable [`Skeleton2D`] hierarchy under its persistent `u128` asset GUID.
    #[cfg(feature = "2d")]
    pub fn register_skeleton_2d(&mut self, skeleton_guid: u128, skeleton: Skeleton2D) {
        self.skeletons_2d.insert(skeleton_guid, Arc::new(skeleton));
    }

    /// Registers compiled 2D skeletal animation clips and optional bone masks for `controller_guid`.
    ///
    /// Unregistered `controller_guid` entries are ignored without panicking.
    #[cfg(feature = "2d")]
    pub fn register_skeletal_clips_2d(
        &mut self,
        controller_guid: AssetGuid,
        clips: &[SkeletalClip2DAsset],
        masks: Vec<BoneMask2D>,
    ) {
        let Some(reg) = self.controllers.get(&controller_guid) else {
            return;
        };
        let lib = SkeletalClipLibrary2D::from_controller(&reg.compiled, clips, masks);
        self.skeletal_clips_2d.insert(controller_guid, lib);
    }

    /// Registers a triangulated [`SpriteMesh2D`] asset under its persistent `u128` asset GUID.
    #[cfg(feature = "2d")]
    pub fn register_sprite_mesh_2d(&mut self, mesh_guid: u128, mesh: SpriteMesh2D) {
        self.meshes_2d.insert(mesh_guid, Arc::new(mesh));
    }

    /// Resolves a registered controller bundle.
    #[must_use]
    pub fn controller(&self, guid: AssetGuid) -> Option<&RegisteredController> {
        self.controllers.get(&guid)
    }

    /// Resolves an override table if present, otherwise returns `None`.
    #[must_use]
    pub fn override_table(&self, guid: Option<AssetGuid>) -> Option<&CompiledClipOverrideTable> {
        guid.and_then(|g| self.overrides.get(&g))
    }

    /// Resolves a [`MontageId`] by script-supplied name.
    #[must_use]
    pub fn find_montage_id(&self, name: &str) -> Option<MontageId> {
        self.montage_by_name.get(name).copied()
    }

    /// Returns all registered compiled montages indexed by [`MontageId`].
    #[must_use]
    pub fn montages(&self) -> &[CompiledMontage] {
        &self.montages
    }

    /// Resolves a 2D sprite clip library bound to `controller_guid`.
    #[cfg(feature = "2d")]
    #[must_use]
    pub fn sprite_library(&self, controller_guid: AssetGuid) -> Option<&SpriteClipLibrary> {
        self.sprite_libraries.get(&controller_guid)
    }

    /// Resolves a GPU texture handle mapped from `texture_guid`.
    #[cfg(feature = "2d")]
    #[must_use]
    pub fn texture_handle(&self, texture_guid: u128) -> Option<ae_plugin_api::AssetHandle> {
        self.texture_handles.get(&texture_guid).copied()
    }

    /// Resolves a registered 2D skeletal hierarchy asset by GUID.
    #[cfg(feature = "2d")]
    #[must_use]
    pub fn skeleton_2d(&self, skeleton_guid: u128) -> Option<&Arc<Skeleton2D>> {
        self.skeletons_2d.get(&skeleton_guid)
    }

    /// Resolves a registered 2D skeletal clip library bound to `controller_guid`.
    #[cfg(feature = "2d")]
    #[must_use]
    pub fn skeletal_library_2d(
        &self,
        controller_guid: AssetGuid,
    ) -> Option<&SkeletalClipLibrary2D> {
        self.skeletal_clips_2d.get(&controller_guid)
    }

    /// Resolves a registered triangulated 2D mesh asset by GUID.
    #[cfg(feature = "2d")]
    #[must_use]
    pub fn sprite_mesh_2d(&self, mesh_guid: u128) -> Option<&Arc<SpriteMesh2D>> {
        self.meshes_2d.get(&mesh_guid)
    }

    /// Clears transient registered assets while keeping container allocations when resetting worlds.
    pub fn clear(&mut self) {
        self.controllers.clear();
        self.overrides.clear();
        self.montages.clear();
        self.montage_by_name.clear();
        self.clip_root_motion.clear();
        self.clips_3d.clear();
        self.masks_3d.clear();
        self.blend_profiles_3d.clear();
        self.morph_counts.clear();
        self.pose_graphs.clear();
        #[cfg(feature = "2d")]
        {
            self.sprite_libraries.clear();
            self.texture_handles.clear();
            self.pending_texture_paths.clear();
            self.skeletons_2d.clear();
            self.skeletal_clips_2d.clear();
            self.meshes_2d.clear();
        }
    }
}

impl ClipAssetLookup for AnimatorAssetStore {
    fn resolve_clip(&self, asset_guid: u64) -> Option<&AnimationClipAsset> {
        self.clips_3d.get(&asset_guid)
    }
}

impl ControllerNameTable {
    /// Looks up a dense [`ParamId`]'s name if indexed.
    #[must_use]
    pub fn param_name(&self, id: ParamId) -> Option<&str> {
        id.index()
            .and_then(|i| self.param_names.get(i))
            .map(String::as_str)
    }

    /// Resolves an event name by compiled [`EventId`] (`""` when unregistered).
    #[must_use]
    pub fn event_name(&self, id: EventId) -> &str {
        self.event_names.get(&id).map_or("", String::as_str)
    }

    /// Resolves a curve name by compiled [`CurveId`].
    #[must_use]
    pub fn curve_name(&self, id: CurveId) -> Option<&str> {
        self.curve_names.get(&id).map(String::as_str)
    }
}

fn build_name_table(
    asset: &AnimatorControllerAsset,
    compiled: &CompiledAnimatorController,
) -> ControllerNameTable {
    let mut table = ControllerNameTable {
        param_names: vec![String::new(); compiled.parameters.len()],
        ..Default::default()
    };

    for param in &asset.parameters {
        if let Some(id) = compiled.find_param_by_guid(param.guid)
            && let Some(slot) = id.index().and_then(|i| table.param_names.get_mut(i))
        {
            *slot = param.name.clone();
        }
    }

    for (guid, name) in &asset.curve_names {
        if let Some(id) = compiled
            .curve_guid_map
            .binary_search_by_key(guid, |(g, _)| *g)
            .ok()
            .map(|i| compiled.curve_guid_map[i].1)
        {
            table.curve_names.insert(id, name.clone());
        }
    }

    for machine in &asset.state_machines {
        for state in &machine.states {
            table
                .state_names_by_guid
                .insert(state.guid, state.name.clone());
            for ev in &state.events {
                if let Some(id) = compiled.find_event_by_name(&ev.name) {
                    table.event_names.insert(id, ev.name.clone());
                }
            }
            for win in &state.event_windows {
                if let Some(id) = compiled.find_event_by_name(&win.name) {
                    table.event_names.insert(id, win.name.clone());
                }
            }
            for curve in &state.curves {
                if let Some(id) = compiled.find_curve_by_name(&curve.name) {
                    table.curve_names.insert(id, curve.name.clone());
                }
            }
            if let Some(ref target) = state.warp_target
                && let Some(id) = compiled.find_warp_target_by_name(target)
            {
                table.warp_names.insert(id, target.clone());
            }
            for warp in &state.warp_windows {
                if let Some(id) = compiled.find_warp_target_by_name(&warp.target_name) {
                    table.warp_names.insert(id, warp.target_name.clone());
                }
            }
        }
    }

    for (layer_idx, layer) in compiled.layers.iter().enumerate() {
        let Some(machine) = layer
            .root_machine
            .index()
            .and_then(|i| compiled.state_machines.get(i))
        else {
            continue;
        };
        for (state_idx, state) in machine.states.iter().enumerate() {
            if let Some(name) = table.state_names_by_guid.get(&state.guid).cloned() {
                table
                    .root_state_names
                    .insert((LayerId(layer_idx as u32), StateId(state_idx as u32)), name);
            }
        }
    }

    table
}

fn record_montage_names(
    asset: &MontageAsset,
    compiled: &CompiledAnimatorController,
    names: &mut ControllerNameTable,
) {
    for ev in &asset.events {
        let id = compiled.find_event_by_name(&ev.name).unwrap_or_else(|| {
            let raw = if ev.guid.is_valid() {
                ev.guid.0
            } else {
                stable_guid_from_bytes(ev.name.as_bytes())
            };
            EventId((raw & 0xFFFF_FFFF) as u32)
        });
        names.event_names.insert(id, ev.name.clone());
    }
    for win in &asset.event_windows {
        let id = compiled.find_event_by_name(&win.name).unwrap_or_else(|| {
            let raw = if win.guid.is_valid() {
                win.guid.0
            } else {
                stable_guid_from_bytes(win.name.as_bytes())
            };
            EventId((raw & 0xFFFF_FFFF) as u32)
        });
        names.event_names.insert(id, win.name.clone());
    }
    for curve in &asset.curves {
        let id = compiled.find_curve_by_name(&curve.name).unwrap_or_else(|| {
            CurveId((stable_guid_from_bytes(curve.name.as_bytes()) & 0xFFFF_FFFF) as u32)
        });
        names.curve_names.insert(id, curve.name.clone());
    }
    for warp in &asset.warp_windows {
        let id = compiled
            .find_warp_target_by_name(&warp.target_name)
            .unwrap_or_else(|| {
                WarpTargetId(
                    (stable_guid_from_bytes(warp.target_name.as_bytes()) & 0xFFFF_FFFF) as u32,
                )
            });
        names.warp_names.insert(id, warp.target_name.clone());
    }
}
