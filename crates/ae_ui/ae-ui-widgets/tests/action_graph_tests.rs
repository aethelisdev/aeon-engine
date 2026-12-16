// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless integration and negative invariant tests for `.aeuiaction` schemas and
//! cycle-guarded execution.

use ae_ecs::Entity;
use ae_plugin_api::{
    AssetGuid, EntityGuid, UiAnchor, UiAssetHeader, UiAssetHeaderError, UiAssetKind, UiCanvas,
    UiElement,
};
use ae_ui_core::dirty::UiDirtyTracker;
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, UiWidgetRegistry, get_prop_from_table, set_prop_in_table,
};
use ae_ui_core::traits::{MonospaceMockTextMeasurer, UiFeedbackEvent, UiFeedbackQueue};
use ae_ui_flow::action_graph::asset::{
    UiActionGraphAsset, UiActionGraphError, UiActionRule, UiActionTrigger, UiActionValueSource,
    UiNoCodeAction, UiVisibilityActionMode,
};
use ae_ui_flow::action_graph::runtime::{
    UiActionEvent, UiActionExecutionContext, UiActionGraphExecutor,
};
use ae_ui_flow::layers::{LocalPlayerId, UiFocusManager, UiLayerKind, UiLayerStack};
use ae_ui_flow::screen_flow::{UiFlowAsset, UiScreenDescriptor, UiScreenFlowController};
use ae_ui_reactive::binding::{
    BindingDiagnosticKind, BindingDiagnosticSeverity, MAX_PROPAGATION_PASSES, UiBindingEngine,
    UiBindingMode, UiBindingTarget, UiConverterChain, UiPropertyPath, UiValueConverter,
    UiViewModel,
};
use ae_ui_test::test_driver::UiTestDriver;
use ae_ui_widgets::{
    UiResolvedWidgetStyle, UiSemanticRole, UiSemantics, UiWidget, UiWidgetContext,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
struct TestSlider {
    value: f32,
}

const TEST_SLIDER_PROPS: &[UiPropertyDescriptor] =
    &[UiPropertyDescriptor::new("value", UiPropertyKind::Float)];

const TEST_SLIDER_ACCESSORS: &[UiPropertyAccessor<TestSlider>] = &[UiPropertyAccessor {
    name: "value",
    getter: |w| UiPropertyValue::Float(w.value),
    setter: |w, val| {
        if let UiPropertyValue::Float(f) = val {
            w.value = *f;
        }
    },
}];

impl UiWidget for TestSlider {
    fn static_type_name() -> &'static str {
        "TestSlider"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Slider)
            .with_label(format!("slider_{}", ctx.entity.to_bits().get()))
            .with_value(format!("{:.2}", self.value))
    }

    fn apply_style(&mut self, _style: &UiResolvedWidgetStyle) {}

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TEST_SLIDER_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, prop_name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(
            Self::static_type_name(),
            self,
            TEST_SLIDER_ACCESSORS,
            prop_name,
        )
    }

    fn set_prop(
        &mut self,
        prop_name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            TEST_SLIDER_PROPS,
            TEST_SLIDER_ACCESSORS,
            prop_name,
            value,
        )
    }
}

struct TestHarness {
    driver: UiTestDriver,
    layout: SolvedCanvasLayout,
    layers: UiLayerStack,
    focus: UiFocusManager,
    screen_flow: UiScreenFlowController,
    bindings: UiBindingEngine,
    widget_registry: UiWidgetRegistry,
    feedback_queue: UiFeedbackQueue,
    dirty_tracker: UiDirtyTracker,
    slider_guid: EntityGuid,
    panel_guid: EntityGuid,
    slider_ent: Entity,
    panel_ent: Entity,
}

fn build_test_harness() -> TestHarness {
    let mut driver = UiTestDriver::new(1280.0, 720.0);
    let measurer = MonospaceMockTextMeasurer::default();
    let canvas = driver.spawn_canvas(UiCanvas::default());

    let slider_guid = EntityGuid(101);
    let panel_guid = EntityGuid(102);

    let slider_ent = driver.spawn_element(
        canvas,
        UiElement {
            pivot: [0.0, 0.0],
            tab_index: Some(0),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 10.0], [100.0, 40.0])
        },
    );
    let _ = driver
        .world_mut()
        .insert(slider_ent, (slider_guid, TestSlider { value: 0.2 }));

    let panel_ent = driver.spawn_element(
        canvas,
        UiElement {
            visible: true,
            pivot: [0.0, 0.0],
            tab_index: Some(1),
            ..UiElement::from_anchor(UiAnchor::TopLeft, [120.0, 10.0], [100.0, 40.0])
        },
    );
    let _ = driver.world_mut().insert(panel_ent, (panel_guid,));

    let layout = driver.step_layout(canvas, &measurer).clone();

    let flow = UiFlowAsset::new(
        "home",
        vec![
            UiScreenDescriptor::new("home", UiLayerKind::Game),
            UiScreenDescriptor::new("settings", UiLayerKind::Modal),
        ],
        Vec::new(),
    );
    let screen_flow = UiScreenFlowController::from_asset(flow).expect("valid flow");

    let mut bindings = UiBindingEngine::new();
    let mut vm = UiViewModel::new("hud");
    vm.set("volume", UiPropertyValue::Float(0.2))
        .expect("finite");
    vm.set("muted", UiPropertyValue::Bool(false))
        .expect("finite");
    vm.clear_dirty();
    bindings.register_view_model(vm);

    let mut widget_registry = UiWidgetRegistry::new();
    widget_registry.register::<TestSlider>(1);

    TestHarness {
        driver,
        layout,
        layers: UiLayerStack::default(),
        focus: UiFocusManager::default(),
        screen_flow,
        bindings,
        widget_registry,
        feedback_queue: UiFeedbackQueue::new(),
        dirty_tracker: UiDirtyTracker::default(),
        slider_guid,
        panel_guid,
        slider_ent,
        panel_ent,
    }
}

#[test]
fn test_action_graph_asset_roundtrip_and_all_seven_actions() {
    let mut h = build_test_harness();

    let mut asset = UiActionGraphAsset::new("hud_actions");
    asset.add_rule(UiActionRule {
        id: "open_settings".to_string(),
        enabled: true,
        source_guid: Some(h.slider_guid),
        trigger: UiActionTrigger::Click,
        actions: vec![
            UiNoCodeAction::PushScreen {
                screen_id: "settings".to_string(),
                transition: None,
            },
            UiNoCodeAction::PlayUiAnim {
                clip_name: "panel_in".to_string(),
                clip_guid: Some(AssetGuid(77)),
                speed: 1.5,
                restart_if_playing: true,
            },
            UiNoCodeAction::SetViewModelProp {
                view_model: "hud".to_string(),
                property_path: UiPropertyPath::parse("muted").expect("path"),
                value: UiActionValueSource::Literal(UiPropertyValue::Bool(true)),
            },
            UiNoCodeAction::SetFocus {
                target_guid: Some(h.panel_guid),
                player_index: 0,
            },
            UiNoCodeAction::ToggleVisible {
                target_guid: Some(h.panel_guid),
                mode: UiVisibilityActionMode::Toggle,
            },
            UiNoCodeAction::PlayAudio {
                asset_guid: None,
                cue: "ui.confirm".to_string(),
                volume: 0.75,
            },
        ],
    });
    asset.add_rule(UiActionRule {
        id: "close_settings".to_string(),
        enabled: true,
        source_guid: None,
        trigger: UiActionTrigger::Cancel,
        actions: vec![UiNoCodeAction::PopScreen { transition: None }],
    });

    let encoded = asset.to_json().expect("serialize");
    let decoded = UiActionGraphAsset::from_json(&encoded).expect("deserialize");
    assert_eq!(decoded, asset);

    let mut executor = UiActionGraphExecutor::new();
    executor.add_graph(decoded).expect("install graph");

    let mut ctx = UiActionExecutionContext {
        world: h.driver.world_mut(),
        layout: &h.layout,
        layers: &h.layers,
        focus: &mut h.focus,
        screen_flow: Some(&mut h.screen_flow),
        bindings: &mut h.bindings,
        widget_registry: &h.widget_registry,
        feedback_queue: &mut h.feedback_queue,
        dirty_tracker: Some(&mut h.dirty_tracker),
    };

    let report = executor.dispatch_events(
        &[UiActionEvent::new(
            Some(h.slider_guid),
            UiActionTrigger::Click,
        )],
        &mut ctx,
    );
    assert_eq!(report.rules_matched, 1);
    assert_eq!(report.actions_executed, 6);
    assert!(!report.halted_by_cycle_breaker);
    assert_eq!(h.screen_flow.current_screen(), Some("settings"));
    assert_eq!(report.anim_requests.len(), 1);
    assert_eq!(report.anim_requests[0].clip_name, "panel_in");
    assert_eq!(
        h.bindings.view_model("hud").and_then(|vm| vm.get("muted")),
        Some(&UiPropertyValue::Bool(true))
    );
    assert_eq!(h.focus.focused_entity(LocalPlayerId(0)), Some(h.panel_ent));
    assert!(
        h.feedback_queue
            .drain()
            .any(|ev| matches!(ev, UiFeedbackEvent::PlaySound { cue, .. } if cue == "ui.confirm"))
    );
    assert!(
        !h.driver
            .world()
            .inspect::<UiElement, _>(h.panel_ent, |el| el.visible)
            .expect("element")
    );

    // Complete PushScreen transition so default BlockDuringTransition allows PopScreen.
    let _ = h.screen_flow.step(1.0, true);

    let mut pop_ctx = UiActionExecutionContext {
        world: h.driver.world_mut(),
        layout: &h.layout,
        layers: &h.layers,
        focus: &mut h.focus,
        screen_flow: Some(&mut h.screen_flow),
        bindings: &mut h.bindings,
        widget_registry: &h.widget_registry,
        feedback_queue: &mut h.feedback_queue,
        dirty_tracker: Some(&mut h.dirty_tracker),
    };
    let pop_report = executor.dispatch_events(
        &[UiActionEvent::new(None, UiActionTrigger::Cancel)],
        &mut pop_ctx,
    );
    assert_eq!(pop_report.actions_executed, 1);
    let _ = h.screen_flow.step(1.0, true);
    assert_eq!(h.screen_flow.current_screen(), Some("home"));
}

#[test]
fn test_value_changed_set_viewmodel_equality_guard_converges_cleanly() {
    let mut h = build_test_harness();

    h.bindings.add_binding(
        "hud",
        UiPropertyPath::parse("volume").expect("path"),
        UiBindingMode::OneWay,
        UiBindingTarget::WidgetProperty {
            entity: h.slider_ent,
            widget_type: TestSlider::static_type_name().to_string(),
            property: "value".to_string(),
        },
        UiConverterChain::empty(),
    );

    let mut asset = UiActionGraphAsset::new("volume_sync");
    asset.add_rule(UiActionRule {
        id: "sync_volume_back".to_string(),
        enabled: true,
        source_guid: Some(h.slider_guid),
        trigger: UiActionTrigger::ValueChanged {
            widget_type: TestSlider::static_type_name().to_string(),
            property: "value".to_string(),
        },
        actions: vec![UiNoCodeAction::SetViewModelProp {
            view_model: "hud".to_string(),
            property_path: UiPropertyPath::parse("volume").expect("path"),
            value: UiActionValueSource::FromWidgetProperty {
                widget_type: TestSlider::static_type_name().to_string(),
                property: "value".to_string(),
            },
        }],
    });

    let mut executor = UiActionGraphExecutor::new();
    executor.add_graph(asset).expect("valid");
    executor.seed_watched_properties(h.driver.world(), &h.widget_registry);

    // Mutate ViewModel volume; forward binding moves slider to 0.85, ValueChanged runs action,
    // SetViewModelProp writes 0.85 -> Unchanged equality guard cuts echo cleanly in 2 passes.
    h.bindings
        .view_model_mut("hud")
        .expect("vm")
        .set("volume", UiPropertyValue::Float(0.85))
        .expect("set");

    let mut ctx = UiActionExecutionContext {
        world: h.driver.world_mut(),
        layout: &h.layout,
        layers: &h.layers,
        focus: &mut h.focus,
        screen_flow: Some(&mut h.screen_flow),
        bindings: &mut h.bindings,
        widget_registry: &h.widget_registry,
        feedback_queue: &mut h.feedback_queue,
        dirty_tracker: Some(&mut h.dirty_tracker),
    };

    let report = executor.dispatch_events(&[], &mut ctx);
    assert!(!report.halted_by_cycle_breaker);
    assert!(report.propagation_passes <= 2);
    assert!(h.bindings.diagnostics().is_empty());
}

#[test]
fn test_value_changed_set_viewmodel_cycle_cuts_at_max_passes_with_diagnostic() {
    let mut h = build_test_harness();

    // Non-converging +1.0 converter causes binding and ValueChanged -> SetViewModelProp to chase.
    let chain = UiConverterChain::from_stages(vec![UiValueConverter::ScaleBias {
        scale: 1.0,
        bias: 1.0,
    }]);
    h.bindings.add_binding(
        "hud",
        UiPropertyPath::parse("volume").expect("path"),
        UiBindingMode::OneWay,
        UiBindingTarget::WidgetProperty {
            entity: h.slider_ent,
            widget_type: TestSlider::static_type_name().to_string(),
            property: "value".to_string(),
        },
        chain,
    );

    let mut asset = UiActionGraphAsset::new("cyclic_loop");
    asset.add_rule(UiActionRule {
        id: "echo_slider_to_vm".to_string(),
        enabled: true,
        source_guid: Some(h.slider_guid),
        trigger: UiActionTrigger::ValueChanged {
            widget_type: TestSlider::static_type_name().to_string(),
            property: "value".to_string(),
        },
        actions: vec![UiNoCodeAction::SetViewModelProp {
            view_model: "hud".to_string(),
            property_path: UiPropertyPath::parse("volume").expect("path"),
            value: UiActionValueSource::FromWidgetProperty {
                widget_type: TestSlider::static_type_name().to_string(),
                property: "value".to_string(),
            },
        }],
    });

    let mut executor = UiActionGraphExecutor::new();
    executor.add_graph(asset).expect("valid");
    executor.seed_watched_properties(h.driver.world(), &h.widget_registry);

    h.bindings
        .view_model_mut("hud")
        .expect("vm")
        .set("volume", UiPropertyValue::Float(1.0))
        .expect("set");

    let mut ctx = UiActionExecutionContext {
        world: h.driver.world_mut(),
        layout: &h.layout,
        layers: &h.layers,
        focus: &mut h.focus,
        screen_flow: Some(&mut h.screen_flow),
        bindings: &mut h.bindings,
        widget_registry: &h.widget_registry,
        feedback_queue: &mut h.feedback_queue,
        dirty_tracker: Some(&mut h.dirty_tracker),
    };

    let report = executor.dispatch_events(&[], &mut ctx);
    assert!(report.halted_by_cycle_breaker);
    assert_eq!(report.propagation_passes, MAX_PROPAGATION_PASSES);
    assert_eq!(report.halted_rules, vec!["echo_slider_to_vm".to_string()]);
    assert!(h.bindings.diagnostics().iter().any(|diag| {
        diag.severity == BindingDiagnosticSeverity::Warning
            && diag.kind
                == BindingDiagnosticKind::MaxPropagationPassesExceeded {
                    passes: MAX_PROPAGATION_PASSES,
                }
    }));
}

#[test]
fn test_action_graph_validation_rejects_invalid_headers_duplicates_and_nan() {
    let mut wrong_kind = UiActionGraphAsset::new("bad_kind");
    wrong_kind.header = UiAssetHeader::new(UiAssetKind::Style);
    assert!(matches!(
        wrong_kind.validate(),
        Err(UiActionGraphError::Header(
            UiAssetHeaderError::KindMismatch { .. }
        ))
    ));

    let mut zero_ver = UiActionGraphAsset::new("bad_ver");
    zero_ver.header = UiAssetHeader::with_version(0, UiAssetKind::ActionGraph);
    assert!(matches!(
        zero_ver.validate(),
        Err(UiActionGraphError::Header(
            UiAssetHeaderError::InvalidVersionZero
        ))
    ));

    let mut dup = UiActionGraphAsset::new("dup_ids");
    dup.add_rule(UiActionRule {
        id: "r1".to_string(),
        enabled: true,
        source_guid: None,
        trigger: UiActionTrigger::Click,
        actions: vec![],
    });
    dup.add_rule(UiActionRule {
        id: "r1".to_string(),
        enabled: true,
        source_guid: None,
        trigger: UiActionTrigger::Submit,
        actions: vec![],
    });
    assert!(matches!(
        dup.validate(),
        Err(UiActionGraphError::DuplicateRuleId(id)) if id == "r1"
    ));

    let mut bad_audio = UiActionGraphAsset::new("nan_audio");
    bad_audio.add_rule(UiActionRule {
        id: "audio_rule".to_string(),
        enabled: true,
        source_guid: None,
        trigger: UiActionTrigger::Click,
        actions: vec![UiNoCodeAction::PlayAudio {
            asset_guid: None,
            cue: "ui.beep".to_string(),
            volume: f32::NAN,
        }],
    });
    assert!(matches!(
        bad_audio.validate(),
        Err(UiActionGraphError::InvalidScalar {
            field: "PlayAudio.volume",
            ..
        })
    ));
}
