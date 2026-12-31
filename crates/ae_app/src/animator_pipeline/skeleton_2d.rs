// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Parallel Step-3 2D skeletal pose evaluation, runtime 2D IK solving, and planar LBS skinning
//! coordinated cleanly with [`super::step::AnimatorPipeline`] under the `"2d"` feature.

use super::assets::AnimatorAssetStore;
use ae_2d::skeleton::{
    FabrikChain2D, IkScratch2D, MeshSkin2D, PoseBuffer2D, SkeletalEvaluator2D, Skeleton2D,
    SpriteMesh2D, TwoBoneIk2D, skin_mesh_2d_local_into,
};
use ae_animator::AnimatorEvalOutput;
use ae_ecs::{Entity, World};
use ae_plugin_api::AssetGuid;
use std::collections::HashMap;
use std::sync::Arc;

/// Isolated per-entity 2D skeletal work packet executed across `rayon` threads in Step 3.
#[derive(Debug, Clone)]
pub(crate) struct MeshSkin2DEvalJob {
    pub(crate) skeleton: Arc<Skeleton2D>,
    pub(crate) mesh: Arc<SpriteMesh2D>,
    pub(crate) two_bone_ik: Vec<TwoBoneIk2D>,
    pub(crate) fabrik_ik: Vec<FabrikChain2D>,
    pub(crate) pose: PoseBuffer2D,
    pub(crate) deformed_positions: Vec<[f32; 2]>,
    pub(crate) evaluator: SkeletalEvaluator2D,
    pub(crate) ik_scratch: IkScratch2D,
}

/// Extracts [`MeshSkin2D`] state for `entity` into an isolated worker job when both referenced
/// `Skeleton2D` and `SpriteMesh2D` assets exist in `assets`.
pub(crate) fn collect_mesh_skin_2d_job(
    world: &mut World,
    entity: Entity,
    entity_bits: u64,
    assets: &AnimatorAssetStore,
    skip_visual_apply: bool,
    evaluators: &mut HashMap<u64, (SkeletalEvaluator2D, IkScratch2D)>,
) -> Option<MeshSkin2DEvalJob> {
    let Ok(skin) = world.get_mut::<MeshSkin2D>(entity) else {
        return None;
    };
    let skeleton = Arc::clone(assets.skeleton_2d(skin.skeleton_guid)?);
    let mesh = Arc::clone(assets.sprite_mesh_2d(skin.mesh_guid)?);
    skin.sync_mesh_topology(&mesh);

    let pose = std::mem::take(&mut skin.pose);
    let deformed_positions = if skip_visual_apply {
        Vec::new()
    } else {
        std::mem::take(&mut skin.deformed_positions)
    };
    let two_bone_ik = skin.two_bone_ik.clone();
    let fabrik_ik = skin.fabrik_ik.clone();
    let (evaluator, ik_scratch) = evaluators.remove(&entity_bits).unwrap_or_default();

    Some(MeshSkin2DEvalJob {
        skeleton,
        mesh,
        two_bone_ik,
        fabrik_ik,
        pose,
        deformed_positions,
        evaluator,
        ik_scratch,
    })
}

/// Evaluates layered 2D skeletal clips, applies Two-Bone & FABRIK 2D IK chains, and updates
/// deformed local vertex positions cleanly on a worker thread.
pub(crate) fn evaluate_mesh_skin_2d_worker(
    job: &mut MeshSkin2DEvalJob,
    assets: &AnimatorAssetStore,
    controller_guid: AssetGuid,
    eval_output: &AnimatorEvalOutput,
    skip_visual_apply: bool,
) {
    if let Some(lib) = assets.skeletal_library_2d(controller_guid) {
        job.evaluator
            .evaluate_into(&job.skeleton, lib, eval_output, &mut job.pose);
    } else {
        job.pose.reset_to_rest(&job.skeleton);
        job.skeleton.evaluate_world_into(&mut job.pose);
    }

    for ik in &job.two_bone_ik {
        ik.solve(&job.skeleton, &mut job.pose);
    }
    for chain in &job.fabrik_ik {
        chain.solve(&job.skeleton, &mut job.pose, &mut job.ik_scratch);
    }

    if !skip_visual_apply {
        skin_mesh_2d_local_into(
            &job.mesh,
            &job.pose.skin_matrices,
            &mut job.deformed_positions,
        );
    }
}

/// Returns recycled evaluator scratch state and moves updated pose & deformed positions back into
/// the entity's [`MeshSkin2D`] component in deterministic `Entity::to_bits()` order.
pub(crate) fn merge_mesh_skin_2d_job(
    world: &mut World,
    entity: Entity,
    entity_bits: u64,
    job: MeshSkin2DEvalJob,
    skip_visual_apply: bool,
    evaluators: &mut HashMap<u64, (SkeletalEvaluator2D, IkScratch2D)>,
) {
    evaluators.insert(entity_bits, (job.evaluator, job.ik_scratch));
    if let Ok(skin) = world.get_mut::<MeshSkin2D>(entity) {
        skin.pose = job.pose;
        if !skip_visual_apply {
            skin.deformed_positions = job.deformed_positions;
        }
    }
}

/// Rebuilds [`MeshSkin2D`] topology, pose buffers, and local `deformed_positions` directly from
/// authoritative [`AnimatorAssetStore`] `Skeleton2D` and `SpriteMesh2D` data.
///
/// When the entity also carries an [`ae_animator::Animator`] bound to a registered 2D skeletal
/// clip library, samples the controller entry state's clip at `t = 0.0` so prop visibility
/// (`scale_keys`) and initial stance match Play mode identically; otherwise evaluates rest pose.
/// Called after 2D scene loads and Play-to-Edit restores so stale serialized vertex caches can never
/// desynchronize Edit-mode visual bounds from Play-mode evaluation or `Collider2D` wireframes.
/// Entities referencing missing skeleton or mesh GUIDs are left untouched.
pub fn sync_mesh_skin_2d_rest_poses(world: &mut World, assets: &AnimatorAssetStore) -> usize {
    let mut updated = 0usize;
    for (anim_opt, skin) in world.query_mut::<(Option<&ae_plugin_api::Animator>, &mut MeshSkin2D)>()
    {
        let (Some(skeleton), Some(mesh)) = (
            assets.skeleton_2d(skin.skeleton_guid),
            assets.sprite_mesh_2d(skin.mesh_guid),
        ) else {
            continue;
        };
        skin.sync_mesh_topology(mesh);
        skin.pose.reset_to_rest(skeleton);

        if let Some(anim) = anim_opt
            && let Some(reg) = assets.controller(anim.controller_guid)
            && let Some(lib) = assets.skeletal_library_2d(anim.controller_guid)
            && let Some(clip) = entry_clip_for_controller(&reg.compiled, lib)
        {
            for (b_idx, dst) in skin.pose.local.iter_mut().enumerate() {
                *dst = clip.sample_bone(b_idx, 0.0, *dst);
            }
        }

        skeleton.evaluate_world_into(&mut skin.pose);
        skin_mesh_2d_local_into(mesh, &skin.pose.skin_matrices, &mut skin.deformed_positions);
        updated += 1;
    }
    updated
}

fn entry_clip_for_controller<'a>(
    compiled: &ae_animator::CompiledAnimatorController,
    lib: &'a ae_2d::skeleton::SkeletalClipLibrary2D,
) -> Option<&'a ae_2d::skeleton::CompiledSkeletalClip2D> {
    let layer = compiled.layers.first()?;
    let sm = compiled.state_machines.get(layer.root_machine.index()?)?;
    let state = sm.states.get(sm.entry_state?.index()?)?;
    match state.motion {
        ae_animator::CompiledStateMotion::Clip(slot) => lib.get(slot),
        _ => None,
    }
}
