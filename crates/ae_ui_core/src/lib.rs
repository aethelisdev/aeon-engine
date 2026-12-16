// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless, deterministic runtime UI core (`dirty`, `traits`, `layout_solver`, `virtual_list`,
//! `world_anchor`) with zero GPU, windowing, or OS clipboard dependencies.

pub mod dirty;
pub mod layout_solver;
pub mod traits;
pub mod virtual_list;
pub mod world_anchor;

pub use dirty::{DirtyReason, EntityDirtyRecord, UiDirtyTracker};
pub use layout_solver::{
    SafeAreaInsets, SolvedCanvasLayout, SolvedNodeLayout, UiLayoutAlign, UiLayoutFlow,
    UiLayoutFlowKind, UiLayoutJustify, UiLayoutSolveContext, UiLayoutSolver,
};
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
