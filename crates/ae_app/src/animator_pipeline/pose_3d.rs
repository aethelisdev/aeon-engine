// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated 3D skeletal pose evaluation & unified `AnimatorSnapshot + PoseRuntimeSnapshot` helpers
//! executed inside Step-3 `rayon` workers and world snapshot boundaries.

use super::assets::AnimatorAssetStore;
use super::root_motion::{EntityWarpTargets, PendingRootMotion};
use ae_animation::{
    MotionQuery, MotionWarpTarget, PoseEvalBindings, PoseEvalInputs, PoseEvaluator,
    PoseRuntimeSnapshot, Skeleton, WarpTargetLookup,
};
use ae_animator::{AnimatorEvalOutput, CompiledClipOverrideTable, WarpTargetId};
use ae_plugin_api::{Animator, AnimatorComponentSnapshot, AssetGuid};
use ae_transform::glam::{Quat, Vec3};
use std::collections::HashMap;

/// Read-only adapter exposing an entity's [`EntityWarpTargets`] and controller `warp_names` to
/// [`ae_animation::MotionWarpSolver`] without leaking engine/ECS types into `ae_animation`.
pub(super) struct PipelineWarpLookup<'a> {
    pub(super) targets: Option<&'a EntityWarpTargets>,
    pub(super) warp_names: Option<&'a HashMap<WarpTargetId, String>>,
}

impl WarpTargetLookup for PipelineWarpLookup<'_> {
    fn resolve_warp_target(&self, target_id: WarpTargetId) -> Option<MotionWarpTarget> {
        let targets = self.targets?;
        let name = self.warp_names?.get(&target_id)?;
        let raw = targets.get(name)?;
        Some(MotionWarpTarget {
            position: Vec3::from_array(raw.position),
            rotation: Quat::from_xyzw(
                raw.rotation_xyzw[0],
                raw.rotation_xyzw[1],
                raw.rotation_xyzw[2],
                raw.rotation_xyzw[3],
            )
            .normalize(),
            has_rotation: true,
        })
    }
}

/// Parameters evaluated on an isolated worker thread for a single 3D skeletal entity.
pub(super) struct WorkerPose3DParams<'a> {
    pub(super) skeleton: &'a Skeleton,
    pub(super) controller_guid: AssetGuid,
    pub(super) eval_output: &'a AnimatorEvalOutput,
    pub(super) overrides: &'a CompiledClipOverrideTable,
    pub(super) assets: &'a AnimatorAssetStore,
    pub(super) warp_targets: Option<&'a EntityWarpTargets>,
    pub(super) warp_names: Option<&'a HashMap<WarpTargetId, String>>,
    pub(super) entity_pos: Vec3,
    pub(super) entity_rot: Quat,
    pub(super) apply_root_motion: bool,
    pub(super) dt: f32,
    pub(super) motion_query: MotionQuery,
}

/// Evaluates 3D pose buffers, inertialization, root-motion delta extraction, `MotionWarpSolver`,
/// and [`SkinningPalette`] inside a `rayon` worker without shared mutable state.
pub(super) fn evaluate_pose_3d_worker(
    evaluator: &mut PoseEvaluator,
    params: &WorkerPose3DParams<'_>,
) -> PendingRootMotion {
    let warp_lookup = PipelineWarpLookup {
        targets: params.warp_targets,
        warp_names: params.warp_names,
    };
    let delta = evaluator.evaluate_into(&PoseEvalInputs {
        skeleton: params.skeleton,
        morph_count: params.assets.controller_morph_count(params.controller_guid),
        eval_output: params.eval_output,
        overrides: params.overrides,
        clips: params.assets,
        bindings: PoseEvalBindings {
            masks: params.assets.controller_masks(params.controller_guid),
            blend_profiles: params
                .assets
                .controller_blend_profiles(params.controller_guid),
            mirror_map: None,
            warp_targets: Some(&warp_lookup),
            pose_graphs: Some(params.assets.pose_graph_library()),
            motion_query: params.motion_query,
        },
        entity_pos: params.entity_pos,
        entity_rot: params.entity_rot,
        apply_root_motion: params.apply_root_motion,
        dt: params.dt,
    });
    PendingRootMotion {
        translation: delta.translation,
        yaw_delta_rad: delta.yaw_delta_rad(),
    }
}

/// Unites `ae_animator::AnimatorSnapshot` and serialized `ae_animation::PoseRuntimeSnapshot` into
/// one [`AnimatorComponentSnapshot`].
#[must_use]
pub(super) fn capture_combined_snapshot(
    animator: &Animator,
    pose_eval: Option<&PoseEvaluator>,
) -> Option<AnimatorComponentSnapshot> {
    let pose_bytes = pose_eval.and_then(|pe| pe.capture_snapshot().to_bytes().ok());
    animator.capture_snapshot(pose_bytes)
}

/// Restores both live `Animator` state-machine runtime and optional `PoseEvaluator` runtime from
/// one [`AnimatorComponentSnapshot`].
pub(super) fn restore_combined_snapshot(
    animator: &mut Animator,
    pose_eval: Option<&mut PoseEvaluator>,
    snapshot: &AnimatorComponentSnapshot,
    assets: &AnimatorAssetStore,
) -> bool {
    let Some(reg) = assets.controller(animator.controller_guid) else {
        return false;
    };
    if !animator.restore_snapshot(snapshot, &reg.compiled) {
        return false;
    }
    if let Some(pe) = pose_eval
        && let Some(ref bytes) = snapshot.pose_runtime_bytes
        && let Ok(decoded) = PoseRuntimeSnapshot::from_bytes(bytes)
    {
        return pe.restore_snapshot(&decoded);
    }
    true
}
