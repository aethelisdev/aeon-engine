// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Design-time template preview overrides, typed variant catalogs, clickable `.aeuiflow`
//! live prototyping, and text UI asset diff summarization.

pub mod asset_diff;
pub mod flow_prototype;
pub mod preview_overrides;
pub mod template_catalog;

pub use asset_diff::{
    MAX_LCS_DIFF_LINES, UiDiffLine, UiDiffLineKind, UiTextDiffReport, compute_text_diff_summary,
};
pub use flow_prototype::{
    MAX_PROTOTYPE_EVENTS, UiFlowPrototypeState, default_demo_flow, flow_outcome_label,
    nav_mode_label,
};
pub use preview_overrides::{
    MockViewModelPreview, TemplatePreviewSnapshot, apply_instance_override_and_preserve,
    inspect_template_instance_preview,
};
pub use template_catalog::{
    MAX_VARIANT_MATRIX_CELLS, UiTemplateCatalogEntry, UiTemplateCatalogState,
};
