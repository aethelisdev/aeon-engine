// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Single authoritative bridge wiring [`super::SceneRuntimeManager`] onto
//! [`ae_scripting::ScriptManager`], [`ae_scripting::SceneReadCache`], and [`ae_scripting::SceneScriptCommand`]
//! so desktop editor Play mode, standalone runtime, and Android share one identical lifecycle path.

use super::executor::{SceneFlushContext, SceneFlushReport, flush_scene_transitions};
use super::manager::InitialActiveWorldDesc;
use super::types::{SceneCommand, SceneLifecycleEvent};
use crate::core_world::CoreWorld;
use crate::render_host::RenderHost;
use crate::simulation_host::host::SimulationHost;
use ae_plugin_api::{EntityGuid, SceneEnvironmentSettings, ScriptLanguageKind};
use ae_scripting::{SceneReadCache, SceneScriptCommand, SceneScriptEvent, ScriptTickInputs};
use ae_world::ProjectSceneManifest;

/// Borrowed subsystem context passed to [`handle_scene_lifecycle_event`] (avoids >7 args).
struct LifecycleDispatchCtx<'a> {
    world: &'a mut ae_ecs::World,
    ext: &'a mut ae_scripting::ExtensionReadRegistry,
    input: &'a ae_input::InputManager,
    event_bus: &'a mut ae_core::events::DynamicEventBus,
    active_vfs: Option<&'a dyn ae_world::VfsProvider>,
    dt: f32,
}

/// Routes a single canonical [`SceneLifecycleEvent`] onto `script_manager`, pruning despawned
/// script instances on [`SceneLifecycleEvent::Unloaded`] and keeping `SceneReadCache` synced.
///
/// Extracted as a cohesive helper to keep `step_scene_transitions` compact and directly unit-testable
/// without requiring a GPU `RenderHost`.
fn handle_scene_lifecycle_event(
    mgr: &mut super::manager::SceneRuntimeManager,
    script_manager: &mut ae_scripting::ScriptManager,
    ctx: LifecycleDispatchCtx<'_>,
    event: SceneLifecycleEvent,
) {
    let LifecycleDispatchCtx {
        world,
        ext,
        input,
        event_bus,
        active_vfs,
        dt,
    } = ctx;
    // Prune despawned script instances immediately after teardown (before `on_scene_unloaded`
    // hooks execute) so stale timers, signals, and property caches never leak.
    if matches!(event, SceneLifecycleEvent::Unloaded { .. }) {
        let _ = script_manager.prune_despawned_entities(world);
    }
    // Keep `SceneReadCache` synchronized before each hook phase so Gate 2 updates are
    // immediately visible inside `on_awake`, `on_scene_loaded`, and `on_start`.
    let cache = ext.get_or_default_mut::<SceneReadCache>();
    mgr.sync_to_read_cache(cache);
    std::mem::swap(script_manager.extensions_mut(), ext);

    let mut inputs = ScriptTickInputs {
        world,
        physics: None,
        input: Some(input),
        event_bus,
        platform: None,
    };
    match event {
        SceneLifecycleEvent::Unloading { handle, name } => {
            script_manager.dispatch_broadcast_extension_hook_with_flush(
                &mut inputs,
                &SceneScriptEvent::Unloading { handle, name },
                dt,
                false,
            );
        }
        SceneLifecycleEvent::Destroy { entities } => {
            script_manager.dispatch_destroy_hooks(&mut inputs, &entities, dt);
        }
        SceneLifecycleEvent::Unloaded { handle, name } => {
            script_manager.dispatch_broadcast_extension_hook_with_flush(
                &mut inputs,
                &SceneScriptEvent::Unloaded { handle, name },
                dt,
                false,
            );
        }
        SceneLifecycleEvent::Awake { entities } => {
            let mut loader = |path: &str, _lang: ScriptLanguageKind| -> Option<Vec<u8>> {
                active_vfs
                    .and_then(|v| v.read_bytes(path).ok())
                    .or_else(|| std::fs::read(path).ok())
            };
            script_manager.sync_and_dispatch_awake_hooks(&mut inputs, &entities, dt, &mut loader);
        }
        SceneLifecycleEvent::Loaded { handle, name, mode } => {
            script_manager.dispatch_broadcast_extension_hook_with_flush(
                &mut inputs,
                &SceneScriptEvent::Loaded { handle, name, mode },
                dt,
                true,
            );
        }
        SceneLifecycleEvent::ActiveSceneChanged { prev, next } => {
            script_manager.dispatch_broadcast_extension_hook_with_flush(
                &mut inputs,
                &SceneScriptEvent::ActiveSceneChanged { prev, next },
                dt,
                true,
            );
        }
        SceneLifecycleEvent::Start { entities } => {
            script_manager.dispatch_start_hooks_for_entities(&mut inputs, &entities, dt);
        }
        SceneLifecycleEvent::LoadFailed {
            op_id,
            target,
            error_code,
        } => {
            script_manager.dispatch_broadcast_extension_hook_with_flush(
                &mut inputs,
                &SceneScriptEvent::LoadFailed {
                    op_id,
                    target,
                    error_code,
                },
                dt,
                true,
            );
        }
    }

    // Route any `SceneScriptCommand` emitted by hooks straight back into `mgr`
    // (session mutations apply at Gate 1; structural commands defer to next frame).
    let cache_ref = script_manager
        .extensions_mut()
        .get_or_default_mut::<SceneReadCache>();
    mgr.absorb_script_op_id_floor(cache_ref);
    for raw in script_manager.drain_extension_commands::<SceneScriptCommand>() {
        if let Some(cmd) = SceneCommand::from_script_command(raw) {
            mgr.enqueue_command(cmd);
        }
    }
    std::mem::swap(script_manager.extensions_mut(), ext);
}

impl SimulationHost {
    /// Initializes [`Self::scene_manager`] from the currently loaded active world and optional
    /// `aeon_project.json` inside [`Self::active_vfs`], then synchronizes [`SceneReadCache`].
    pub fn init_scene_manager_from_vfs(
        &mut self,
        world: &ae_ecs::World,
        render: &RenderHost,
        world_path: &str,
        world_guid: EntityGuid,
        cell_size: f32,
        is_partitioned: bool,
    ) {
        let vfs = self.active_vfs.clone();
        let manifest = vfs
            .as_deref()
            .and_then(|v| v.read_bytes("aeon_project.json").ok())
            .and_then(
                |bytes| match ProjectSceneManifest::from_json_bytes(&bytes) {
                    Ok(m) => Some(m),
                    Err(err) => {
                        log::warn!("Ignoring invalid aeon_project.json scene manifest: {err}");
                        None
                    }
                },
            );
        let mut environment = render.active_environment.clone();
        if let Some(ref pw) = self.physics_world {
            environment.gravity_3d = pw.gravity.to_array();
        }
        #[cfg(feature = "2d")]
        {
            environment.gravity_2d = self.physics_2d.gravity();
        }
        let mut known_hashes = ae_scene::scene_component_registry().known_type_hashes();
        known_hashes.insert(ae_ecs::component_type_hash(
            ae_world::SCENE_ASSET_BINDING_TYPE,
        ));
        self.scene_manager
            .set_known_component_hashes(Some(known_hashes));
        if let Some(handle) = self
            .scene_manager
            .init_from_active_world(InitialActiveWorldDesc {
                vfs,
                manifest,
                world_path,
                world_guid,
                is_2d: render.is_2d(),
                cell_size,
                is_partitioned,
                entity_count: world.iter().count(),
                environment,
            })
            && let Some(ref mut streaming) = self.streaming
        {
            streaming.set_scene_handle(handle);
        }
        self.sync_scene_read_cache();
    }

    /// Pre-compiles unique enabled script modules referenced in `world` using `active_vfs` with
    /// filesystem fallback so entering Play mode does not stall on cold script compilation.
    pub fn prewarm_world_scripts(&mut self, world: &ae_ecs::World) {
        let start = std::time::Instant::now();
        let active_vfs = self.active_vfs.as_deref();
        let mut loader = |path: &str, _lang: ScriptLanguageKind| -> Option<Vec<u8>> {
            active_vfs
                .and_then(|v| v.read_bytes(path).ok())
                .or_else(|| std::fs::read(path).ok())
        };
        let count = self
            .script_manager
            .prewarm_world_scripts(world, &mut loader);
        if count > 0 {
            log::info!(
                "Prewarmed {count} script module(s) in {} ms",
                start.elapsed().as_millis()
            );
        }
    }

    /// Synchronizes [`ae_scripting::SceneReadCache`] inside `script_manager.extensions_mut()`
    /// with the latest snapshot and bidirectional monotonic `op_id` floor.
    pub fn sync_scene_read_cache(&mut self) {
        let cache = self
            .script_manager
            .extensions_mut()
            .get_or_default_mut::<SceneReadCache>();
        self.scene_manager.sync_to_read_cache(cache);
    }

    /// Drains queued [`SceneScriptCommand`] packets from `script_manager` into
    /// [`Self::scene_manager`], absorbing any script-allocated `op_id` floor first.
    pub fn drain_script_scene_commands(&mut self) {
        let cache = self
            .script_manager
            .extensions_mut()
            .get_or_default_mut::<SceneReadCache>();
        self.scene_manager.absorb_script_op_id_floor(cache);
        let cmds = self
            .script_manager
            .drain_extension_commands::<SceneScriptCommand>();
        for raw in cmds {
            if let Some(cmd) = SceneCommand::from_script_command(raw) {
                self.scene_manager.enqueue_command(cmd);
            }
        }
    }

    /// Drains script scene commands, executes the canonical end-of-frame scene transition
    /// executor, dispatches every lifecycle hook (`Unloading -> Destroy -> Unloaded -> Awake ->
    /// Loaded -> ActiveSceneChanged -> Start`) onto `script_manager`, and synchronizes
    /// [`SceneReadCache`].
    ///
    /// Returns immediately with zero allocations when no scene work or queued script scene
    /// commands are present.
    pub fn step_scene_transitions(
        &mut self,
        core: &mut CoreWorld,
        render: &mut RenderHost,
    ) -> SceneFlushReport {
        self.drain_script_scene_commands();
        if !self.scene_manager.has_pending_work() {
            return SceneFlushReport::default();
        }
        self.sync_scene_read_cache();

        // Temporarily move `scene_manager`, `script_manager`, and its `ExtensionReadRegistry`
        // out of `self` so hooks run with the real live caches (`SceneReadCache`, `AudioReadCache`,
        // etc.) and zero `RefCell` / cloning.
        let mut scene_manager = std::mem::take(&mut self.scene_manager);
        let mut script_manager = std::mem::take(&mut self.script_manager);
        let mut extensions = std::mem::take(script_manager.extensions_mut());
        let active_vfs = self.active_vfs.clone();
        let dt = core.time.delta_time;

        let mut on_event = |mgr: &mut super::manager::SceneRuntimeManager,
                            world: &mut ae_ecs::World,
                            ext: &mut ae_scripting::ExtensionReadRegistry,
                            event: SceneLifecycleEvent| {
            handle_scene_lifecycle_event(
                mgr,
                &mut script_manager,
                LifecycleDispatchCtx {
                    world,
                    ext,
                    input: &core.input,
                    event_bus: &mut core.event_bus,
                    active_vfs: active_vfs.as_deref(),
                    dt,
                },
                event,
            );
        };

        let mut physics_world = self.physics_world.take();
        #[cfg(feature = "2d")]
        let mut physics_2d = std::mem::take(&mut self.physics_2d);
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut ctx = SceneFlushContext {
                world: &mut core.world,
                render,
                resources: Some(&mut core.resources),
                physics_world: physics_world.as_mut(),
                #[cfg(feature = "2d")]
                physics_2d: Some(&mut physics_2d),
                audio_manager: &mut self.audio_manager,
                audio_bridge: &mut self.audio_bridge,
                line_bridge: &mut self.line_bridge,
                #[cfg(feature = "ui")]
                ui_runtime: &mut self.ui_runtime,
            };
            flush_scene_transitions(&mut scene_manager, &mut ctx, &mut extensions, &mut on_event)
        }));
        self.physics_world = physics_world;
        #[cfg(feature = "2d")]
        {
            self.physics_2d = physics_2d;
        }
        *script_manager.extensions_mut() = extensions;
        self.scene_manager = scene_manager;
        self.script_manager = script_manager;
        let report = match outcome {
            Ok(rep) => rep,
            Err(payload) => std::panic::resume_unwind(payload),
        };
        self.sync_scene_read_cache();
        if report.scenes_activated > 0 || report.scenes_unloaded > 0 {
            #[cfg(all(feature = "scripting", feature = "ui"))]
            self.ui_bridge.end_script_scope(
                &mut core.world,
                &mut self.ui_runtime,
                &mut self.script_manager,
                false,
            );
            self.audio_bridge.end_script_scope(
                &mut self.audio_manager,
                &mut self.script_manager,
                false,
            );
            self.sprite_bridge.end_script_scope(
                &mut core.world,
                self.active_vfs.as_ref(),
                &mut self.script_manager,
                false,
            );
            self.line_bridge
                .end_script_scope(&mut core.world, &mut self.script_manager);
            let anim_cmds = self
                .script_manager
                .drain_extension_commands::<ae_scripting::AnimatorScriptCommand>();
            if !anim_cmds.is_empty() {
                self.animator_pipeline
                    .apply_script_commands(&mut core.world, &anim_cmds);
            }
            #[cfg(feature = "2d")]
            if render.is_2d() {
                let settings = self.physics_2d.settings_from_core(core);
                self.physics_2d.flush_script_commands(
                    &mut core.world,
                    &settings,
                    &mut core.event_bus,
                    dt,
                    &mut self.script_manager,
                );
            }
        }
        self.script_manager.clear_frame_shadows();
        if report.scenes_activated > 0 || report.scenes_unloaded > 0 {
            self.physics_sync_dirty = true;
            if self.streaming.as_ref().is_some_and(|s| {
                s.scene_handle()
                    .is_none_or(|h| !self.scene_manager.loaded_scenes().contains_key(&h))
            }) {
                self.streaming = None;
            }
            if let Some(info) = self
                .scene_manager
                .scene_info(self.scene_manager.active_scene())
            {
                core.active_world_guid = info.world_guid;
                // Ensure `2D -> 3D` transitions materialize `PhysicsWorld` with the target
                // scene's `gravity_3d` immediately rather than falling back to default gravity.
                if !info.is_2d && self.physics_world.is_none() {
                    let mut pw = ae_physics::PhysicsWorld::new();
                    pw.gravity = ae_physics::glam::Vec3::from_array(info.environment.gravity_3d);
                    self.physics_world = Some(pw);
                }
            }
        }
        report
    }

    /// Returns the active scene's sanitized [`SceneEnvironmentSettings`] when initialized.
    #[must_use]
    pub fn active_scene_environment(&self) -> Option<&SceneEnvironmentSettings> {
        self.scene_manager
            .scene_info(self.scene_manager.active_scene())
            .map(|i| &i.environment)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::{PersistPolicy, SceneHandle, SceneLoadMode, SceneOpId};
    use ae_scripting::{ExtensionCommandQueue, SceneTargetRef, SessionValue};

    #[test]
    fn test_script_bridge_drains_commands_syncs_cache_and_aligns_op_id_floor() {
        let mut manager = super::super::manager::SceneRuntimeManager::new();
        let mut cache = SceneReadCache::new();
        let mut queue = ExtensionCommandQueue::new();
        let mut world = ae_ecs::World::new();
        let ent = world.spawn(());

        // Seed active scene directly on manager.
        let handle = manager
            .init_from_active_world(InitialActiveWorldDesc {
                vfs: None,
                manifest: None,
                world_path: "Content/Worlds/ep1.aeworld",
                world_guid: EntityGuid::from_raw(100),
                is_2d: true,
                cell_size: 128.0,
                is_partitioned: false,
                entity_count: 1,
                environment: SceneEnvironmentSettings::default(),
            })
            .expect("init active scene");
        assert_eq!(handle, SceneHandle(2));

        // Simulate script allocating op IDs higher than manager's initial floor.
        cache.raise_op_id_floor(10);
        let script_op = cache.allocate_op_id().expect("script op");
        assert_eq!(script_op, SceneOpId(10));

        // Push valid + invalid scene commands into ExtensionCommandQueue.
        queue.push(SceneScriptCommand::Load {
            op_id: script_op,
            target: SceneTargetRef::ByName("Episode2".to_owned()),
            mode: SceneLoadMode::Single,
            async_preload: true,
            allow_activation: false,
            use_transition_scene: false,
        });
        queue.push(SceneScriptCommand::SetPersistAcrossScenes {
            entity_bits: ent.to_bits().get(),
            persist: true,
            policy: PersistPolicy::UniqueBySourceGuid,
        });
        queue.push(SceneScriptCommand::Unload {
            op_id: SceneOpId(11),
            scene_handle: SceneHandle::PERSISTENT,
        });
        queue.push(SceneScriptCommand::SessionSet {
            key: "hp".to_owned(),
            value: SessionValue::Int(75),
        });

        manager.sync_to_read_cache(&mut cache);
        assert_eq!(cache.active_scene(), handle);
        assert_eq!(cache.active_name(), "ep1");
        assert!(manager.allocate_op_id().expect("host op").0 > script_op.0);

        let converted: Vec<SceneCommand> = queue
            .drain::<SceneScriptCommand>()
            .into_iter()
            .filter_map(SceneCommand::from_script_command)
            .collect();
        // PERSISTENT unload must be filtered out; Load, SetPersist, SessionSet remain.
        assert_eq!(converted.len(), 3);
        assert!(matches!(converted[0], SceneCommand::Load { .. }));
        assert!(matches!(
            converted[1],
            SceneCommand::SetPersistAcrossScenes { .. }
        ));
        assert!(matches!(converted[2], SceneCommand::SessionSet { .. }));
    }

    #[test]
    fn test_unloaded_event_prunes_despawned_script_and_preserves_persistent_script() {
        use ae_plugin_api::{ScriptAttachment, ScriptStack};
        use ae_scripting::{
            ScriptBackend, ScriptHostContext, ScriptInstance, ScriptLifecyclePhase,
        };
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        struct DummyInstance(Arc<AtomicUsize>);
        impl ScriptInstance for DummyInstance {
            fn invoke_lifecycle(
                &mut self,
                _phase: ScriptLifecyclePhase,
                _ctx: &mut ScriptHostContext<'_>,
            ) -> Result<(), String> {
                Ok(())
            }
            fn invoke_extension_hook(
                &mut self,
                _event: &dyn std::any::Any,
                _ctx: &mut ScriptHostContext<'_>,
            ) -> Result<(), String> {
                self.0.fetch_add(1, Ordering::Relaxed);
                Ok(())
            }
        }

        struct DummyBackend(Arc<AtomicUsize>);
        impl ScriptBackend for DummyBackend {
            fn language(&self) -> ScriptLanguageKind {
                ScriptLanguageKind::Rhai
            }
            fn load_module(&mut self, _path: &str, _bytes: &[u8]) -> Result<(), String> {
                Ok(())
            }
            fn instantiate(
                &mut self,
                _path: &str,
                _entity_bits: u64,
                _attachment_id: u64,
            ) -> Result<Box<dyn ScriptInstance>, String> {
                Ok(Box::new(DummyInstance(Arc::clone(&self.0))))
            }
        }

        let hook_hits = Arc::new(AtomicUsize::new(0));
        let mut manager = super::super::manager::SceneRuntimeManager::new();
        let mut script_manager = ae_scripting::ScriptManager::new();
        script_manager.register_backend(Box::new(DummyBackend(Arc::clone(&hook_hits))));

        let mut world = ae_ecs::World::new();
        let stack = ScriptStack {
            entries: vec![ScriptAttachment::new(
                1,
                "dummy.rhai",
                ScriptLanguageKind::Rhai,
            )],
        };
        let persistent = world.spawn((stack.clone(),));
        let transient = world.spawn((stack,));
        let mut loader = |_p: &str, _l: ScriptLanguageKind| Some(b"// ok".to_vec());
        script_manager.sync_instances(&world, &mut loader);
        assert!(
            script_manager
                .status_of(persistent.to_bits().get(), 1)
                .is_some()
        );
        assert!(
            script_manager
                .status_of(transient.to_bits().get(), 1)
                .is_some()
        );

        let _ = world.despawn(transient);
        let mut ext = ae_scripting::ExtensionReadRegistry::new();
        let input = ae_input::InputManager::new();
        let mut bus = ae_core::events::DynamicEventBus::new();

        handle_scene_lifecycle_event(
            &mut manager,
            &mut script_manager,
            LifecycleDispatchCtx {
                world: &mut world,
                ext: &mut ext,
                input: &input,
                event_bus: &mut bus,
                active_vfs: None,
                dt: 1.0 / 60.0,
            },
            SceneLifecycleEvent::Unloaded {
                handle: SceneHandle(2),
                name: "Episode1".to_owned(),
            },
        );

        assert!(
            script_manager
                .status_of(transient.to_bits().get(), 1)
                .is_none(),
            "despawned entity script must be pruned on SceneLifecycleEvent::Unloaded"
        );
        assert!(
            script_manager
                .status_of(persistent.to_bits().get(), 1)
                .is_some(),
            "surviving persistent entity script must remain active"
        );
        assert_eq!(hook_hits.load(Ordering::Relaxed), 1);
    }
}
