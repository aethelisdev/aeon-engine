// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end integration test for [`UiDebuggerState`], verifying unified reporting of
//! [`DirtyReason`], [`StyleSourceTrace`], per-widget CPU microsecond costs, touch-slop
//! [`UiHitTestProbe`] bounds, [`BindingDiagnostic`], and DOM event propagation traces.

use ae_ecs::World;
use ae_plugin_api::{
    Parent, UiAnchor, UiCanvas, UiDirtyFlags, UiElement, UiLayoutDirection, UiRect,
};
use ae_ui::core::layout_solver::{SafeAreaInsets, UiLayoutSolveContext, UiLayoutSolver};
use ae_ui::core::traits::MonospaceMockTextMeasurer;
use ae_ui::core::{DirtyReason, UiDirtyTracker, UiHitTestRejectReason, UiWidgetCostPhase};
use ae_ui::flow::{LocalPlayerId, UiEventControl, UiEventKind, UiEventPhase, dispatch_dom_event};
use ae_ui::live_debugger::{
    MAX_EVENT_TRACE_HISTORY, UiDebuggerState, format_dirty_reason, format_event_phase,
    format_reject_reason, format_style_origin_summary,
};
use ae_ui::reactive::binding::{
    BindingDiagnostic, BindingDiagnosticKind, BindingDiagnosticSeverity,
};
use ae_ui::reactive::style::{
    StyleRuleOrigin, UiStyleDeclValue, UiStyleEngine, UiStyleOverrideMask, UiStyleProperty,
    UiStyleRef, UiStyleRule, UiStyleRuleDecl, UiStyleSheetAsset, UiThemeAsset, UiThemeMode,
    UiTokenValue,
};
use ae_ui::widgets::register_atomic_widgets;

#[test]
fn test_live_debugger_reports_dirty_style_cpu_hit_test_binding_and_events() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(), UiDirtyFlags::clean()));
    let container = world.spawn((
        Parent(canvas),
        UiElement {
            z_index: 1,
            raycast_target: false,
            ..UiElement::new(UiAnchor::TopLeft, [100.0, 100.0], [200.0, 200.0])
        },
        UiDirtyFlags::clean(),
    ));
    let button = world.spawn((
        Parent(container),
        UiElement {
            z_index: 2,
            hit_test_padding: [10.0; 4],
            ..UiElement::new(UiAnchor::TopLeft, [50.0, 50.0], [24.0, 24.0])
        },
        UiStyleRef {
            element_type: "UiButton".to_string(),
            classes: vec!["primary".to_string()],
            override_mask: UiStyleOverrideMask::NONE.with(UiStyleProperty::CornerRadius),
            local_overrides: ae_ui::core::UiResolvedWidgetStyle {
                corner_radius: Some(12.0),
                ..Default::default()
            },
            ..UiStyleRef::default()
        },
        UiDirtyFlags::clean(),
    ));

    // Apply stylesheet + theme cascade so StyleSourceTrace contains both rule and local override.
    let mut theme = UiThemeAsset::new("DefaultTheme", UiThemeMode::Dark);
    theme.insert_token("color.accent", UiTokenValue::Color([0.12, 0.56, 0.96, 1.0]));
    let mut sheet = UiStyleSheetAsset::new("HudStyles");
    sheet.rules.push(UiStyleRule {
        selector: ".primary".to_string(),
        declarations: vec![UiStyleRuleDecl {
            property: UiStyleProperty::BackgroundColor,
            value: UiStyleDeclValue::TokenRef("color.accent".to_string()),
        }],
    });
    let mut style_engine = UiStyleEngine::new();
    style_engine.set_theme(theme).expect("valid theme");
    style_engine.upsert_stylesheet(sheet).expect("valid sheet");
    let mut registry = ae_ui::core::UiWidgetRegistry::new();
    register_atomic_widgets(&mut registry);

    let mut dirty = UiDirtyTracker::new();
    dirty.mark_dirty(
        &mut world,
        button,
        UiDirtyFlags {
            layout_dirty: true,
            paint_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::TextChanged,
    );
    dirty.mark_dirty(
        &mut world,
        button,
        UiDirtyFlags {
            style_dirty: true,
            paint_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::StyleChanged,
    );
    let _ = style_engine.apply_cascade_to_world(
        &mut world,
        &registry,
        Some(&mut dirty),
        UiLayoutDirection::Ltr,
    );

    // Solve layout and capture unified debugger telemetry.
    let measurer = MonospaceMockTextMeasurer::default();
    let mut solver = UiLayoutSolver::new();
    let layout = solver.solve_canvas(
        &world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 640.0, 480.0),
            dpi_scale: 1.0,
            safe_area: SafeAreaInsets::default(),
            default_direction: UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        },
    );

    let mut debugger = UiDebuggerState::new();
    debugger.enabled = true;
    let entities = layout.ordered_entities();
    debugger.record_dirty_snapshot(&dirty, entities);
    debugger.record_style_traces(&style_engine, entities);
    debugger.record_cpu_us(button, UiWidgetCostPhase::Layout, 18.25);
    debugger.record_cpu_us(button, UiWidgetCostPhase::StyleCascade, 6.75);
    debugger.record_cpu_us(button, UiWidgetCostPhase::DrawEmit, 15.0);
    debugger.record_cpu_us(button, UiWidgetCostPhase::EventDispatch, -4.0);
    debugger.set_binding_diagnostics(vec![BindingDiagnostic {
        binding_id: 7,
        severity: BindingDiagnosticSeverity::Warning,
        kind: BindingDiagnosticKind::MissingPath {
            view_model: "player".to_string(),
            path: "missing_stat".to_string(),
        },
        message: "Unresolved binding path: player.missing_stat".to_string(),
    }]);

    // Click inside 10px touch slop padding (outside visual [38..62], inside [28..72]).
    let picked = debugger.pick_at(&world, &layout, [32.0, 32.0]);
    assert_eq!(picked, Some(button));
    assert_eq!(debugger.selected_entity, Some(button));

    // Dispatch DOM click event across hierarchy and record trace.
    let ev_trace = dispatch_dom_event(
        &world,
        button,
        UiEventKind::PointerDown { button: 0 },
        LocalPlayerId(0),
        [32.0, 32.0],
        |_| UiEventControl::Continue,
    );
    debugger.push_event_trace(ev_trace);

    let report = debugger.inspect_node(button);
    assert!(report.dirty_reasons.contains(&DirtyReason::TextChanged));
    assert!(report.dirty_reasons.contains(&DirtyReason::StyleChanged));
    assert_eq!(format_dirty_reason(DirtyReason::TextChanged), "TextChanged");

    let style_trace = report.style_trace.expect("style trace recorded");
    let bg_origin = style_trace
        .sources
        .get(&UiStyleProperty::BackgroundColor)
        .expect("bg origin present");
    assert_eq!(
        format_style_origin_summary(bg_origin),
        "HudStyles[0] .primary (color.accent)"
    );
    assert_eq!(
        style_trace.sources.get(&UiStyleProperty::CornerRadius),
        Some(&StyleRuleOrigin::LocalStyleRefOverride)
    );
    assert_eq!(
        format_style_origin_summary(&StyleRuleOrigin::LocalStyleRefOverride),
        "LocalStyleRefOverride"
    );

    assert!((report.cpu_cost.total_us() - 40.0).abs() < 1e-9);
    assert_eq!(report.cpu_cost.event_us, 0.0);

    let probe = report.hit_probe.expect("hit probe present");
    assert!(probe.matched);
    assert!(probe.hit_test_rect.width() > probe.rect.width());
    assert_eq!(
        format_reject_reason(UiHitTestRejectReason::RaycastDisabled),
        "Raycast Disabled"
    );

    assert_eq!(report.global_binding_diagnostics.len(), 1);
    assert_eq!(report.event_steps.len(), 1);
    assert_eq!(report.event_steps[0].phase, UiEventPhase::Target);
    assert_eq!(format_event_phase(UiEventPhase::Target), "Target");

    // Negative / boundary checks: NaN pick, bounded event ring, clear_frame_samples preserves flags.
    assert_eq!(debugger.pick_at(&world, &layout, [f32::NAN, 0.0]), None);
    for _ in 0..(MAX_EVENT_TRACE_HISTORY + 10) {
        debugger.push_event_trace(dispatch_dom_event(
            &world,
            button,
            UiEventKind::PointerDown { button: 0 },
            LocalPlayerId(0),
            [32.0, 32.0],
            |_| UiEventControl::Continue,
        ));
    }
    assert_eq!(debugger.recent_events.len(), MAX_EVENT_TRACE_HISTORY);

    debugger.selected_entity = Some(button);
    debugger.clear_frame_samples();
    assert!(debugger.enabled);
    assert!(debugger.show_hit_test_overlay);
    assert_eq!(debugger.selected_entity, Some(button));
    assert!(debugger.recent_events.is_empty());
    assert!(debugger.style_traces.is_empty());
    assert_eq!(debugger.cpu_profiler.recorded_entity_count(), 0);
}

#[test]
fn test_default_ui_widget_registry_contains_builtin_atomic_and_composite_widgets() {
    let reg = ae_ui::default_ui_widget_registry();
    let types = reg.registered_types();
    assert!(types.contains(&"UiPanel"));
    assert!(types.contains(&"UiSpinBox"));
    assert!(types.contains(&"UiColorPicker"));
    assert!(types.contains(&"UiVirtualList"));
    assert!(std::ptr::eq(reg, ae_ui::default_ui_widget_registry()));
}
