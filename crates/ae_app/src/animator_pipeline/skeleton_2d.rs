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
