// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Topological Kahn validator & schedule builder for [`PoseGraphAsset`].

use super::types::{CompiledPoseGraph, PoseGraphAsset, PoseGraphDiagnostic, PoseNodeKind};
use std::collections::VecDeque;

impl CompiledPoseGraph {
    /// Compiles and validates `asset` with Kahn topological ordering over node & cache edges.
    ///
    /// Invalid or cyclic graphs record explicit [`PoseGraphDiagnostic`] entries and degrade safely
    /// to empty `eval_order` (returning bind pose without panicking).
    #[must_use]
    pub fn compile(asset: &PoseGraphAsset) -> Self {
        let n = asset.nodes.len();
        let mut diagnostics = Vec::new();
        if asset.output_node.0 >= n {
            diagnostics.push(PoseGraphDiagnostic::InvalidOutputNode);
            return invalid_stub(asset, diagnostics);
        }

        let mut cache_slot_count = 0usize;
        let mut slot_producers: Vec<Option<usize>> = Vec::new();
        for (idx, node) in asset.nodes.iter().enumerate() {
            if let PoseNodeKind::SaveCachedPose { slot_index, .. } = *node {
                if slot_index >= slot_producers.len() {
                    slot_producers.resize(slot_index + 1, None);
                }
                cache_slot_count = cache_slot_count.max(slot_index + 1);
                if slot_producers[slot_index].is_some() {
                    diagnostics.push(PoseGraphDiagnostic::DuplicateCacheSlot { slot_index });
                } else {
                    slot_producers[slot_index] = Some(idx);
                }
            }
        }

        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut in_degree = vec![0usize; n];
        for (idx, node) in asset.nodes.iter().enumerate() {
            for dep in node_upstream_deps(node, &slot_producers)
                .into_iter()
                .flatten()
            {
                if dep >= n {
                    diagnostics.push(PoseGraphDiagnostic::OutOfBoundsInput {
                        node_index: idx,
                        target_index: dep,
                    });
                } else {
                    dependents[dep].push(idx);
                    in_degree[idx] += 1;
                }
            }
            if let PoseNodeKind::UseCachedPose { slot_index } = *node
                && slot_producers.get(slot_index).copied().flatten().is_none()
            {
                diagnostics.push(PoseGraphDiagnostic::MissingCacheProducer {
                    node_index: idx,
                    slot_index,
                });
            }
        }

        let mut queue = VecDeque::new();
        for (idx, &deg) in in_degree.iter().enumerate() {
            if deg == 0 {
                queue.push_back(idx);
            }
        }
        let mut eval_order = Vec::with_capacity(n);
        while let Some(u) = queue.pop_front() {
            eval_order.push(u);
            for &v in &dependents[u] {
                in_degree[v] -= 1;
                if in_degree[v] == 0 {
                    queue.push_back(v);
                }
            }
        }

        if eval_order.len() != n {
            diagnostics.push(PoseGraphDiagnostic::CycleDetected);
            return invalid_stub(asset, diagnostics);
        }

        Self {
            guid: asset.guid,
            nodes: asset.nodes.clone(),
            output_node: asset.output_node.0,
            eval_order,
            cache_slot_count,
            diagnostics,
        }
    }
}

fn invalid_stub(
    asset: &PoseGraphAsset,
    diagnostics: Vec<PoseGraphDiagnostic>,
) -> CompiledPoseGraph {
    CompiledPoseGraph {
        guid: asset.guid,
        nodes: Vec::new(),
        output_node: 0,
        eval_order: Vec::new(),
        cache_slot_count: 0,
        diagnostics,
    }
}

fn node_upstream_deps(node: &PoseNodeKind, slot_producers: &[Option<usize>]) -> [Option<usize>; 2] {
    match node {
        PoseNodeKind::RestPose
        | PoseNodeKind::Clip { .. }
        | PoseNodeKind::MotionMatch { .. }
        | PoseNodeKind::LinkedSubGraph { .. } => [None, None],
        PoseNodeKind::BlendTwo {
            input_a, input_b, ..
        } => [Some(input_a.0), Some(input_b.0)],
        PoseNodeKind::LayeredBlendPerBone { base, overlay, .. } => [Some(base.0), Some(overlay.0)],
        PoseNodeKind::AdditiveBlend { base, additive, .. } => [Some(base.0), Some(additive.0)],
        PoseNodeKind::SaveCachedPose { input, .. } | PoseNodeKind::Inertialize { input, .. } => {
            [Some(input.0), None]
        }
        PoseNodeKind::UseCachedPose { slot_index } => {
            [slot_producers.get(*slot_index).copied().flatten(), None]
        }
    }
}
