// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data schema, structural diagnostics, and shared library registry for free [`PoseGraphAsset`]s.

use crate::motion_matching::PoseDatabase;
use crate::pose::JointMask;
use ae_animator::{AdditiveSpace, LayerBlendMode};
use serde::{Deserialize, Serialize};

/// Maximum nested `LinkedSubGraph` recursion depth preventing cross-graph cycles cleanly.
pub const MAX_SUBGRAPH_DEPTH: usize = 8;

/// Dense index identifying a node inside [`PoseGraphAsset::nodes`].
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub struct PoseNodeId(pub usize);

/// Directed node operation inside a free [`PoseGraphAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PoseNodeKind {
    /// Emits the skeleton's rest/bind pose and zeroed morph weights.
    RestPose,
    /// Evaluates a single `.aeanim` clip advancing at `dt * speed`.
    Clip {
        /// Persistent 64-bit clip asset GUID.
        clip_guid: u64,
        /// Playback rate multiplier.
        speed: f32,
        /// Loops continuously across clip duration when `true`.
        looping: bool,
    },
    /// Selects & steps the best candidate frame from [`PoseDatabase`] using [`MotionQuery`].
    MotionMatch {
        /// Target [`PoseDatabase`] slot inside [`PoseGraphLibrary`].
        database_index: usize,
        /// Candidate bitflags required on matching frames.
        required_tags_mask: u64,
        /// Candidate bitflags excluded from search results.
        excluded_tags_mask: u64,
        /// Blend duration applied when Motion Matching switches clips or jumps timestamps.
        inertial_duration_secs: f32,
    },
    /// Smooth linear/Slerp two-pose blend driven by `alpha_param` (`[0.0, 1.0]`).
    BlendTwo {
        /// Base input (`alpha = 0.0`).
        input_a: PoseNodeId,
        /// Target input (`alpha = 1.0`).
        input_b: PoseNodeId,
        /// Optional scalar parameter index in [`PoseGraphRuntimeContext::float_params`].
        alpha_param: Option<usize>,
        /// Fallback blend weight when `alpha_param` is unset or out of bounds.
        default_alpha: f32,
    },
    /// Per-bone masked override or Local/Mesh additive layer blend (`JointMask`).
    LayeredBlendPerBone {
        /// Underlying base pose branch.
        base: PoseNodeId,
        /// Overlay pose branch weighted per bone by `mask_index`.
        overlay: PoseNodeId,
        /// Index into [`PoseGraphLibrary::masks`].
        mask_index: usize,
        /// Optional scalar weight multiplier parameter index.
        weight_param: Option<usize>,
        /// Fallback blend weight when `weight_param` is unset.
        default_weight: f32,
        /// Override vs. Local/Mesh additive composition rule.
        blend_mode: LayerBlendMode,
    },
    /// Pure additive pose application (`Local` or `Mesh` space).
    AdditiveBlend {
        /// Underlying base pose.
        base: PoseNodeId,
        /// Delta additive pose added onto `base`.
        additive: PoseNodeId,
        /// Optional scalar parameter driving additive strength `[0.0, 1.0]`.
        alpha_param: Option<usize>,
        /// Fallback strength when `alpha_param` is unset.
        default_alpha: f32,
        /// Local parent-joint vs. character-mesh additive composition.
        space: AdditiveSpace,
    },
    /// Evaluates `input` once per frame and stores its snapshot in `slot_index` for fan-out.
    SaveCachedPose {
        /// Upstream sub-graph to evaluate and snapshot.
        input: PoseNodeId,
        /// Destination cache slot index (`0..cache_slot_count`).
        slot_index: usize,
    },
    /// Reads a previously saved pose from `slot_index` in $O(1)$ without re-evaluating upstream.
    UseCachedPose {
        /// Source cache slot index produced by a matching [`PoseNodeKind::SaveCachedPose`].
        slot_index: usize,
    },
    /// Evaluates an external compiled pose graph stored in [`PoseGraphLibrary`] (`depth < 8`).
    LinkedSubGraph {
        /// Target external pose graph asset GUID.
        sub_graph_guid: u64,
    },
    /// Explicit $C^1$ quintic inertialization gate triggered whenever `trigger_param` changes >0.5.
    Inertialize {
        /// Downstream source pose node being smoothed on transition edges.
        input: PoseNodeId,
        /// Decay horizon in seconds.
        duration_secs: f32,
        /// Optional scalar parameter rising above `0.5` to fire inertialization.
        trigger_param: Option<usize>,
    },
}

/// Authorable free-form pose graph asset compiled deterministically via topological Kahn sorting.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct PoseGraphAsset {
    /// Persistent 64-bit pose graph GUID referenced by `StateMotionAsset::PoseGraph`.
    pub guid: u64,
    /// Human-readable authoring name (excluded from runtime evaluation).
    pub name: String,
    /// Flat node array referenced by [`PoseNodeId`].
    pub nodes: Vec<PoseNodeKind>,
    /// Final sink node yielding the evaluated pose output.
    pub output_node: PoseNodeId,
}

/// Structural validation issue emitted during [`CompiledPoseGraph::compile`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PoseGraphDiagnostic {
    /// `PoseGraphAsset::output_node` lies outside `nodes.len()`.
    InvalidOutputNode,
    /// Node `node_index` points to an out-of-bounds input `target_index`.
    OutOfBoundsInput {
        /// Consumer node index.
        node_index: usize,
        /// Invalid referenced node index.
        target_index: usize,
    },
    /// Two or more [`PoseNodeKind::SaveCachedPose`] nodes write the same `slot_index`.
    DuplicateCacheSlot {
        /// Conflicting cache slot index.
        slot_index: usize,
    },
    /// A [`PoseNodeKind::UseCachedPose`] references a `slot_index` with no producer node.
    MissingCacheProducer {
        /// Consumer node index.
        node_index: usize,
        /// Unproduced cache slot index.
        slot_index: usize,
    },
    /// Topological cycle detected across node inputs and/or `SaveCachedPose`/`UseCachedPose` edges.
    CycleDetected,
}

/// Topologically validated, flat-ordered runtime pose graph free of recursion on internal nodes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompiledPoseGraph {
    /// Persistent 64-bit asset GUID.
    pub guid: u64,
    /// Original node definitions indexed by [`PoseNodeId`].
    pub nodes: Vec<PoseNodeKind>,
    /// Validated sink node index.
    pub output_node: usize,
    /// Flat producer-before-consumer evaluation schedule covering reachable/valid nodes.
    pub eval_order: Vec<usize>,
    /// Total `CachedPose` slot buffers required per evaluation frame.
    pub cache_slot_count: usize,
    /// Structural compiler errors encountered (non-empty disables unsafe cyclic evaluation).
    pub diagnostics: Vec<PoseGraphDiagnostic>,
}

impl CompiledPoseGraph {
    /// Returns `true` when zero structural diagnostics were emitted.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.diagnostics.is_empty()
    }
}

/// Shared asset container storing compiled free [`PoseGraphAsset`]s, [`PoseDatabase`] tables,
/// and reusable [`JointMask`] layers consumed by [`super::PoseGraphEvaluator`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PoseGraphLibrary {
    graphs: Vec<CompiledPoseGraph>,
    /// Pre-baked Motion Matching databases addressed by [`PoseNodeKind::MotionMatch::database_index`].
    pub databases: Vec<PoseDatabase>,
    /// Joint weight masks addressed by [`PoseNodeKind::LayeredBlendPerBone::mask_index`].
    pub masks: Vec<JointMask>,
}

impl PoseGraphLibrary {
    /// Creates an empty [`PoseGraphLibrary`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Compiles and registers `asset` replacing any existing entry sharing `asset.guid`, returning
    /// its dense diagnostics slice.
    pub fn register_graph(&mut self, asset: &PoseGraphAsset) -> Vec<PoseGraphDiagnostic> {
        let compiled = CompiledPoseGraph::compile(asset);
        let diags = compiled.diagnostics.clone();
        if let Some(existing) = self.graphs.iter_mut().find(|g| g.guid == compiled.guid) {
            *existing = compiled;
        } else {
            self.graphs.push(compiled);
        }
        diags
    }

    /// Appends a baked [`PoseDatabase`] returning its assigned index.
    pub fn add_database(&mut self, db: PoseDatabase) -> usize {
        let idx = self.databases.len();
        self.databases.push(db);
        idx
    }

    /// Appends a [`JointMask`] returning its assigned index.
    pub fn add_mask(&mut self, mask: JointMask) -> usize {
        let idx = self.masks.len();
        self.masks.push(mask);
        idx
    }

    /// Resolves a compiled graph by 64-bit `guid`.
    #[must_use]
    pub fn graph(&self, guid: u64) -> Option<&CompiledPoseGraph> {
        self.graphs.iter().find(|g| g.guid == guid)
    }

    /// Returns the count of compiled pose graphs currently registered in this library.
    #[must_use]
    pub fn graph_count(&self) -> usize {
        self.graphs.len()
    }

    /// Clears all graphs, Motion Matching databases, and masks while retaining heap capacity.
    pub fn clear(&mut self) {
        self.graphs.clear();
        self.databases.clear();
        self.masks.clear();
    }
}
