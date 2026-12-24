// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! UI integration tests for the declarative Template Variant Catalog and clickable
//! Screen Flow Prototype pane (no Play mode required).

use super::super::*;
use super::timeline::DesignerTestHarness;

#[test]
fn test_prototype_pane_drives_screen_flow_and_variant_matrix_without_play() {
    let world = ae_ecs::World::new();
    let mut h = DesignerTestHarness::new();
    assert!(!h.state.show_prototype_pane);

    // Open Prototype pane via toolbar toggle.
    h.click_and_render(UI_DESIGNER_TAG_PROTO_TOGGLE_BTN, &world, &[]);
    assert!(h.state.show_prototype_pane);
    assert!(
        h.tree
            .find_node_by_tag(UI_DESIGNER_TAG_PROTO_PANEL)
            .is_some()
    );

    // Start live preview without emitting any Play-mode EngineUiAction.
    h.click_and_render(UI_DESIGNER_TAG_PROTO_RUN_BTN, &world, &[]);
    assert!(h.state.flow_prototype.active);
    assert_eq!(h.state.flow_prototype.current_screen(), Some("main_menu"));

    // Click route 0 (open_settings -> Push settings).
    h.click_and_render(make_proto_route_tag(0), &world, &[]);
    assert_eq!(
        h.state.flow_prototype.stack_screen_ids(),
        vec!["main_menu", "settings"]
    );

    // Click Back to pop settings back to main_menu.
    h.click_and_render(UI_DESIGNER_TAG_PROTO_BACK_BTN, &world, &[]);
    assert_eq!(h.state.flow_prototype.stack_screen_ids(), vec!["main_menu"]);

    // Click variant option (axis 0 = Size, opt 2 = Large).
    h.click_and_render(make_proto_variant_tag(0, 2), &world, &[]);
    assert_eq!(
        h.state
            .template_catalog
            .selected()
            .and_then(|e| e.active_variants.get("Size"))
            .map(String::as_str),
        Some("Large")
    );

    // Stop preview and verify no Play/EngineUiAction was ever emitted.
    h.click_and_render(UI_DESIGNER_TAG_PROTO_RUN_BTN, &world, &[]);
    assert!(!h.state.flow_prototype.active);
    assert!(h.bus.drain().next().is_none());

    // Close Prototype pane via toolbar toggle.
    h.click_and_render(UI_DESIGNER_TAG_PROTO_TOGGLE_BTN, &world, &[]);
    assert!(!h.state.show_prototype_pane);
    assert!(
        h.tree
            .find_node_by_tag(UI_DESIGNER_TAG_PROTO_PANEL)
            .is_none()
    );
}

#[test]
fn test_prototype_pane_disk_import_and_usage_scan_actions() {
    let world = ae_ecs::World::new();
    let mut h = DesignerTestHarness::new();
    h.click_and_render(UI_DESIGNER_TAG_PROTO_TOGGLE_BTN, &world, &[]);

    h.bus.drain();
    h.click_and_render(UI_DESIGNER_TAG_PROTO_FLOW_LOAD, &world, &[]);
    h.click_and_render(UI_DESIGNER_TAG_PROTO_FLOW_SAVE, &world, &[]);
    h.click_and_render(UI_DESIGNER_TAG_PROTO_TPL_LOAD, &world, &[]);
    h.click_and_render(UI_DESIGNER_TAG_PROTO_TPL_SAVE, &world, &[]);
    for idx in 0..5 {
        h.click_and_render(make_ui_import_tag(idx), &world, &[]);
    }
    h.click_and_render(UI_DESIGNER_TAG_PROTO_SCAN_USAGE, &world, &[]);

    let actions: Vec<_> = h.bus.drain().collect();
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenLoadDialog(
            UiDesignerAssetKind::Flow
        ))
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::OpenSaveDialog(
            UiDesignerAssetKind::Template
        ))
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::ImportUiAssetDialog(
            UiAssetImportKind::Psd
        ))
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::ImportUiAssetDialog(
            UiAssetImportKind::Svg
        ))
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::ScanUiAssetUsage)
    )));
}

#[test]
fn test_usage_scanner_filters_and_row_clicks_emit_diff() {
    use ae_uidesign::{UiUsageFilterMode, UiUsageScanSummary};

    let world = ae_ecs::World::new();
    let mut h = DesignerTestHarness::new();
    h.state.usage_scan_summary = Some(UiUsageScanSummary {
        doc_count: 3,
        edge_count: 1,
        orphan_count: 1,
        edges: vec![(
            "ui/main.aeuitree".to_owned(),
            "ui/button.aeuitemplate".to_owned(),
        )],
        orphans: vec!["ui/unused.aeuitree".to_owned()],
    });
    h.click_and_render(UI_DESIGNER_TAG_PROTO_TOGGLE_BTN, &world, &[]);
    h.bus.drain();

    // All mode shows both edge and orphan rows.
    assert!(h.tree.find_node_by_tag(make_usage_edge_tag(0)).is_some());
    assert!(h.tree.find_node_by_tag(make_usage_orphan_tag(0)).is_some());

    // Filter to Edges only hides orphan row.
    h.click_and_render(UI_DESIGNER_TAG_USAGE_FILTER_EDGES, &world, &[]);
    assert_eq!(h.state.usage_filter, UiUsageFilterMode::Edges);
    assert!(h.tree.find_node_by_tag(make_usage_edge_tag(0)).is_some());
    assert!(h.tree.find_node_by_tag(make_usage_orphan_tag(0)).is_none());

    // Clicking edge row emits ComputeFileGitDiff for the source path.
    h.click_and_render(make_usage_edge_tag(0), &world, &[]);
    assert!(h.bus.drain().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::ComputeFileGitDiff(p))
            if p.as_path() == std::path::Path::new("ui/main.aeuitree")
    )));

    // Filter to Orphans only hides edge row and clicking orphan emits ComputeFileGitDiff.
    h.click_and_render(UI_DESIGNER_TAG_USAGE_FILTER_ORPHANS, &world, &[]);
    assert_eq!(h.state.usage_filter, UiUsageFilterMode::Orphans);
    assert!(h.tree.find_node_by_tag(make_usage_edge_tag(0)).is_none());
    h.click_and_render(make_usage_orphan_tag(0), &world, &[]);
    assert!(h.bus.drain().any(|a| matches!(
        a,
        crate::ui::types::EngineUiAction::UiDesigner(UiDesignerHostAction::ComputeFileGitDiff(p))
            if p.as_path() == std::path::Path::new("ui/unused.aeuitree")
    )));
}
