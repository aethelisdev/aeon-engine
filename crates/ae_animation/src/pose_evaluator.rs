// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified stateful 3D skeletal pose evaluator combining layer blending, bone masks, additive
//! spaces, quintic inertialization, continuous root-motion extraction, `MotionWarpSolver`, GPU
//! skinning palette generation, and `PoseRuntimeSnapshot` save/restore.

use crate::clip::safe_normalize_quat;
use crate::clip_asset::AnimationClipAsset;
use crate::cursor_sampler::{ClipSamplingCursor, sample_clip_cached_into};
use crate::inertialization::{
    InertializationSolver, POSE_RUNTIME_SNAPSHOT_VERSION, PoseRuntimeSnapshot,
    RootSampleCursorSnapshot,
};
use crate::motion_matching::MotionQuery;
use crate::motion_warp::{
    MotionWarpSolver, MotionWarpTarget, RootMotionDelta, cancel_extracted_root_in_pose,
    extract_root_motion_interval,
};
use crate::pose::{
    AdditiveMeshScratch, BlendProfile, JointMask, MirrorJointMap, POSE_WEIGHT_EPSILON, PoseBuffer,
    apply_additive_pose, blend_override_masked, finalize_weighted_pose, weighted_accumulate_pose,
};
use crate::pose_graph::{PoseGraphEvaluator, PoseGraphLibrary, PoseGraphRuntimeContext};
use crate::skeleton::Skeleton;
use crate::skinning::SkinningPalette;
use ae_animator::{
    AnimatorEvalOutput, BlendProfileId, ClipSample, ClipSlotId, CompiledClipOverrideTable,
    InertializationRequest, LayerBlendMode, MaskId, WarpTargetId,
};
use glam::{Mat4, Quat, Vec3};

/// Read-only clip lookup table decoupled from asset loader storage details.
pub trait ClipAssetLookup {
    /// Resolves a compiled 3D `.aeanim` clip asset by its persistent 64-bit asset GUID.
    fn resolve_clip(&self, asset_guid: u64) -> Option<&AnimationClipAsset>;
}

impl ClipAssetLookup for [(u64, AnimationClipAsset)] {
    fn resolve_clip(&self, asset_guid: u64) -> Option<&AnimationClipAsset> {
        self.iter()
            .find(|(guid, _)| *guid == asset_guid)
            .map(|(_, clip)| clip)
    }
}

/// Read-only lookup for per-entity world-space `MotionWarping` targets keyed by compiled
/// [`WarpTargetId`].
pub trait WarpTargetLookup {
    /// Returns the world-space [`MotionWarpTarget`] currently bound for `target_id`.
    fn resolve_warp_target(&self, target_id: WarpTargetId) -> Option<MotionWarpTarget>;
}

/// Optional tables binding compiled controller [`MaskId`], [`BlendProfileId`], mirroring, and
/// motion warp targets into [`PoseEvaluator::evaluate_into`].
#[derive(Default)]
pub struct PoseEvalBindings<'a> {
    /// Compiled joint masks indexed by [`MaskId::index`].
    pub masks: &'a [JointMask],
    /// Per-joint blend duration profiles indexed by [`BlendProfileId::index`].
    pub blend_profiles: &'a [BlendProfile],
    /// Optional left/right sagittal mirroring table for `ClipSample::mirror`.
    pub mirror_map: Option<&'a MirrorJointMap>,
    /// Optional runtime `MotionWarping` target resolver.
    pub warp_targets: Option<&'a dyn WarpTargetLookup>,
    /// Optional free `PoseGraph` + `PoseDatabase` library resolving `PoseGraphSample` nodes.
    pub pose_graphs: Option<&'a PoseGraphLibrary>,
    /// Runtime Motion Matching query forwarded to `MotionMatch` nodes inside active pose graphs.
    pub motion_query: MotionQuery,
}

/// Per-frame inputs required by [`PoseEvaluator::evaluate_into`].
pub struct PoseEvalInputs<'a, C: ClipAssetLookup + ?Sized> {
    /// Target character skeleton topology & inverse bind matrices.
    pub skeleton: &'a Skeleton,
    /// Number of parallel morph-target channels driven on the bound mesh.
    pub morph_count: usize,
    /// Output produced by [`ae_animator::AnimatorInstance::evaluate`].
    pub eval_output: &'a AnimatorEvalOutput,
    /// Active clip slot override or default clip mapping table.
    pub overrides: &'a CompiledClipOverrideTable,
    /// Clip asset storage resolving asset GUIDs to `.aeanim` clips.
    pub clips: &'a C,
    /// Masks, blend profiles, mirroring, and warp target bindings.
    pub bindings: PoseEvalBindings<'a>,
    /// Entity world-space position before this frame's step.
    pub entity_pos: Vec3,
    /// Entity world-space rotation quaternion before this frame's step.
    pub entity_rot: Quat,
    /// Enables root-motion extraction (`Animator::apply_root_motion`).
    pub apply_root_motion: bool,
    /// Elapsed frame delta time in seconds (`>= 0.0`).
    pub dt: f32,
}

#[derive(Debug, Clone)]
struct CursorSlotEntry {
    clip_slot: ClipSlotId,
    asset_guid: u64,
    cursor: ClipSamplingCursor,
}

/// Stateful per-entity 3D runtime pose evaluator owning reusable scratch buffers, per-clip
/// `cursor_hint` caches, and 5th-degree quintic inertialization state.
///
/// Once warmed up to steady clip/joint/morph counts, [`Self::evaluate_into`] performs zero
/// per-frame heap allocations.
#[derive(Debug, Clone, Default)]
pub struct PoseEvaluator {
    final_pose: PoseBuffer,
    layer_pose: PoseBuffer,
    sample_pose: PoseBuffer,
    prev_pose_scratch: PoseBuffer,
    skinning_palette: SkinningPalette,
    local_mats_scratch: Vec<Mat4>,
    globals_scratch: Vec<Mat4>,
    eval_flags_scratch: Vec<bool>,
    mesh_scratch: AdditiveMeshScratch,
    layer_sample_indices: Vec<usize>,
    cursor_cache: Vec<CursorSlotEntry>,
    prev_root_samples: Vec<RootSampleCursorSnapshot>,
    next_root_samples: Vec<RootSampleCursorSnapshot>,
    inertializer: InertializationSolver,
    last_root_delta: RootMotionDelta,
    pose_graph_evaluator: PoseGraphEvaluator,
    pg_rm_local_trans: Vec3,
    pg_rm_accum_yaw: f32,
    pg_rm_total_w: f32,
}

impl PoseEvaluator {
    /// Allocates an empty evaluator warmed cleanly on first pose step.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates full 3D layered skeletal pose, morph targets, `Inertialization`, continuous
    /// `RootMotionDelta` + `MotionWarping`, and GPU [`SkinningPalette`] without allocating heap
    /// memory on steady frames.
    pub fn evaluate_into<C: ClipAssetLookup + ?Sized>(
        &mut self,
        inputs: &PoseEvalInputs<'_, C>,
    ) -> RootMotionDelta {
        let j_count = inputs.skeleton.len();
        let m_count = inputs.morph_count;
        self.prepare_buffers(inputs.skeleton, j_count, m_count);

        let mut pending_inertial: Option<InertializationRequest> = None;
        self.evaluate_layers(inputs, j_count, m_count, &mut pending_inertial);

        if let Some(req) = pending_inertial {
            let profile = req
                .blend_profile_id
                .and_then(BlendProfileId::index)
                .and_then(|idx| inputs.bindings.blend_profiles.get(idx));
            self.inertializer
                .trigger_transition(req, &self.final_pose, profile);
        }

        self.inertializer.advance_and_apply(
            inputs.dt,
            &mut self.final_pose,
            &mut self.prev_pose_scratch,
        );

        let root_delta = self.extract_and_warp_root_motion(inputs);
        self.last_root_delta = root_delta;

        self.final_pose.evaluate_skinning_into(
            inputs.skeleton,
            &mut self.local_mats_scratch,
            &mut self.globals_scratch,
            &mut self.eval_flags_scratch,
            &mut self.skinning_palette,
        );

        root_delta
    }

    /// Returns the most recently evaluated local-space joint & morph pose buffer.
    #[must_use]
    pub const fn final_pose(&self) -> &PoseBuffer {
        &self.final_pose
    }

    /// Returns mutable access to [`Self::final_pose`] for post-evaluation Step-5 IK or secondary
    /// physics adjustments.
    pub fn final_pose_mut(&mut self) -> &mut PoseBuffer {
        &mut self.final_pose
    }

    /// Recomputes [`Self::skinning_palette`] from [`Self::final_pose`] after post-evaluation IK or
    /// physics modifications using internal pre-allocated scratch buffers (zero heap churn).
    pub fn refresh_skinning_palette(&mut self, skeleton: &Skeleton) {
        self.final_pose.evaluate_skinning_into(
            skeleton,
            &mut self.local_mats_scratch,
            &mut self.globals_scratch,
            &mut self.eval_flags_scratch,
            &mut self.skinning_palette,
        );
    }

    /// Returns the most recently computed GPU skinning matrix palette.
    #[must_use]
    pub const fn skinning_palette(&self) -> &SkinningPalette {
        &self.skinning_palette
    }

    /// Returns the world-space root motion displacement & rotation emitted on the latest step.
    #[must_use]
    pub const fn last_root_delta(&self) -> RootMotionDelta {
        self.last_root_delta
    }

    /// Resets all per-channel `cursor_hint` indices back to `0` (`cold` cache) while retaining
    /// active inertialization and root-motion continuity.
    pub fn reset_cursor_hints(&mut self) {
        for entry in &mut self.cursor_cache {
            entry.cursor.reset_hints();
        }
    }

    /// Captures deterministic 3D pose runtime state (explicitly excluding `cursor_hint` caches).
    #[must_use]
    pub fn capture_snapshot(&self) -> PoseRuntimeSnapshot {
        PoseRuntimeSnapshot {
            format_version: POSE_RUNTIME_SNAPSHOT_VERSION,
            inertializer: self.inertializer.clone(),
            prev_root_samples: self.prev_root_samples.clone(),
        }
    }

    /// Restores deterministic pose inertialization and root-motion tracking from `snapshot`,
    /// returning `false` if schema `format_version` exceeds [`POSE_RUNTIME_SNAPSHOT_VERSION`].
    ///
    /// Resets `cursor_hint` caches to `0` so restored playback proves cache independence naturally.
    pub fn restore_snapshot(&mut self, snapshot: &PoseRuntimeSnapshot) -> bool {
        if snapshot.format_version > POSE_RUNTIME_SNAPSHOT_VERSION {
            return false;
        }
        self.inertializer = snapshot.inertializer.clone();
        self.prev_root_samples = snapshot.prev_root_samples.clone();
        self.next_root_samples.clear();
        self.reset_cursor_hints();
        true
    }

    fn prepare_buffers(&mut self, skeleton: &Skeleton, j_count: usize, m_count: usize) {
        self.final_pose.reset_to_bind_pose(skeleton, m_count);
        self.layer_pose.resize(j_count, m_count);
        self.sample_pose.resize(j_count, m_count);
        self.prev_pose_scratch.resize(j_count, m_count);
        if self.local_mats_scratch.capacity() < j_count {
            self.local_mats_scratch
                .reserve(j_count - self.local_mats_scratch.capacity());
        }
        if self.skinning_palette.matrices.capacity() < j_count {
            self.skinning_palette
                .matrices
                .reserve(j_count - self.skinning_palette.matrices.capacity());
        }
    }

    fn evaluate_layers<C: ClipAssetLookup + ?Sized>(
        &mut self,
        inputs: &PoseEvalInputs<'_, C>,
        j_count: usize,
        m_count: usize,
        pending_inertial: &mut Option<InertializationRequest>,
    ) {
        self.pg_rm_local_trans = Vec3::ZERO;
        self.pg_rm_accum_yaw = 0.0;
        self.pg_rm_total_w = 0.0;

        for (layer_idx, layer) in inputs.eval_output.layers.iter().enumerate() {
            if let Some(req) = layer.inertialization_request {
                *pending_inertial = Some(req);
            }

            self.layer_sample_indices.clear();
            for (s_idx, sample) in inputs.eval_output.samples.iter().enumerate() {
                if sample.layer_id == layer.layer_id
                    && sample.weight.is_finite()
                    && sample.weight > POSE_WEIGHT_EPSILON
                {
                    self.layer_sample_indices.push(s_idx);
                }
            }
            let has_pose_graphs = inputs.bindings.pose_graphs.is_some()
                && inputs.eval_output.pose_graphs.iter().any(|pg| {
                    pg.layer_id == layer.layer_id
                        && pg.weight.is_finite()
                        && pg.weight > POSE_WEIGHT_EPSILON
                });
            if self.layer_sample_indices.is_empty() && !has_pose_graphs {
                continue;
            }

            self.layer_pose.zero_for_accumulation(j_count, m_count);
            let mut total_w = 0.0f32;
            let sample_count = self.layer_sample_indices.len();
            for idx in 0..sample_count {
                let s_idx = self.layer_sample_indices[idx];
                let sample = inputs.eval_output.samples[s_idx];
                self.sample_single_clip(inputs, &sample);
                weighted_accumulate_pose(
                    &mut self.layer_pose,
                    &mut total_w,
                    &self.sample_pose,
                    sample.weight,
                );
            }
            if let Some(pg_lib) = inputs.bindings.pose_graphs {
                for pg in &inputs.eval_output.pose_graphs {
                    if pg.layer_id != layer.layer_id
                        || !pg.weight.is_finite()
                        || pg.weight <= POSE_WEIGHT_EPSILON
                    {
                        continue;
                    }
                    let pg_rm = self.pose_graph_evaluator.evaluate_into(
                        pg_lib,
                        pg.graph_guid,
                        &PoseGraphRuntimeContext {
                            skeleton: inputs.skeleton,
                            morph_count: m_count,
                            clips: inputs.clips,
                            dt: inputs.dt,
                            float_params: &inputs.eval_output.param_scalars,
                            motion_query: inputs.bindings.motion_query,
                            apply_root_motion: inputs.apply_root_motion,
                        },
                        &mut self.sample_pose,
                    );
                    weighted_accumulate_pose(
                        &mut self.layer_pose,
                        &mut total_w,
                        &self.sample_pose,
                        pg.weight,
                    );
                    if inputs.apply_root_motion {
                        self.pg_rm_local_trans += pg_rm.translation * pg.weight;
                        self.pg_rm_accum_yaw += pg_rm.yaw_delta_rad() * pg.weight;
                        self.pg_rm_total_w += pg.weight;
                    }
                }
            }
            if total_w <= POSE_WEIGHT_EPSILON {
                continue;
            }
            finalize_weighted_pose(&mut self.layer_pose, total_w);

            let mask = layer
                .mask_id
                .and_then(MaskId::index)
                .and_then(|idx| inputs.bindings.masks.get(idx));
            let layer_w = if layer.weight.is_finite() {
                layer.weight.clamp(0.0, 1.0)
            } else {
                0.0
            };

            match layer.blend_mode {
                LayerBlendMode::Override => {
                    if layer_idx == 0 && mask.is_none() && layer_w >= 1.0 - POSE_WEIGHT_EPSILON {
                        self.final_pose.copy_from(&self.layer_pose);
                    } else {
                        blend_override_masked(
                            &mut self.final_pose,
                            &self.layer_pose,
                            layer_w,
                            mask,
                        );
                    }
                }
                LayerBlendMode::Additive(space) => {
                    apply_additive_pose(
                        &mut self.final_pose,
                        &self.layer_pose,
                        layer_w,
                        space,
                        mask,
                        Some(inputs.skeleton),
                        &mut self.mesh_scratch,
                    );
                }
            }
        }
    }

    fn sample_single_clip<C: ClipAssetLookup + ?Sized>(
        &mut self,
        inputs: &PoseEvalInputs<'_, C>,
        sample: &ClipSample,
    ) {
        let j_count = inputs.skeleton.len();
        let m_count = inputs.morph_count;
        let Some(slot_idx) = sample.clip_slot.index() else {
            self.sample_pose
                .reset_to_bind_pose(inputs.skeleton, m_count);
            return;
        };
        let asset_guid = inputs
            .overrides
            .slot_to_asset_guid
            .get(slot_idx)
            .copied()
            .unwrap_or(0);
        let Some(clip) = inputs.clips.resolve_clip(asset_guid) else {
            self.sample_pose
                .reset_to_bind_pose(inputs.skeleton, m_count);
            return;
        };

        let dur = if clip.duration_secs.is_finite() && clip.duration_secs > 1e-4 {
            clip.duration_secs
        } else {
            1.0
        };
        let norm_t = if sample.normalized_time.is_finite() {
            sample.normalized_time.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let t_secs = norm_t * dur;
        let mirror = if sample.mirror {
            inputs.bindings.mirror_map
        } else {
            None
        };

        let cache_idx = self.ensure_cursor_slot(sample.clip_slot, asset_guid);
        let cursor = &mut self.cursor_cache[cache_idx].cursor;
        self.sample_pose.resize(j_count, m_count);
        sample_clip_cached_into(
            clip,
            Some(inputs.skeleton),
            t_secs,
            mirror,
            cursor,
            &mut self.sample_pose,
        );

        if inputs.apply_root_motion {
            cancel_extracted_root_in_pose(
                &mut self.sample_pose,
                Some(clip),
                clip.root_motion.root_joint_index,
                t_secs,
                sample.root_motion_mode,
            );
        }
    }

    fn ensure_cursor_slot(&mut self, clip_slot: ClipSlotId, asset_guid: u64) -> usize {
        if let Some(pos) = self
            .cursor_cache
            .iter()
            .position(|e| e.clip_slot == clip_slot)
        {
            if self.cursor_cache[pos].asset_guid != asset_guid {
                self.cursor_cache[pos].asset_guid = asset_guid;
                self.cursor_cache[pos].cursor.reset_hints();
            }
            pos
        } else {
            self.cursor_cache.push(CursorSlotEntry {
                clip_slot,
                asset_guid,
                cursor: ClipSamplingCursor::new(),
            });
            self.cursor_cache.len() - 1
        }
    }

    fn extract_and_warp_root_motion<C: ClipAssetLookup + ?Sized>(
        &mut self,
        inputs: &PoseEvalInputs<'_, C>,
    ) -> RootMotionDelta {
        self.next_root_samples.clear();

        let mut local_trans = self.pg_rm_local_trans;
        let mut accum_yaw = self.pg_rm_accum_yaw;
        let mut total_w = self.pg_rm_total_w;
        let mut primary_track: Option<(&AnimationClipAsset, f32)> = None;

        for sample in &inputs.eval_output.samples {
            if !sample.weight.is_finite() || sample.weight <= POSE_WEIGHT_EPSILON {
                continue;
            }
            let Some(slot_idx) = sample.clip_slot.index() else {
                continue;
            };
            let asset_guid = inputs
                .overrides
                .slot_to_asset_guid
                .get(slot_idx)
                .copied()
                .unwrap_or(0);
            let slot_key = sample.slot_id.map_or(u32::MAX, |s| s.0);
            let cur_norm = if sample.normalized_time.is_finite() {
                sample.normalized_time.clamp(0.0, 1.0)
            } else {
                0.0
            };
            let prev_opt = self
                .prev_root_samples
                .iter()
                .find(|e| {
                    e.slot_key == slot_key
                        && e.layer_index == sample.layer_id.0
                        && e.clip_slot == sample.clip_slot
                        && e.asset_guid == asset_guid
                })
                .map(|e| e.prev_norm_time);

            self.next_root_samples.push(RootSampleCursorSnapshot {
                slot_key,
                layer_index: sample.layer_id.0,
                clip_slot: sample.clip_slot,
                asset_guid,
                prev_norm_time: cur_norm,
            });

            if !inputs.apply_root_motion {
                continue;
            }
            let Some(clip) = inputs.clips.resolve_clip(asset_guid) else {
                continue;
            };
            let Some(ref rm_track) = clip.root_motion_track else {
                continue;
            };

            let dur = if clip.duration_secs.is_finite() && clip.duration_secs > 1e-4 {
                clip.duration_secs
            } else {
                1.0
            };
            let prev_n = match prev_opt {
                Some(p) => p,
                None => {
                    // Check for a phase-locked sibling clip already active on this layer/slot in the
                    // prior frame (e.g., SyncGroup transitions or 2D BlendSpace triangle entry).
                    let sibling_prev = self
                        .prev_root_samples
                        .iter()
                        .find(|e| e.slot_key == slot_key && e.layer_index == sample.layer_id.0)
                        .and_then(|prev_sib| {
                            inputs
                                .eval_output
                                .samples
                                .iter()
                                .find(|s| {
                                    s.layer_id == sample.layer_id
                                        && s.slot_id == sample.slot_id
                                        && s.clip_slot == prev_sib.clip_slot
                                        && (s.normalized_time - cur_norm).abs() < 1e-3
                                })
                                .map(|_| prev_sib.prev_norm_time)
                        });
                    if let Some(sp) = sibling_prev {
                        sp
                    } else if inputs.dt.is_finite() && inputs.dt > 0.0 {
                        (cur_norm - (inputs.dt / dur).clamp(0.0, 1.0)).rem_euclid(1.0)
                    } else {
                        cur_norm
                    }
                }
            };
            if primary_track.is_none() {
                primary_track = Some((clip, prev_n));
            }
            let step_delta = extract_root_motion_interval(
                rm_track,
                dur,
                clip.looping,
                prev_n,
                cur_norm,
                sample.root_motion_mode,
                sample.mirror,
            );
            local_trans += step_delta.translation * sample.weight;
            accum_yaw += step_delta.yaw_delta_rad() * sample.weight;
            total_w += sample.weight;
        }

        std::mem::swap(&mut self.prev_root_samples, &mut self.next_root_samples);

        if !inputs.apply_root_motion || total_w <= POSE_WEIGHT_EPSILON {
            return RootMotionDelta::default();
        }
        if total_w > 1.0 {
            let inv = total_w.recip();
            local_trans *= inv;
            accum_yaw *= inv;
        }

        let entity_rot = safe_normalize_quat(inputs.entity_rot);
        let mut world_delta = RootMotionDelta {
            translation: entity_rot * local_trans,
            rotation: Quat::from_rotation_y(accum_yaw),
        };

        if let Some(win) = inputs.eval_output.warp_windows.first()
            && let Some(warp_lookup) = inputs.bindings.warp_targets
            && let Some(target) = warp_lookup.resolve_warp_target(win.target_id)
        {
            let (track_info, prev_n) = match primary_track {
                Some((clip, p)) => (
                    clip.root_motion_track
                        .as_ref()
                        .map(|t| (t, clip.duration_secs)),
                    Some(p),
                ),
                None => (None, None),
            };
            world_delta = MotionWarpSolver::solve_step(
                inputs.entity_pos,
                entity_rot,
                world_delta,
                *win,
                target,
                prev_n,
                track_info,
            );
        }

        world_delta
    }
}
