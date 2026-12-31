// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Load-command dispatch, VFS background preload polling, `StagingAssetPins` acquisition, and
//! sliced GPU upload queue advancement for [`super::executor`].

use super::executor::{SceneFlushHooks, SceneFlushReport, activate_payload};
use super::manager::{InFlightSceneOp, SceneRuntimeManager};
use super::ops::record_failure;
use super::types::{SceneErrorCode, SceneOpRecord, SceneOpState};
use ae_assets::{
    DecodedScenePayload, VfsScenePreloadRequest, decode_world_document_from_vfs,
    spawn_vfs_scene_preload,
};
use ae_ecs::World;
use ae_plugin_api::{SceneHandle, SceneLoadMode, SceneOpId};
use ae_renderer::asset::AssetManager;
use ae_scene::{StagedGpuUploadQueue, StagingAssetPins};
use ae_world::SceneTarget;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// Parameters describing one queued `Load` or `Reload` dispatch.
pub(super) struct LoadDispatchArgs {
    pub op_id: SceneOpId,
    pub target: SceneTarget,
    pub mode: SceneLoadMode,
    pub async_preload: bool,
    pub allow_activation: bool,
    pub use_transition_scene: bool,
}

/// Completed decoded payload paired with staging pins ready for canonical activation.
pub(super) struct PendingActivation {
    pub op_id: SceneOpId,
    pub payload: DecodedScenePayload,
    pub staging_pins: StagingAssetPins,
    pub transition_final: Option<(SceneTarget, bool, bool)>,
}

fn collect_loaded_keys(
    map: &std::collections::HashMap<std::path::PathBuf, ae_plugin_api::AssetHandle>,
) -> HashSet<String> {
    map.keys()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .collect()
}

/// Resolves and launches either a background VFS preload job or a verified synchronous load.
pub(super) fn handle_load_command<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut H,
    args: LoadDispatchArgs,
    report: &mut SceneFlushReport,
) {
    let LoadDispatchArgs {
        op_id,
        target,
        mode,
        async_preload,
        allow_activation,
        use_transition_scene,
    } = args;

    let (stage_target, transition_final_target) = if use_transition_scene
        && mode == SceneLoadMode::Single
        && let Some(trans_path) = manager
            .manifest
            .as_ref()
            .and_then(|m| m.transition_scene.clone())
    {
        (SceneTarget::ByPath(trans_path), Some(target))
    } else {
        (target, None)
    };
    let is_transition_stage = transition_final_target.is_some();

    let (target_name, target_path) = match manager.resolve_target(&stage_target) {
        Ok(pair) => pair,
        Err(err_code) => {
            let label = format!("{stage_target:?}");
            record_failure(manager, world, hooks, op_id, label, err_code, report);
            return;
        }
    };

    if mode == SceneLoadMode::Single {
        manager.cancel_other_single_ops(op_id, assets);
    }

    manager.ops.insert(
        op_id,
        SceneOpRecord {
            op_id,
            state: if async_preload {
                SceneOpState::Preloading
            } else {
                SceneOpState::Activating
            },
            progress: 0.0,
            allow_activation,
            mode,
            target_path: target_path.clone(),
            target_name,
            scene_handle: SceneHandle::INVALID,
            is_transition_stage,
            error_code: None,
        },
    );

    let Some(vfs) = manager.vfs.clone() else {
        record_failure(
            manager,
            world,
            hooks,
            op_id,
            target_path,
            SceneErrorCode::NotFound,
            report,
        );
        return;
    };

    if async_preload {
        let already_models = collect_loaded_keys(&assets.model_path_map);
        let already_textures = collect_loaded_keys(&assets.texture_path_map);
        let already_shaders = collect_loaded_keys(&assets.shader_path_map);
        assets.begin_preload_guard();
        let handle = spawn_vfs_scene_preload(VfsScenePreloadRequest {
            vfs,
            world_virtual_path: target_path,
            known_component_hashes: manager.known_component_hashes.clone(),
            already_loaded_models: already_models,
            already_loaded_textures: already_textures,
            already_loaded_shaders: already_shaders,
            cancel_flag: Arc::new(AtomicBool::new(false)),
        });
        manager.in_flight_jobs.insert(
            op_id,
            InFlightSceneOp::new(
                handle,
                transition_final_target,
                async_preload,
                allow_activation,
            ),
        );
        return;
    }

    // Synchronous path: validate & decode BEFORE touching the live scene, and acquire
    // StagingAssetPins for shared assets so teardown cannot evict them before spawn.
    let (doc, is_partitioned) = match decode_world_document_from_vfs(
        vfs.as_ref(),
        &target_path,
        manager.known_component_hashes.as_ref(),
    ) {
        Ok(pair) => pair,
        Err(_) => {
            record_failure(
                manager,
                world,
                hooks,
                op_id,
                target_path,
                SceneErrorCode::DecodeFailed,
                report,
            );
            return;
        }
    };
    let world_guid = doc.world_guid;
    let is_2d = doc.is_2d;
    let cell_size = doc.cell_size;
    let available_cells: HashSet<_> = doc.cells.keys().copied().collect();
    let entities = doc.into_all_entities();
    let mut staging_pins = StagingAssetPins::new();
    if mode == SceneLoadMode::Single
        && let Ok(path_set) = ae_assets::collect_scene_asset_path_set(&entities)
    {
        let _ = staging_pins.pin_reused_paths(
            assets,
            &path_set.models,
            &path_set.textures,
            &path_set.shaders,
        );
    }
    let environment = ae_assets::extract_scene_environment_from_records(&entities);
    let payload = DecodedScenePayload {
        world_guid,
        is_2d,
        cell_size,
        is_partitioned,
        available_cells,
        environment,
        entities,
        reused_models: Vec::new(),
        reused_textures: Vec::new(),
        reused_shaders: Vec::new(),
        decoded_models: Vec::new(),
        decoded_textures: Vec::new(),
        decoded_shaders: Vec::new(),
        failed_assets: Vec::new(),
    };
    let transition_triple = transition_final_target.map(|t| (t, async_preload, allow_activation));
    activate_payload(
        manager,
        world,
        assets,
        hooks,
        PendingActivation {
            op_id,
            payload,
            staging_pins,
            transition_final: transition_triple,
        },
        report,
    );
}

/// Polls active background preloads, acquiring `StagingAssetPins` and releasing preload guards
/// immediately on `ReadyToActivate` (even while `allow_activation == false`).
pub(super) fn poll_in_flight_jobs<H: SceneFlushHooks>(
    manager: &mut SceneRuntimeManager,
    world: &mut World,
    assets: &mut AssetManager,
    hooks: &mut H,
    report: &mut SceneFlushReport,
    ready: &mut Vec<PendingActivation>,
) {
    let ids: Vec<SceneOpId> = manager.in_flight_jobs.keys().copied().collect();
    for op_id in ids {
        let Some(mut job) = manager.in_flight_jobs.remove(&op_id) else {
            continue;
        };
        let mut keep_job = true;

        if let Some(ref preload) = job.preload {
            let snap = preload.progress();
            if let Some(rec) = manager.ops.get_mut(&op_id) {
                rec.progress = snap.fraction;
            }
            if let Some(result) = preload.try_take_result() {
                job.preload = None;
                match result {
                    Ok(mut payload) => {
                        let _ = job.staging_pins.pin_reused_paths(
                            assets,
                            &payload.reused_models,
                            &payload.reused_textures,
                            &payload.reused_shaders,
                        );
                        if job.holds_preload_guard {
                            job.holds_preload_guard = false;
                            let _ = assets.end_preload_guard();
                        }
                        job.upload_queue = Some(StagedGpuUploadQueue::from_payload(
                            &mut payload,
                            manager.buffer_texture_budget_ms,
                            manager.max_pipelines_per_frame,
                        ));
                        job.payload = Some(payload);
                        if let Some(rec) = manager.ops.get_mut(&op_id) {
                            rec.state = SceneOpState::ReadyToActivate;
                            rec.progress = ae_scene::UPLOAD_PROGRESS_START;
                        }
                    }
                    Err(_) => {
                        let target_path = manager
                            .ops
                            .get(&op_id)
                            .map_or_else(String::new, |r| r.target_path.clone());
                        job.abort(assets);
                        let code = if manager
                            .ops
                            .get(&op_id)
                            .is_some_and(|r| r.state == SceneOpState::Cancelled)
                        {
                            SceneErrorCode::Cancelled
                        } else {
                            SceneErrorCode::DecodeFailed
                        };
                        if code != SceneErrorCode::Cancelled {
                            record_failure(manager, world, hooks, op_id, target_path, code, report);
                        }
                        keep_job = false;
                    }
                }
            }
        }

        if keep_job && job.preload.is_none() {
            let allow = manager.ops.get(&op_id).is_some_and(|r| r.allow_activation);
            if !allow {
                if let Some(rec) = manager.ops.get_mut(&op_id)
                    && rec.state == SceneOpState::UploadingGpu
                {
                    rec.state = SceneOpState::ReadyToActivate;
                }
            } else if let Some(ref mut queue) = job.upload_queue {
                if let Some(rec) = manager.ops.get_mut(&op_id) {
                    rec.state = SceneOpState::UploadingGpu;
                }
                let done = hooks.step_upload_queue(queue, assets);
                let prog = queue.progress();
                if let Some(rec) = manager.ops.get_mut(&op_id) {
                    rec.progress = prog;
                }
                if done && let Some(payload) = job.payload.take() {
                    let transition_triple = job.transition_final_target.take().map(|t| {
                        (
                            t,
                            job.transition_final_async_preload,
                            job.transition_final_allow_activation,
                        )
                    });
                    ready.push(PendingActivation {
                        op_id,
                        payload,
                        staging_pins: std::mem::take(&mut job.staging_pins),
                        transition_final: transition_triple,
                    });
                    keep_job = false;
                }
            }
        }

        if keep_job {
            manager.in_flight_jobs.insert(op_id, job);
        }
    }
}
