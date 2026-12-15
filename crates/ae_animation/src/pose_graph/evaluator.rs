// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime stateful evaluator for topological `PoseGraph` pipelines & depth-guarded sub-graphs.

use super::types::{CompiledPoseGraph, MAX_SUBGRAPH_DEPTH, PoseGraphLibrary, PoseNodeKind};
use crate::cursor_sampler::{ClipSamplingCursor, sample_clip_cached_into};
use crate::inertialization::InertializationSolver;
use crate::motion_matching::{MotionMatcherState, MotionQuery};
use crate::motion_warp::{
    RootMotionDelta, cancel_extracted_root_in_pose, extract_root_motion_interval,
};
use crate::pose::{
    AdditiveMeshScratch, JointMask, POSE_WEIGHT_EPSILON, PoseBuffer, apply_additive_pose,
    blend_override_masked,
};
use crate::pose_evaluator::ClipAssetLookup;
use crate::sampler::normalize_sample_time;
use crate::skeleton::Skeleton;
use ae_animator::{InertializationRequest, LayerBlendMode, RootMotionMode};
use glam::Quat;

/// Per-frame evaluation inputs passed into [`PoseGraphEvaluator::evaluate_into`].
pub struct PoseGraphRuntimeContext<'a, C: ClipAssetLookup + ?Sized> {
    /// Character target skeleton hierarchy.
    pub skeleton: &'a Skeleton,
    /// Number of parallel morph target channels.
    pub morph_count: usize,
    /// Clip asset storage resolving 64-bit clip GUIDs.
    pub clips: &'a C,
    /// Frame delta time in seconds (`>= 0.0`).
    pub dt: f32,
    /// Controller scalar parameter snapshot (`ParamId::index() -> f32`).
    pub float_params: &'a [f32],
    /// Live Motion Matching trajectory & tag query.
    pub motion_query: MotionQuery,
    /// Enables root-motion delta extraction across leaf clip & MotionMatch nodes.
    pub apply_root_motion: bool,
}

#[derive(Debug, Clone, Default)]
struct ClipPlayNodeState {
    time_secs: f32,
    cursor: ClipSamplingCursor,
}

#[derive(Debug, Clone, Default)]
struct InertNodeState {
    solver: InertializationSolver,
    prev_pose: PoseBuffer,
    last_trigger_high: bool,
}

#[derive(Debug, Clone, Default)]
struct GraphFrameState {
    bound_graph_guid: u64,
    node_poses: Vec<PoseBuffer>,
    cached_poses: Vec<PoseBuffer>,
    clip_states: Vec<ClipPlayNodeState>,
    matchers: Vec<MotionMatcherState>,
    inert_states: Vec<InertNodeState>,
    tmp_a: PoseBuffer,
    tmp_b: PoseBuffer,
    sub_pose_scratch: PoseBuffer,
    root_deltas: Vec<RootMotionDelta>,
}

/// Zero-steady-state-allocation evaluator for free [`super::PoseGraphAsset`]s & linked sub-graphs.
#[derive(Debug, Clone, Default)]
pub struct PoseGraphEvaluator {
    frames: Vec<GraphFrameState>,
    mesh_scratch: AdditiveMeshScratch,
}

impl PoseGraphEvaluator {
    /// Creates an empty [`PoseGraphEvaluator`] reserving capacity on first evaluation.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates `graph_guid` inside `library`, writing local skeletal transforms + morph weights
    /// into `out_pose` and returning combined root-motion delta for this frame.
    ///
    /// Gracefully outputs skeleton bind pose when `graph_guid` is unregistered, invalid, or exceeds
    /// [`MAX_SUBGRAPH_DEPTH`].
    pub fn evaluate_into<C: ClipAssetLookup + ?Sized>(
        &mut self,
        library: &PoseGraphLibrary,
        graph_guid: u64,
        ctx: &PoseGraphRuntimeContext<'_, C>,
        out_pose: &mut PoseBuffer,
    ) -> RootMotionDelta {
        out_pose.reset_to_bind_pose(ctx.skeleton, ctx.morph_count);
        if self.frames.len() <= MAX_SUBGRAPH_DEPTH {
            self.frames
                .resize_with(MAX_SUBGRAPH_DEPTH + 1, GraphFrameState::default);
        }
        self.evaluate_at_depth(library, graph_guid, 0, ctx, out_pose)
    }

    fn evaluate_at_depth<C: ClipAssetLookup + ?Sized>(
        &mut self,
        library: &PoseGraphLibrary,
        graph_guid: u64,
        depth: usize,
        ctx: &PoseGraphRuntimeContext<'_, C>,
        out_pose: &mut PoseBuffer,
    ) -> RootMotionDelta {
        if depth >= MAX_SUBGRAPH_DEPTH {
            return RootMotionDelta::default();
        }
        let Some(graph) = library.graph(graph_guid) else {
            return RootMotionDelta::default();
        };
        if !graph.is_valid() || graph.eval_order.is_empty() {
            return RootMotionDelta::default();
        }

        let j_count = ctx.skeleton.len();
        let m_count = ctx.morph_count;
        let node_count = graph.nodes.len();
        prepare_frame_buffers(&mut self.frames[depth], graph, j_count, m_count);

        let safe_dt = if ctx.dt.is_finite() && ctx.dt > 0.0 {
            ctx.dt
        } else {
            0.0
        };
        let mut combined_rm = RootMotionDelta::default();

        for &node_idx in &graph.eval_order {
            if node_idx >= node_count {
                continue;
            }
            match &graph.nodes[node_idx] {
                PoseNodeKind::RestPose => {
                    self.frames[depth].node_poses[node_idx]
                        .reset_to_bind_pose(ctx.skeleton, m_count);
                    self.frames[depth].root_deltas[node_idx] = RootMotionDelta::default();
                }
                PoseNodeKind::Clip {
                    clip_guid,
                    speed,
                    looping,
                } => {
                    let rm = eval_clip_node(
                        &mut self.frames[depth],
                        node_idx,
                        *clip_guid,
                        *speed,
                        *looping,
                        safe_dt,
                        ctx,
                    );
                    combined_rm = accumulate_rm(combined_rm, rm, 1.0);
                }
                PoseNodeKind::MotionMatch {
                    database_index,
                    required_tags_mask,
                    excluded_tags_mask,
                    inertial_duration_secs,
                } => {
                    let rm = eval_motion_match_node(
                        &mut self.frames[depth],
                        node_idx,
                        MotionMatchNodeArgs {
                            library,
                            database_index: *database_index,
                            required_tags_mask: *required_tags_mask,
                            excluded_tags_mask: *excluded_tags_mask,
                            inertial_duration_secs: *inertial_duration_secs,
                            safe_dt,
                        },
                        ctx,
                    );
                    combined_rm = accumulate_rm(combined_rm, rm, 1.0);
                }
                PoseNodeKind::BlendTwo {
                    input_a,
                    input_b,
                    alpha_param,
                    default_alpha,
                } => {
                    let alpha = resolve_param_unit(ctx.float_params, *alpha_param, *default_alpha);
                    eval_blend_two_node(
                        &mut self.frames[depth],
                        node_idx,
                        input_a.0,
                        input_b.0,
                        alpha,
                    );
                }
                PoseNodeKind::LayeredBlendPerBone {
                    base,
                    overlay,
                    mask_index,
                    weight_param,
                    default_weight,
                    blend_mode,
                } => {
                    let w = resolve_param_unit(ctx.float_params, *weight_param, *default_weight);
                    let mask = library.masks.get(*mask_index);
                    eval_layered_per_bone_node(
                        &mut self.frames[depth],
                        &mut self.mesh_scratch,
                        node_idx,
                        LayeredBlendSpec {
                            base_idx: base.0,
                            overlay_idx: overlay.0,
                            weight: w,
                            mask,
                            blend_mode: *blend_mode,
                            skeleton: ctx.skeleton,
                        },
                    );
                }
                PoseNodeKind::AdditiveBlend {
                    base,
                    additive,
                    alpha_param,
                    default_alpha,
                    space,
                } => {
                    let alpha = resolve_param_unit(ctx.float_params, *alpha_param, *default_alpha);
                    eval_layered_per_bone_node(
                        &mut self.frames[depth],
                        &mut self.mesh_scratch,
                        node_idx,
                        LayeredBlendSpec {
                            base_idx: base.0,
                            overlay_idx: additive.0,
                            weight: alpha,
                            mask: None,
                            blend_mode: LayerBlendMode::Additive(*space),
                            skeleton: ctx.skeleton,
                        },
                    );
                }
                PoseNodeKind::SaveCachedPose { input, slot_index } => {
                    let src = input.0;
                    let frame = &mut self.frames[depth];
                    if src < frame.node_poses.len() && *slot_index < frame.cached_poses.len() {
                        frame.tmp_a.copy_from(&frame.node_poses[src]);
                        frame.cached_poses[*slot_index].copy_from(&frame.tmp_a);
                        frame.node_poses[node_idx].copy_from(&frame.tmp_a);
                    }
                }
                PoseNodeKind::UseCachedPose { slot_index } => {
                    let frame = &mut self.frames[depth];
                    if let Some(src_cache) = frame.cached_poses.get(*slot_index) {
                        frame.tmp_a.copy_from(src_cache);
                        frame.node_poses[node_idx].copy_from(&frame.tmp_a);
                    } else {
                        frame.node_poses[node_idx].reset_to_bind_pose(ctx.skeleton, m_count);
                    }
                }
                PoseNodeKind::LinkedSubGraph { sub_graph_guid } => {
                    let mut sub_out = std::mem::take(&mut self.frames[depth].sub_pose_scratch);
                    let rm = self.evaluate_at_depth(
                        library,
                        *sub_graph_guid,
                        depth + 1,
                        ctx,
                        &mut sub_out,
                    );
                    self.frames[depth].node_poses[node_idx].copy_from(&sub_out);
                    self.frames[depth].sub_pose_scratch = sub_out;
                    combined_rm = accumulate_rm(combined_rm, rm, 1.0);
                }
                PoseNodeKind::Inertialize {
                    input,
                    duration_secs,
                    trigger_param,
                } => {
                    let trig = trigger_param
                        .and_then(|pi| ctx.float_params.get(pi).copied())
                        .is_some_and(|v| v > 0.5);
                    eval_inertialize_node(
                        &mut self.frames[depth],
                        node_idx,
                        input.0,
                        *duration_secs,
                        trig,
                        safe_dt,
                    );
                }
            }
        }

        if let Some(final_node) = self.frames[depth].node_poses.get(graph.output_node) {
            out_pose.copy_from(final_node);
        }
        combined_rm
    }
}

fn prepare_frame_buffers(
    frame: &mut GraphFrameState,
    graph: &CompiledPoseGraph,
    j_count: usize,
    m_count: usize,
) {
    let n = graph.nodes.len();
    if frame.bound_graph_guid != graph.guid {
        frame.bound_graph_guid = graph.guid;
        frame.clip_states.clear();
        frame.matchers.clear();
        frame.inert_states.clear();
    }
    if frame.node_poses.len() != n {
        frame.node_poses.resize_with(n, PoseBuffer::default);
    }
    for pb in &mut frame.node_poses {
        pb.resize(j_count, m_count);
    }
    if frame.cached_poses.len() != graph.cache_slot_count {
        frame
            .cached_poses
            .resize_with(graph.cache_slot_count, PoseBuffer::default);
    }
    for cp in &mut frame.cached_poses {
        cp.resize(j_count, m_count);
    }
    if frame.clip_states.len() != n {
        frame.clip_states.resize_with(n, ClipPlayNodeState::default);
    }
    if frame.matchers.len() != n {
        frame.matchers.resize_with(n, MotionMatcherState::default);
    }
    if frame.inert_states.len() != n {
        frame.inert_states.resize_with(n, InertNodeState::default);
    }
    for st in &mut frame.inert_states {
        st.prev_pose.resize(j_count, m_count);
    }
    frame.tmp_a.resize(j_count, m_count);
    frame.tmp_b.resize(j_count, m_count);
    frame.sub_pose_scratch.resize(j_count, m_count);
    frame.root_deltas.resize(n, RootMotionDelta::default());
}

fn resolve_param_unit(params: &[f32], idx_opt: Option<usize>, fallback: f32) -> f32 {
    let raw = idx_opt
        .and_then(|i| params.get(i).copied())
        .unwrap_or(fallback);
    if raw.is_finite() {
        raw.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

fn eval_clip_node<C: ClipAssetLookup + ?Sized>(
    frame: &mut GraphFrameState,
    node_idx: usize,
    clip_guid: u64,
    speed: f32,
    looping: bool,
    safe_dt: f32,
    ctx: &PoseGraphRuntimeContext<'_, C>,
) -> RootMotionDelta {
    let pose = &mut frame.node_poses[node_idx];
    pose.reset_to_bind_pose(ctx.skeleton, ctx.morph_count);
    let Some(clip) = ctx.clips.resolve_clip(clip_guid) else {
        return RootMotionDelta::default();
    };

    let dur = clip.duration_secs.max(1e-4);
    let spd = if speed.is_finite() { speed } else { 1.0 };
    let st = &mut frame.clip_states[node_idx];
    let prev_t = st.time_secs;
    let delta_t = safe_dt * spd;
    let next_t = normalize_sample_time(dur, looping, prev_t + delta_t);
    st.time_secs = next_t;

    sample_clip_cached_into(clip, Some(ctx.skeleton), next_t, None, &mut st.cursor, pose);
    let rm_mode = clip.root_motion.mode;
    cancel_extracted_root_in_pose(
        pose,
        Some(clip),
        clip.root_motion.root_joint_index,
        next_t,
        rm_mode,
    );

    if ctx.apply_root_motion
        && delta_t.abs() > 1e-6
        && let Some(ref track) = clip.root_motion_track
    {
        let rm = extract_root_motion_interval(
            track,
            dur,
            looping,
            (prev_t / dur).clamp(0.0, 1.0),
            (next_t / dur).clamp(0.0, 1.0),
            rm_mode,
            false,
        );
        frame.root_deltas[node_idx] = rm;
        rm
    } else {
        frame.root_deltas[node_idx] = RootMotionDelta::default();
        RootMotionDelta::default()
    }
}

struct MotionMatchNodeArgs<'a> {
    library: &'a PoseGraphLibrary,
    database_index: usize,
    required_tags_mask: u64,
    excluded_tags_mask: u64,
    inertial_duration_secs: f32,
    safe_dt: f32,
}

fn eval_motion_match_node<C: ClipAssetLookup + ?Sized>(
    frame: &mut GraphFrameState,
    node_idx: usize,
    args: MotionMatchNodeArgs<'_>,
    ctx: &PoseGraphRuntimeContext<'_, C>,
) -> RootMotionDelta {
    let inert_st = &mut frame.inert_states[node_idx];
    let pose = &mut frame.node_poses[node_idx];
    inert_st.prev_pose.copy_from(pose);
    pose.reset_to_bind_pose(ctx.skeleton, ctx.morph_count);
    let Some(db) = args.library.databases.get(args.database_index) else {
        return RootMotionDelta::default();
    };

    let mut q = ctx.motion_query;
    q.required_tags_mask |= args.required_tags_mask;
    q.excluded_tags_mask |= args.excluded_tags_mask;

    let matcher = &mut frame.matchers[node_idx];
    let prev_guid = matcher.active_clip_guid;
    let prev_t = matcher.active_time_secs;

    let Some(res) = matcher.step(db, args.safe_dt, q) else {
        return RootMotionDelta::default();
    };
    let Some(clip) = ctx.clips.resolve_clip(res.clip_guid) else {
        return RootMotionDelta::default();
    };

    sample_clip_cached_into(
        clip,
        Some(ctx.skeleton),
        matcher.active_time_secs,
        None,
        &mut frame.clip_states[node_idx].cursor,
        pose,
    );
    let rm_mode = clip.root_motion.mode;
    cancel_extracted_root_in_pose(
        pose,
        Some(clip),
        clip.root_motion.root_joint_index,
        matcher.active_time_secs,
        rm_mode,
    );
    matcher.observe_pose(
        ctx.skeleton,
        pose,
        &db.config().feature_joints,
        args.safe_dt,
    );

    if res.switched && prev_guid.is_some() {
        let dur = if args.inertial_duration_secs > 1e-4 {
            args.inertial_duration_secs
        } else {
            res.inertial_duration_secs
        };
        if dur > 1e-4 {
            inert_st.solver.trigger_transition(
                InertializationRequest {
                    duration: dur,
                    blend_profile_id: None,
                },
                pose,
                None,
            );
        }
    }
    inert_st
        .solver
        .advance_and_apply(args.safe_dt, pose, &mut inert_st.prev_pose);

    if ctx.apply_root_motion
        && prev_guid == Some(res.clip_guid)
        && args.safe_dt > 1e-6
        && let Some(ref track) = clip.root_motion_track
    {
        let dur = clip.duration_secs.max(1e-4);
        extract_root_motion_interval(
            track,
            dur,
            clip.looping,
            (prev_t / dur).clamp(0.0, 1.0),
            (matcher.active_time_secs / dur).clamp(0.0, 1.0),
            RootMotionMode::default(),
            false,
        )
    } else {
        RootMotionDelta::default()
    }
}

fn eval_blend_two_node(
    frame: &mut GraphFrameState,
    node_idx: usize,
    a_idx: usize,
    b_idx: usize,
    alpha: f32,
) {
    if a_idx >= frame.node_poses.len() || b_idx >= frame.node_poses.len() {
        return;
    }
    frame.tmp_a.copy_from(&frame.node_poses[a_idx]);
    frame.tmp_b.copy_from(&frame.node_poses[b_idx]);
    let out = &mut frame.node_poses[node_idx];
    out.copy_from(&frame.tmp_a);
    blend_override_masked(out, &frame.tmp_b, alpha, None);
}

struct LayeredBlendSpec<'a> {
    base_idx: usize,
    overlay_idx: usize,
    weight: f32,
    mask: Option<&'a JointMask>,
    blend_mode: LayerBlendMode,
    skeleton: &'a Skeleton,
}

fn eval_layered_per_bone_node(
    frame: &mut GraphFrameState,
    mesh_scratch: &mut AdditiveMeshScratch,
    node_idx: usize,
    spec: LayeredBlendSpec<'_>,
) {
    if spec.base_idx >= frame.node_poses.len() || spec.overlay_idx >= frame.node_poses.len() {
        return;
    }
    frame.tmp_a.copy_from(&frame.node_poses[spec.base_idx]);
    frame.tmp_b.copy_from(&frame.node_poses[spec.overlay_idx]);
    let out = &mut frame.node_poses[node_idx];
    out.copy_from(&frame.tmp_a);

    if spec.weight <= POSE_WEIGHT_EPSILON {
        return;
    }
    match spec.blend_mode {
        LayerBlendMode::Override => {
            blend_override_masked(out, &frame.tmp_b, spec.weight, spec.mask);
        }
        LayerBlendMode::Additive(space) => {
            apply_additive_pose(
                out,
                &frame.tmp_b,
                spec.weight,
                space,
                spec.mask,
                Some(spec.skeleton),
                mesh_scratch,
            );
        }
    }
}

fn eval_inertialize_node(
    frame: &mut GraphFrameState,
    node_idx: usize,
    input_idx: usize,
    duration_secs: f32,
    trigger_high: bool,
    safe_dt: f32,
) {
    if input_idx >= frame.node_poses.len() {
        return;
    }
    let inert = &mut frame.inert_states[node_idx];
    inert.prev_pose.copy_from(&frame.node_poses[node_idx]);

    frame.tmp_a.copy_from(&frame.node_poses[input_idx]);
    let out = &mut frame.node_poses[node_idx];
    out.copy_from(&frame.tmp_a);

    let rising_edge = trigger_high && !inert.last_trigger_high;
    inert.last_trigger_high = trigger_high;
    if rising_edge {
        inert.solver.trigger_transition(
            InertializationRequest {
                duration: duration_secs.max(0.0),
                blend_profile_id: None,
            },
            &inert.prev_pose,
            None,
        );
    }
    inert
        .solver
        .advance_and_apply(safe_dt, out, &mut inert.prev_pose);
}

fn accumulate_rm(acc: RootMotionDelta, add: RootMotionDelta, weight: f32) -> RootMotionDelta {
    let w = if weight.is_finite() {
        weight.clamp(0.0, 1.0)
    } else {
        0.0
    };
    if w <= POSE_WEIGHT_EPSILON {
        return acc;
    }
    let rot_step = Quat::IDENTITY.slerp(add.rotation, w).normalize();
    RootMotionDelta {
        translation: acc.translation + add.translation * w,
        rotation: (acc.rotation * rot_step).normalize(),
    }
}
