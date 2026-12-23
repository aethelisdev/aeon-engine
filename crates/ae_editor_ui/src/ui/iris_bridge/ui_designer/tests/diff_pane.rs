// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI integration tests for the declarative Visual Git Diff preview pane.

use super::super::*;
use super::timeline::DesignerTestHarness;
use ae_uidesign::compute_text_diff_summary;

#[test]
fn test_diff_preview_pane_toggle_renders_and_clears() {
    let world = ae_ecs::World::new();
    let mut h = DesignerTestHarness::new();
    assert!(!h.state.show_diff_pane);

    h.state.asset_diff_preview = compute_text_diff_summary("a\nb", "a\nc\nd");
    h.click_and_render(UI_DESIGNER_TAG_DIFF_TOGGLE_BTN, &world, &[]);
    assert!(h.state.show_diff_pane);
    assert!(
        h.tree
            .find_node_by_tag(UI_DESIGNER_TAG_DIFF_PANEL)
            .is_some()
    );

    h.click_and_render(UI_DESIGNER_TAG_DIFF_CLEAR_BTN, &world, &[]);
    assert!(h.state.asset_diff_preview.is_clean());
    assert!(h.state.asset_diff_preview.lines.is_empty());

    h.bus.drain();
    h.click_and_render(UI_DESIGNER_TAG_DIFF_OPEN_BTN, &world, &[]);
    assert!(h.bus.drain().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenGitDiffDialog)
    )));

    h.click_and_render(UI_DESIGNER_TAG_DIFF_TOGGLE_BTN, &world, &[]);
    assert!(!h.state.show_diff_pane);
    assert!(
        h.tree
            .find_node_by_tag(UI_DESIGNER_TAG_DIFF_PANEL)
            .is_none()
    );
}
