// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI pointer/ray hit-testing (`inv_world_matrix_2d`, `hit_test_padding`, CPU-only
//! `alpha_hit_test_threshold`, `WorldSpace`/XR rays) and DOM `Capture -> Target -> Bubble`
//! event propagation with `stopPropagation` and `UiEventTrace` (`U3.1`).

pub mod dispatch;
pub mod hit_test;
#[cfg(test)]
mod tests;

pub use dispatch::{
    UiEventControl, UiEventKind, UiEventPhase, UiEventTrace, UiEventTraceEntry, UiRoutedEvent,
    dispatch_dom_event,
};
pub use hit_test::{
    AffineMatrix2D, ResolvedHitTransform, UiAdvancedHitContext, UiAdvancedHitOutcome,
    UiAdvancedHitProbe, WorldSpaceCanvasPlane, WorldSpaceRay, WorldSpaceRayHit,
    compute_hierarchy_transforms_2d, hit_test_advanced, project_world_ray_to_canvas_px,
};
