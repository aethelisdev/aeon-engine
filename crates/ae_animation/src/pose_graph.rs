// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Free `PoseGraph` compiler, topological evaluator, cached pose slots, and linked sub-graphs.

mod compiler;
mod evaluator;
mod types;

pub use evaluator::{PoseGraphEvaluator, PoseGraphRuntimeContext};
pub use types::{
    CompiledPoseGraph, MAX_SUBGRAPH_DEPTH, PoseGraphAsset, PoseGraphDiagnostic, PoseGraphLibrary,
    PoseNodeId, PoseNodeKind,
};
