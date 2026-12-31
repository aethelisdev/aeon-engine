// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unload, active-scene promotion, failure recording, and session-gate helpers for
//! [`super::executor`].

use super::executor::{SceneFlushHooks, SceneFlushReport};
use super::manager::SceneRuntimeManager;
use super::types::{
    SceneCommand, SceneErrorCode, SceneLifecycleEvent, SceneOpRecord, SceneOpState,
};
use ae_ecs::{Entity, World};
use ae_plugin_api::{SceneHandle, SceneLoadMode, SceneMembership, SceneOpId};
use ae_renderer::asset::AssetManager;
use ae_scene::{SceneDespawnTarget, collect_persistent_subtree_entities, despawn_scene_entities};

/// Applies a single session or travel-parameter command immediately to `manager.session`.
///
/// Returns `Ok(())` when `cmd` was a session mutation and handled, or `Err(cmd)` otherwise.
pub(super) fn try_apply_session_command(
    manager: &mut SceneRuntimeManager,
    cmd: SceneCommand,
) -> Result<(), SceneCommand> {
    match cmd {
        SceneCommand::SessionSet { key, value } => {
            let _ = manager.session.set(key, value);
            Ok(())
        }
        SceneCommand::SessionRemove { key } => {
            let _ = manager.session.remove(&key);
            Ok(())
        }
        SceneCommand::SessionClear => {
            manager.session.clear();
            Ok(())
        }
        SceneCommand::SetTravelParam { key, value } => {
            let _ = manager.session.set_travel_param(key, value);
            Ok(())
        }
        other => Err(other),
    }
}

/// Flushes ONLY session and travel-parameter writes immediately after `on_destroy`
/// (Intermediate Gate 1), deferring all structural scene commands to the next frame.
pub(super) fn flush_intermediate_session_gate(manager: &mut SceneRuntimeManager) {
    let drained = std::mem::take(&mut manager.pending_commands);
    for cmd in drained {
        if let Err(other) = try_apply_session_command(manager, cmd) {
            manager.deferred_commands.push_back(other);
        }
    }
}

/// Shared canonical teardown sequence (`Unloading` -> `Destroy` -> Intermediate Gate 1 ->
/// selective `despawn_scene_entities` + subsystem prune -> `Unloaded`) used by both `Single`
/// activations and additive `Unload` commands.
pub(super) fn execute_scene_teardown<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut H,
    unload_list: Vec<(SceneHandle, String)>,
    target: SceneDespawnTarget,
    report: &mut SceneFlushReport,
) -> Vec<(SceneHandle, String)> {
    for (h, name) in &unload_list {
        hooks.on_event(
            manager,
            world,
            SceneLifecycleEvent::Unloading {
                handle: *h,
                name: name.clone(),
            },
        );
    }
    let persistent = collect_persistent_subtree_entities(world);
    let to_destroy: Vec<Entity> = world
        .iter()
        .filter(|er| {
            !persistent.contains(&er.entity())
                && match target {
                    SceneDespawnTarget::AllNonPersistent | SceneDespawnTarget::All => true,
                    SceneDespawnTarget::Scene(h) => er
                        .get_copied::<SceneMembership>()
                        .is_some_and(|m| m.scene == h),
                }
        })
        .map(|er| er.entity())
        .collect();
    if !to_destroy.is_empty() {
        hooks.on_event(
            manager,
            world,
            SceneLifecycleEvent::Destroy {
                entities: to_destroy,
            },
        );
    }
    flush_intermediate_session_gate(manager);

    let despawned = despawn_scene_entities(world, assets, target);
    report.entities_despawned += despawned.len();
    hooks.prune_subsystems(world, &despawned);
    match target {
        SceneDespawnTarget::AllNonPersistent | SceneDespawnTarget::All => {
            manager.streaming_managers.clear();
            manager.loaded_scenes.clear();
        }
        SceneDespawnTarget::Scene(h) => {
            manager.streaming_managers.remove(&h);
            manager.loaded_scenes.remove(&h);
            manager.refresh_snapshot();
        }
    }
    for (h, name) in &unload_list {
        hooks.on_event(
            manager,
            world,
            SceneLifecycleEvent::Unloaded {
                handle: *h,
                name: name.clone(),
            },
        );
    }
    unload_list
}

/// Handles `SceneCommand::Unload`, cancelling matching in-flight preloads, enforcing
/// `CannotUnloadLastScene`, running canonical destroy/prune hooks, and promoting a deterministic
/// fallback active scene when unloading the active scene.
pub(super) fn handle_unload_command<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut H,
    op_id: SceneOpId,
    scene_handle: SceneHandle,
    report: &mut SceneFlushReport,
) {
    let target_path = manager
        .loaded_scenes
        .get(&scene_handle)
        .map(|i| i.path.clone());

    // Cancel any in-flight preload/upload targeting this valid handle or its path.
    let cancel_ids: Vec<SceneOpId> = manager
        .ops
        .iter()
        .filter(|(id, rec)| {
            rec.state.is_active()
                && manager.in_flight_jobs.contains_key(id)
                && ((scene_handle.is_valid() && rec.scene_handle == scene_handle)
                    || target_path
                        .as_deref()
                        .is_some_and(|p| !p.is_empty() && rec.target_path == p))
        })
        .map(|(&id, _)| id)
        .collect();
    for cid in cancel_ids {
        manager.cancel_op(cid, assets);
    }

    let Some(info) = manager.loaded_scenes.get(&scene_handle).cloned() else {
        record_failure(
            manager,
            world,
            hooks,
            op_id,
            String::new(),
            SceneErrorCode::SceneNotLoaded,
            report,
        );
        return;
    };
    if manager.loaded_scenes.len() <= 1 {
        record_failure(
            manager,
            world,
            hooks,
            op_id,
            info.path,
            SceneErrorCode::CannotUnloadLastScene,
            report,
        );
        return;
    }

    manager.in_transition_hooks = true;
    let mut unloaded = execute_scene_teardown(
        manager,
        world,
        assets,
        hooks,
        vec![(scene_handle, info.name)],
        SceneDespawnTarget::Scene(scene_handle),
        report,
    );
    let target_name = unloaded.pop().map(|(_, n)| n).unwrap_or_default();

    if manager.active_scene == scene_handle
        && let Some((&next_handle, _)) = manager.loaded_scenes.iter().next()
    {
        handle_set_active_scene(manager, world, hooks, next_handle);
    }

    manager.ops.insert(
        op_id,
        SceneOpRecord {
            op_id,
            state: SceneOpState::Completed,
            progress: 1.0,
            allow_activation: true,
            mode: SceneLoadMode::Additive,
            target_path: info.path,
            target_name,
            scene_handle,
            is_transition_stage: false,
            error_code: None,
        },
    );
    report.scenes_unloaded += 1;
    manager.in_transition_hooks = false;
}

/// Promotes an already-loaded scene to `active_scene`, synchronizing environment and gravity.
pub(super) fn handle_set_active_scene<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    hooks: &mut H,
    scene_handle: SceneHandle,
) {
    let Some((is_2d, cell_size, env)) = manager
        .loaded_scenes
        .get(&scene_handle)
        .map(|i| (i.is_2d, i.cell_size, i.environment.clone()))
    else {
        return;
    };
    let prev = manager.active_scene;
    if prev == scene_handle {
        return;
    }
    for (h, info) in &mut manager.loaded_scenes {
        info.is_active = *h == scene_handle;
    }
    manager.active_scene = scene_handle;
    hooks.sync_dimension(is_2d, cell_size);
    hooks.apply_environment(&env);
    hooks.apply_gravity(&env);
    manager.refresh_snapshot();
    hooks.on_event(
        manager,
        world,
        SceneLifecycleEvent::ActiveSceneChanged {
            prev,
            next: scene_handle,
        },
    );
}

/// Marks `op_id` as failed with `error_code` and emits [`SceneLifecycleEvent::LoadFailed`].
pub(super) fn record_failure<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    hooks: &mut H,
    op_id: SceneOpId,
    target: String,
    error_code: SceneErrorCode,
    report: &mut SceneFlushReport,
) {
    if let Some(rec) = manager.ops.get_mut(&op_id) {
        rec.state = SceneOpState::Failed(error_code);
        rec.error_code = Some(error_code);
    } else {
        manager.ops.insert(
            op_id,
            SceneOpRecord {
                op_id,
                state: SceneOpState::Failed(error_code),
                progress: 0.0,
                allow_activation: false,
                mode: SceneLoadMode::Single,
                target_path: target.clone(),
                target_name: String::new(),
                scene_handle: SceneHandle::INVALID,
                is_transition_stage: false,
                error_code: Some(error_code),
            },
        );
    }
    report.ops_failed += 1;
    hooks.on_event(
        manager,
        world,
        SceneLifecycleEvent::LoadFailed {
            op_id,
            target,
            error_code,
        },
    );
}
