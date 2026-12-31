// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical end-of-frame scene transition executor implementing verification-before-teardown,
//! `StagingAssetPins` + preload-guard handoff, Intermediate Gates 1 & 2, hook re-entrancy
//! deferral, selective subsystem pruning, camera hygiene, and `TransitionScene` chaining.

use super::manager::SceneRuntimeManager;
use super::ops::{
    handle_set_active_scene, handle_unload_command, record_failure, try_apply_session_command,
};
use super::preload_dispatch::{
    LoadDispatchArgs, PendingActivation, handle_load_command, poll_in_flight_jobs,
};
use super::types::{
    LoadedSceneInfo, SceneCommand, SceneErrorCode, SceneLifecycleEvent, SceneOpState,
};
use crate::render_host::RenderHost;
use ae_camera::Camera;
use ae_ecs::{Entity, World};
use ae_physics::PhysicsWorld;
use ae_plugin_api::{
    CameraRig, Position, SceneEnvironmentSettings, SceneHandle, SceneLoadMode, SceneOpId,
};
use ae_renderer::asset::AssetManager;
use ae_scene::{
    RuntimeStreamingManager, SceneDespawnTarget, StagedGpuUploadQueue,
    move_entity_subtree_to_scene, set_persist_across_scenes_subtree,
    spawn_scene_records_scoped_with_binder,
};
use ae_transform::update_hierarchy_transforms;
use ae_world::{SceneAssetBinding, SceneTarget, VfsProvider};
use std::collections::VecDeque;

/// Maximum simulation delta time allowed on the very first frame after scene activation (`1/60s`).
pub const POST_TRANSITION_MAX_DT: f32 = 1.0 / 60.0;

/// Summary returned by [`flush_scene_transitions`] and [`flush_scene_transitions_headless`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SceneFlushReport {
    /// Number of scene loads activated this frame.
    pub scenes_activated: usize,
    /// Number of scenes unloaded this frame.
    pub scenes_unloaded: usize,
    /// Number of operations that failed safely without tearing down the live scene.
    pub ops_failed: usize,
    /// Number of entities despawned across teardowns.
    pub entities_despawned: usize,
    /// Number of entities spawned across activations.
    pub entities_spawned: usize,
    /// `true` when post-transition first-frame `dt` clamp was requested.
    pub post_transition_dt_clamp: bool,
    /// `true` when a live camera entity was bound or safe fallback camera retained.
    pub camera_bound: bool,
}

/// Live subsystem context passed to [`flush_scene_transitions`].
pub struct SceneFlushContext<'a> {
    /// Active ECS world.
    pub world: &'a mut World,
    /// Active rendering host (provides `asset_manager`, `render_state`, `camera`, env/dimension sync).
    pub render: &'a mut RenderHost,
    /// Optional ECS resources map updated when syncing 2D physics gravity.
    pub resources: Option<&'a mut ae_core::Resources>,
    /// Optional 3D physics world pruned incrementally on unload.
    pub physics_world: Option<&'a mut PhysicsWorld>,
    /// Optional 2D physics runtime pruned incrementally on unload.
    #[cfg(feature = "2d")]
    pub physics_2d: Option<&'a mut crate::physics_2d::Physics2DRuntimeState>,
    /// Spatial audio manager pruned selectively on unload (preserving persistent BGM).
    pub audio_manager: &'a mut ae_audio::AudioManager,
    /// Audio channel script bridge refreshed after selective prune.
    pub audio_bridge: &'a mut crate::simulation_host::audio_bridge::AudioScriptBridge,
    /// Line scripting bridge whose pending bakes are pruned for despawned entities.
    pub line_bridge: &'a mut crate::simulation_host::line::LineScriptBridge,
    /// Runtime Play-mode UI state pruned selectively on unload (preserving persistent HUD/loading screen).
    #[cfg(feature = "ui")]
    pub ui_runtime: &'a mut crate::simulation_host::ui::UiRuntimeState,
}

/// Adapter traits keeping the canonical executor shared identically between live GPU frames and
/// deterministic headless unit tests without duplicating transition ordering logic.
pub trait SceneFlushHooks {
    /// Dispatches a canonical lifecycle event; may enqueue re-entrant commands onto `manager`.
    fn on_event(
        &mut self,
        manager: &mut SceneRuntimeManager,
        world: &mut World,
        event: SceneLifecycleEvent,
    );
    /// Synchronizes dimension mode (`is_2d`, `cell_size`).
    fn sync_dimension(&mut self, is_2d: bool, cell_size: f32);
    /// Applies active-scene atmosphere, lighting, fog, and post-processing settings.
    fn apply_environment(&mut self, env: &SceneEnvironmentSettings);
    /// Incrementally prunes physics, audio, UI, and line subsystems after `despawn_scene_entities`.
    fn prune_subsystems(&mut self, world: &World, despawned: &[Entity]);
    /// Updates 2D/3D physics gravity vectors from the newly active scene's environment snapshot.
    fn apply_gravity(&mut self, env: &SceneEnvironmentSettings);
    /// Optional camera synchronization hook invoked immediately after transform update.
    fn bind_camera(&mut self, world: &World) -> bool;
    /// Optional GPU upload step for `StagedGpuUploadQueue`; returns `true` when complete.
    fn step_upload_queue(
        &mut self,
        queue: &mut StagedGpuUploadQueue,
        assets: &mut AssetManager,
    ) -> bool;
    /// Binds a `SceneAssetBinding` onto a newly spawned entity.
    fn bind_entity_asset(
        &mut self,
        world: &mut World,
        assets: &mut AssetManager,
        entity: Entity,
        binding: &SceneAssetBinding,
    );
}

struct LiveFlushAdapter<'a, 'b, F> {
    render: &'a mut RenderHost,
    resources: Option<&'a mut ae_core::Resources>,
    physics_world: Option<&'a mut PhysicsWorld>,
    #[cfg(feature = "2d")]
    physics_2d: Option<&'a mut crate::physics_2d::Physics2DRuntimeState>,
    audio_manager: &'a mut ae_audio::AudioManager,
    audio_bridge: &'a mut crate::simulation_host::audio_bridge::AudioScriptBridge,
    line_bridge: &'a mut crate::simulation_host::line::LineScriptBridge,
    #[cfg(feature = "ui")]
    ui_runtime: &'a mut crate::simulation_host::ui::UiRuntimeState,
    vfs: Option<&'a dyn VfsProvider>,
    event_cb: &'b mut F,
    extensions: &'a mut ae_scripting::ExtensionReadRegistry,
}

impl<F> SceneFlushHooks for LiveFlushAdapter<'_, '_, F>
where
    F: FnMut(
        &mut SceneRuntimeManager,
        &mut World,
        &mut ae_scripting::ExtensionReadRegistry,
        SceneLifecycleEvent,
    ),
{
    fn on_event(
        &mut self,
        manager: &mut SceneRuntimeManager,
        world: &mut World,
        event: SceneLifecycleEvent,
    ) {
        // Ensure newly spawned 2D bodies and UI state are visible in script read caches before
        // `on_awake` / `on_scene_loaded` / `on_start` execute (e.g. `get_position_2d(self)`).
        if matches!(event, SceneLifecycleEvent::Awake { .. }) {
            #[cfg(feature = "2d")]
            if self.render.is_2d()
                && let Some(ref mut p2d) = self.physics_2d
            {
                p2d.sync_dirty_edit(world);
                let cache = self
                    .extensions
                    .get_or_default_mut::<ae_scripting::Physics2DReadCache>();
                p2d.populate_read_cache(world, cache);
            }
            #[cfg(feature = "ui")]
            {
                let cache = self
                    .extensions
                    .get_or_default_mut::<ae_scripting::UiReadCache>();
                crate::simulation_host::ui::populate_ui_read_cache(world, self.ui_runtime, cache);
            }
        }
        (self.event_cb)(manager, world, self.extensions, event);
    }

    fn sync_dimension(&mut self, is_2d: bool, cell_size: f32) {
        let _ = self.render.set_dimension_mode(is_2d, cell_size);
    }

    fn apply_environment(&mut self, env: &SceneEnvironmentSettings) {
        self.render.apply_scene_environment(env);
    }

    fn prune_subsystems(&mut self, world: &World, despawned: &[Entity]) {
        let _ =
            self.audio_bridge
                .prune_despawned_entities(self.audio_manager, world, self.extensions);
        let _ = self.line_bridge.prune_despawned_entities(world);
        #[cfg(feature = "ui")]
        let _ = self.ui_runtime.prune_despawned_entities(world);
        if let Some(ref mut pw) = self.physics_world {
            let _ = pw.remove_despawned_entities(despawned);
        }
        #[cfg(feature = "2d")]
        if let Some(ref mut p2d) = self.physics_2d {
            let _ = p2d.remove_despawned_entities(despawned);
        }
    }

    fn apply_gravity(&mut self, env: &SceneEnvironmentSettings) {
        let clean = env.sanitized();
        if let Some(ref mut pw) = self.physics_world {
            pw.gravity = ae_physics::glam::Vec3::from_array(clean.gravity_3d);
        }
        #[cfg(feature = "2d")]
        if let Some(ref mut p2d) = self.physics_2d {
            p2d.set_gravity(clean.gravity_2d, self.resources.as_deref_mut());
        }
    }

    fn bind_camera(&mut self, world: &World) -> bool {
        let is_2d = self.render.is_2d();
        sync_camera_from_world(world, &mut self.render.camera, is_2d)
    }

    fn step_upload_queue(
        &mut self,
        queue: &mut StagedGpuUploadQueue,
        assets: &mut AssetManager,
    ) -> bool {
        queue
            .step_on_gpu(&self.render.render_state, assets)
            .complete
    }

    fn bind_entity_asset(
        &mut self,
        world: &mut World,
        assets: &mut AssetManager,
        entity: Entity,
        binding: &SceneAssetBinding,
    ) {
        ae_scene::bind_entity_assets_from_binding(
            world,
            &self.render.render_state,
            assets,
            self.vfs,
            entity,
            binding,
        );
    }
}

/// Ensures `camera` tracks a live active `CameraRig` entity in `world`, or keeps a finite safe
/// fallback pose without producing a 1-frame flicker when an old scene camera was despawned.
pub(crate) fn sync_camera_from_world(world: &World, camera: &mut Camera, is_2d: bool) -> bool {
    let mut active_rig: Option<(Position, CameraRig)> = None;
    for (_, (pos, rig)) in world.query::<(Entity, (&Position, &CameraRig))>().iter() {
        if rig.is_active {
            active_rig = Some((*pos, *rig));
            break;
        }
    }
    if let Some((pos, rig)) = active_rig
        && pos.x.is_finite()
        && pos.y.is_finite()
        && pos.z.is_finite()
    {
        camera.target = cgmath::Point3::new(pos.x, pos.y, pos.z);
        if is_2d {
            camera.position = cgmath::Point3::new(pos.x, pos.y, camera.position.z.max(1.0));
        } else {
            let dist = if rig.arm_distance.is_finite() && rig.arm_distance > 0.1 {
                rig.arm_distance
            } else {
                8.0
            };
            let pitch = camera.pitch.0.clamp(-1.4, 1.4);
            let yaw = camera.yaw.0;
            let offset = cgmath::Vector3::new(
                dist * pitch.cos() * yaw.cos(),
                dist * (-pitch.sin()),
                dist * pitch.cos() * yaw.sin(),
            );
            camera.position = camera.target - offset;
        }
        return true;
    }
    // Safe fallback: sanitize non-finite coordinates so rendering always remains valid.
    if !camera.position.x.is_finite()
        || !camera.position.y.is_finite()
        || !camera.position.z.is_finite()
    {
        camera.position = if is_2d {
            cgmath::Point3::new(0.0, 0.0, 10.0)
        } else {
            cgmath::Point3::new(0.0, 5.0, 12.0)
        };
        camera.target = cgmath::Point3::new(0.0, 0.0, 0.0);
    }
    false
}

/// Flushes pending commands and advances active async scene preloads/uploads using the live
/// engine context and lifecycle callback `on_event`.
///
/// Takes an O(1), zero-allocation early exit when no commands or in-flight jobs exist.
pub fn flush_scene_transitions<F>(
    manager: &mut SceneRuntimeManager,
    ctx: &mut SceneFlushContext<'_>,
    extensions: &mut ae_scripting::ExtensionReadRegistry,
    on_event: &mut F,
) -> SceneFlushReport
where
    F: FnMut(
        &mut SceneRuntimeManager,
        &mut World,
        &mut ae_scripting::ExtensionReadRegistry,
        SceneLifecycleEvent,
    ),
{
    if !manager.has_pending_work() {
        return SceneFlushReport::default();
    }
    let world = &mut *ctx.world;
    let vfs_arc = manager.vfs.clone();
    let mut adapter = LiveFlushAdapter {
        render: ctx.render,
        resources: ctx.resources.as_deref_mut(),
        physics_world: ctx.physics_world.as_deref_mut(),
        #[cfg(feature = "2d")]
        physics_2d: ctx.physics_2d.as_deref_mut(),
        audio_manager: ctx.audio_manager,
        audio_bridge: ctx.audio_bridge,
        line_bridge: ctx.line_bridge,
        #[cfg(feature = "ui")]
        ui_runtime: ctx.ui_runtime,
        vfs: vfs_arc.as_deref(),
        event_cb: on_event,
        extensions,
    };
    flush_scene_transitions_headless_inner(manager, world, &mut adapter)
}

/// Headless entrypoint driving the exact same canonical transition executor with injectable
/// [`SceneFlushHooks`] and an external [`AssetManager`] (for deterministic unit tests).
pub fn flush_scene_transitions_headless<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut H,
) -> SceneFlushReport {
    if !manager.has_pending_work() {
        return SceneFlushReport::default();
    }
    flush_with_assets(manager, world, assets, hooks)
}

fn flush_scene_transitions_headless_inner<F>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    adapter: &mut LiveFlushAdapter<'_, '_, F>,
) -> SceneFlushReport
where
    F: FnMut(
        &mut SceneRuntimeManager,
        &mut World,
        &mut ae_scripting::ExtensionReadRegistry,
        SceneLifecycleEvent,
    ),
{
    let mut assets = std::mem::take(&mut adapter.render.asset_manager);
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        flush_with_assets(manager, world, &mut assets, adapter)
    }));
    adapter.render.asset_manager = assets;
    match outcome {
        Ok(report) => report,
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

fn flush_with_assets<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut H,
) -> SceneFlushReport {
    let mut report = SceneFlushReport::default();

    // Move previously deferred re-entrant commands ahead of newly queued commands.
    let mut work: VecDeque<SceneCommand> = std::mem::take(&mut manager.deferred_commands);
    work.append(&mut manager.pending_commands);

    // Step 1: Process non-activation control commands first (session, cancel, activation gates).
    let mut deferred_structural = VecDeque::new();
    let mut cancelled_queued_ops: Vec<SceneOpId> = Vec::new();
    while let Some(cmd) = work.pop_front() {
        let cmd = match try_apply_session_command(manager, cmd) {
            Ok(()) => continue,
            Err(other) => other,
        };
        match cmd {
            SceneCommand::SetAllowActivation { op_id, allow } => {
                if let Some(rec) = manager.ops.get_mut(&op_id)
                    && rec.state.is_active()
                {
                    rec.allow_activation = allow;
                }
            }
            SceneCommand::CancelOp { op_id } => {
                cancelled_queued_ops.push(op_id);
                manager.cancel_op(op_id, assets);
            }
            other => deferred_structural.push_back(other),
        }
    }

    // Apply same-frame CancelOp and last-Single-wins BEFORE polling/activating in-flight jobs.
    if !cancelled_queued_ops.is_empty() {
        deferred_structural.retain(|cmd| match cmd {
            SceneCommand::Load { op_id, .. } | SceneCommand::Reload { op_id, .. }
                if cancelled_queued_ops.contains(op_id) =>
            {
                if let Some(rec) = manager.ops.get_mut(op_id) {
                    rec.state = SceneOpState::Cancelled;
                    rec.error_code = Some(SceneErrorCode::Cancelled);
                }
                false
            }
            _ => true,
        });
    }
    let last_single_idx = deferred_structural.iter().rposition(|cmd| {
        matches!(
            cmd,
            SceneCommand::Load {
                mode: SceneLoadMode::Single,
                ..
            } | SceneCommand::Reload { .. }
        )
    });
    if let Some(keep_idx) = last_single_idx {
        let keep_op = match &deferred_structural[keep_idx] {
            SceneCommand::Load { op_id, .. } | SceneCommand::Reload { op_id, .. } => *op_id,
            _ => ae_plugin_api::SceneOpId::INVALID,
        };
        // Preempt all existing in-flight Single jobs BEFORE Step 2 poll/activate runs.
        manager.cancel_other_single_ops(keep_op, assets);
        let mut idx = 0usize;
        deferred_structural.retain(|cmd| {
            let is_earlier_single = idx < keep_idx
                && matches!(
                    cmd,
                    SceneCommand::Load {
                        mode: SceneLoadMode::Single,
                        ..
                    } | SceneCommand::Reload { .. }
                );
            idx += 1;
            if is_earlier_single {
                if let SceneCommand::Load { op_id, mode, .. } = cmd {
                    manager.record_cancelled_op(*op_id, *mode);
                } else if let SceneCommand::Reload { op_id, .. } = cmd {
                    manager.record_cancelled_op(*op_id, SceneLoadMode::Single);
                }
                false
            } else {
                true
            }
        });
    }

    // Step 2: Poll in-flight background preloads -> pin immediately & flush deferred evictions
    // even when `allow_scene_activation == false`.
    let mut ready_to_activate = Vec::new();
    poll_in_flight_jobs(
        manager,
        world,
        assets,
        hooks,
        &mut report,
        &mut ready_to_activate,
    );

    // Step 3: Execute ready async activations.
    for activation in ready_to_activate {
        activate_payload(manager, world, assets, hooks, activation, &mut report);
    }

    // Step 4: Execute structural commands queued this frame.
    while let Some(cmd) = deferred_structural.pop_front() {
        match cmd {
            SceneCommand::Load {
                op_id,
                target,
                mode,
                async_preload,
                allow_activation,
                use_transition_scene,
            } => {
                handle_load_command(
                    manager,
                    world,
                    assets,
                    hooks,
                    LoadDispatchArgs {
                        op_id,
                        target,
                        mode,
                        async_preload,
                        allow_activation,
                        use_transition_scene,
                    },
                    &mut report,
                );
            }
            SceneCommand::Reload {
                op_id,
                async_preload,
                allow_activation,
            } => {
                let Some(active_info) = manager.loaded_scenes.get(&manager.active_scene) else {
                    record_failure(
                        manager,
                        world,
                        hooks,
                        op_id,
                        String::new(),
                        SceneErrorCode::SceneNotLoaded,
                        &mut report,
                    );
                    continue;
                };
                let target = SceneTarget::ByPath(active_info.path.clone());
                handle_load_command(
                    manager,
                    world,
                    assets,
                    hooks,
                    LoadDispatchArgs {
                        op_id,
                        target,
                        mode: SceneLoadMode::Single,
                        async_preload,
                        allow_activation,
                        use_transition_scene: false,
                    },
                    &mut report,
                );
            }
            SceneCommand::Unload {
                op_id,
                scene_handle,
            } => {
                handle_unload_command(
                    manager,
                    world,
                    assets,
                    hooks,
                    op_id,
                    scene_handle,
                    &mut report,
                );
            }
            SceneCommand::SetActiveScene { scene_handle } => {
                handle_set_active_scene(manager, world, hooks, scene_handle);
            }
            SceneCommand::SetPersistAcrossScenes {
                entity,
                persist,
                policy,
            } => {
                let fallback = manager.active_scene;
                let _ = set_persist_across_scenes_subtree(world, entity, persist, policy, fallback);
            }
            SceneCommand::MoveEntityToScene {
                entity,
                target_scene,
            } if target_scene == SceneHandle::PERSISTENT
                || manager.loaded_scenes.contains_key(&target_scene) =>
            {
                let _ = move_entity_subtree_to_scene(world, entity, target_scene);
            }
            _ => {}
        }
    }

    // Step 5: Final snapshot synchronization.
    manager.refresh_snapshot();
    report
}

pub(super) fn activate_payload<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut H,
    activation: PendingActivation,
    report: &mut SceneFlushReport,
) {
    let PendingActivation {
        op_id,
        payload,
        mut staging_pins,
        transition_final,
    } = activation;
    let (mode, target_path, target_name, is_transition_stage) = match manager.ops.get(&op_id) {
        Some(r) => (
            r.mode,
            r.target_path.clone(),
            r.target_name.clone(),
            r.is_transition_stage,
        ),
        None => {
            staging_pins.release_all(assets);
            return;
        }
    };

    let Some(new_handle) = manager.allocator.allocate_scene_handle() else {
        staging_pins.release_all(assets);
        record_failure(
            manager,
            world,
            hooks,
            op_id,
            target_path,
            SceneErrorCode::QuotaExceeded,
            report,
        );
        return;
    };

    let prev_active = manager.active_scene;
    manager.in_transition_hooks = true;

    // (a)–(d) Shared canonical teardown (`Unloading` -> `Destroy` -> Gate 1 -> prune -> `Unloaded`).
    if mode == SceneLoadMode::Single {
        let unload_list: Vec<(SceneHandle, String)> = manager
            .loaded_scenes
            .values()
            .map(|info| (info.handle, info.name.clone()))
            .collect();
        let _ = super::ops::execute_scene_teardown(
            manager,
            world,
            assets,
            hooks,
            unload_list,
            SceneDespawnTarget::AllNonPersistent,
            report,
        );
    }

    // (e) Dimension, environment, gravity & double-buffered `travel_params` sync.
    if mode == SceneLoadMode::Single {
        hooks.sync_dimension(payload.is_2d, payload.cell_size);
        hooks.apply_environment(&payload.environment);
        hooks.apply_gravity(&payload.environment);
        // Preserve `pending_travel_params` across intermediate `TransitionScene`!
        if !is_transition_stage {
            manager.session.commit_travel_params();
        }
    }

    // (f) Scoped spawn + per-scene streaming manager + transform/camera hygiene.
    let spawn_report = spawn_scene_records_scoped_with_binder(
        new_handle,
        payload.entities,
        assets,
        world,
        |w, a, e, b| hooks.bind_entity_asset(w, a, e, b),
    );
    report.entities_spawned += spawn_report.spawned_entities.len();

    if payload.is_partitioned
        && let Some(vfs) = manager.vfs.clone()
    {
        let world_dir = target_path
            .rsplit_once('/')
            .map(|(dir, _)| dir)
            .unwrap_or("");
        let scoped_vfs: std::sync::Arc<dyn ae_world::VfsProvider> =
            std::sync::Arc::new(ae_world::SubdirVfsProvider::new(vfs, world_dir));
        let initial_cells = payload.available_cells.clone();
        let mut mgr = RuntimeStreamingManager::new(
            scoped_vfs,
            payload.cell_size,
            2,
            3,
            payload.available_cells,
        );
        mgr.set_scene_handle(new_handle);
        mgr.seed_loaded_world(initial_cells, world);
        manager.streaming_managers.insert(new_handle, mgr);
    }

    update_hierarchy_transforms(world);
    report.camera_bound = hooks.bind_camera(world);

    let set_active = mode == SceneLoadMode::Single || !manager.active_scene.is_valid();
    if set_active {
        for info in manager.loaded_scenes.values_mut() {
            info.is_active = false;
        }
        manager.active_scene = new_handle;
    }
    manager.loaded_scenes.insert(
        new_handle,
        LoadedSceneInfo {
            handle: new_handle,
            name: target_name.clone(),
            path: target_path,
            world_guid: payload.world_guid,
            is_2d: payload.is_2d,
            is_active: set_active,
            is_partitioned: payload.is_partitioned,
            cell_size: payload.cell_size,
            entity_count: spawn_report.spawned_entities.len(),
            environment: payload.environment,
        },
    );

    if let Some(rec) = manager.ops.get_mut(&op_id) {
        if transition_final.is_some() {
            rec.state = SceneOpState::Pending;
            rec.progress = 0.50;
            rec.scene_handle = new_handle;
            rec.is_transition_stage = true;
        } else {
            rec.state = SceneOpState::Completed;
            rec.progress = 1.0;
            rec.scene_handle = new_handle;
            rec.is_transition_stage = false;
        }
    }

    // (g) Release staging pins (net refcount delta = 0) + Intermediate Gate 2 cache sync.
    staging_pins.release_all(assets);
    manager.refresh_snapshot();

    // (h) `on_awake` -> (i) `on_scene_loaded` -> (j) `on_active_scene_changed` -> (k) `on_start`.
    if !spawn_report.spawned_entities.is_empty() {
        hooks.on_event(
            manager,
            world,
            SceneLifecycleEvent::Awake {
                entities: spawn_report.spawned_entities.clone(),
            },
        );
    }
    hooks.on_event(
        manager,
        world,
        SceneLifecycleEvent::Loaded {
            handle: new_handle,
            name: target_name,
            mode,
        },
    );
    if set_active && prev_active != new_handle {
        hooks.on_event(
            manager,
            world,
            SceneLifecycleEvent::ActiveSceneChanged {
                prev: prev_active,
                next: new_handle,
            },
        );
    }
    if !spawn_report.spawned_entities.is_empty() {
        hooks.on_event(
            manager,
            world,
            SceneLifecycleEvent::Start {
                entities: spawn_report.spawned_entities,
            },
        );
    }

    // (l) Clamp dt on the very first post-transition frame for Single replacements.
    if mode == SceneLoadMode::Single {
        manager.post_transition_dt_clamp = true;
        report.post_transition_dt_clamp = true;
    }
    report.scenes_activated += 1;
    manager.in_transition_hooks = false;

    // If this was the intermediate `TransitionScene` stage, keep the caller's `op_id` and
    // `async_preload`/`allow_activation` settings when chaining final target `B`.
    if let Some((final_target, final_async, final_allow)) = transition_final {
        manager.deferred_commands.push_back(SceneCommand::Load {
            op_id,
            target: final_target,
            mode: SceneLoadMode::Single,
            async_preload: final_async,
            allow_activation: final_allow,
            use_transition_scene: false,
        });
    }
}
