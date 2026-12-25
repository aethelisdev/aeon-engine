// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Design-time template preview overrides, typed variant catalogs, clickable `.aeuiflow`
//! live prototyping, and text UI asset diff summarization.

pub mod asset_diff;
pub mod flow_prototype;
pub mod live_preview;
pub mod preview_overrides;
pub mod productivity;
pub mod template_catalog;

pub use asset_diff::{
    MAX_LCS_DIFF_LINES, UiDiffLine, UiDiffLineKind, UiTextDiffReport, compute_text_diff_summary,
};
pub use flow_prototype::{
    MAX_PROTOTYPE_EVENTS, PrototypePreviewNode, UiFlowPrototypeState, default_demo_flow,
    flow_outcome_label, nav_mode_label, resolve_active_prototype_preview,
};
pub use live_preview::{
    UiSizingReflowPreview, pseudo_lock_to_interaction_state, resolve_locked_pseudo_style,
    solve_sizing_reflow_preview,
};
pub use preview_overrides::{
    MockViewModelPreview, TemplatePreviewSnapshot, apply_instance_override_and_preserve,
    inspect_template_instance_preview,
};
pub use productivity::{
    LIVE_PUSH_MAGIC, LIVE_PUSH_VERSION, LivePushTransport, LoopbackLivePushTransport,
    OverdrawHeatBucket, OverdrawHeatmap, UiDpiScaleCurve, UiDpiScalePoint, UiLivePushPayload,
    UiLocaleOverflowBadge, UiPseudoStateLock, UiSizingMode, compute_overdraw_heatmap,
    decode_live_push_frame, encode_live_push_frame, evaluate_locale_overflow, resolve_axis_extent,
};
pub use template_catalog::{
    MAX_VARIANT_MATRIX_CELLS, UiTemplateCatalogEntry, UiTemplateCatalogState,
};
