// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless, deterministic runtime UI core (`alpha_mask`, `dirty`, `geometry`, `layout_solver`,
//! `rich_text`, `stats`, `test_driver`, `trace`, `traits`, `virtual_list`, `world_anchor`) with
//! zero GPU, windowing, or OS clipboard dependencies.

pub mod alpha_mask;
pub mod dirty;
pub mod geometry;
pub mod layout_solver;
pub mod rich_text;
pub mod stats;
pub mod test_driver;
pub mod trace;
pub mod traits;
pub mod virtual_list;
pub mod world_anchor;

pub use alpha_mask::{CpuAlphaHitMask, CpuAlphaHitMaskRegistry};
pub use dirty::{DirtyReason, EntityDirtyRecord, UiDirtyTracker};
pub use geometry::{
    UiQuadGeometry, UiRadialFillDirection, UiRadialOrigin, UiTriangleGeometry,
    generate_nine_slice_quads, generate_preserve_aspect_quad, generate_radial_360_triangles,
    generate_tiled_quads,
};
pub use layout_solver::{
    SafeAreaInsets, SolvedCanvasLayout, SolvedNodeLayout, UiLayoutAlign, UiLayoutFlow,
    UiLayoutFlowKind, UiLayoutJustify, UiLayoutSolveContext, UiLayoutSolver,
};
pub use rich_text::{
    FittedRichTextResult, ParsedRichText, RichTextLinkSpan, RichTextSegment, RichTextStyleState,
    UiTextOptions, UiTextOverflowMode, apply_pseudo_localization, measure_and_fit_rich_text,
    parse_rich_text,
};
pub use stats::UiFrameStats;
pub use test_driver::{
    DeterministicPrng, UiFuzzConfig, UiFuzzReport, UiLayoutInvariantViolation, UiTestDriver,
    run_layout_fuzz_suite, run_primitives_fuzz_suite, run_rich_text_fuzz_suite,
};
pub use trace::{UiHitTestProbe, UiHitTestRejectReason, UiInspectorTrace};
pub use traits::{
    MemoryClipboard, MonospaceMockTextMeasurer, UiClipboard, UiFeedbackEvent, UiFeedbackQueue,
    UiMeasuredText, UiTextMeasureRequest, UiTextMeasurer,
};
pub use virtual_list::{
    FenwickExtentTree, UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation,
    VirtualSlotAssignment,
};
pub use world_anchor::{
    UiWorldAnchorOutput, UiWorldAnchorProjectionInput, project_world_anchor,
    resolve_world_anchor_world_pos,
};
