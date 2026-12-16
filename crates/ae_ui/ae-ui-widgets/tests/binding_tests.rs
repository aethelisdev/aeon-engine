// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive MVVM binding tests verifying `OneTime`/`OneWay`/`TwoWay`/`OneWayToSource`,
//! invertible converter chains, AST expressions, `UiObservableCollection` <-> `UiVirtualListController`,
//! `<= 4` pass convergence, and the `MAX_PROPAGATION_PASSES = 4` infinite-loop circuit breaker.

use ae_ecs::World;
use ae_plugin_api::UiDirtyFlags;
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, UiWidgetRegistry, get_prop_from_table, set_prop_in_table,
};
use ae_ui_core::virtual_list::{
    UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation, VirtualSlotAssignment,
};
use ae_ui_reactive::binding::{
    BindingDiagnosticKind, BindingDiagnosticSeverity, MAX_PROPAGATION_PASSES, UiBindingEngine,
    UiBindingExpr, UiBindingMode, UiBindingTarget, UiConverterChain, UiObservableCollection,
    UiObservableItem, UiPropertyPath, UiValueConverter, UiViewModel, UiViewModelWriteOutcome,
};
use ae_ui_widgets::{
    UiResolvedWidgetStyle, UiSemanticRole, UiSemantics, UiWidget, UiWidgetContext,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct TestBindingWidget {
    value: f32,
    text: String,
    flag: bool,
    color: [f32; 4],
}

impl Default for TestBindingWidget {
    fn default() -> Self {
        Self {
            value: 0.0,
            text: String::new(),
            flag: false,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

const BIND_WIDGET_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("value", UiPropertyKind::Float).with_dirty(
        UiDirtyFlags {
            paint_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::StyleChanged,
    ),
    UiPropertyDescriptor::new("text", UiPropertyKind::Text).with_dirty(
        UiDirtyFlags {
            layout_dirty: true,
            paint_dirty: true,
            ..UiDirtyFlags::clean()
        },
        DirtyReason::TextChanged,
    ),
    UiPropertyDescriptor::new("flag", UiPropertyKind::Bool),
    UiPropertyDescriptor::new("color", UiPropertyKind::Color),
];

const BIND_WIDGET_ACCESSORS: &[UiPropertyAccessor<TestBindingWidget>] = &[
    UiPropertyAccessor {
        name: "value",
        getter: |w| UiPropertyValue::Float(w.value),
        setter: |w, val| {
            if let UiPropertyValue::Float(f) = val {
                w.value = *f;
            }
        },
    },
    UiPropertyAccessor {
        name: "text",
        getter: |w| UiPropertyValue::Text(w.text.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.text = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "flag",
        getter: |w| UiPropertyValue::Bool(w.flag),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.flag = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "color",
        getter: |w| UiPropertyValue::Color(w.color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.color = *c;
            }
        },
    },
];

impl UiWidget for TestBindingWidget {
    fn static_type_name() -> &'static str {
        "TestBindingWidget"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, _ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Slider).with_label(&self.text)
    }

    fn apply_style(&mut self, _resolved: &UiResolvedWidgetStyle) {}

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        BIND_WIDGET_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, BIND_WIDGET_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            BIND_WIDGET_PROPS,
            BIND_WIDGET_ACCESSORS,
            name,
            value,
        )
    }
}

fn setup_world_and_registry() -> (World, UiWidgetRegistry) {
    let world = World::new();
    let mut registry = UiWidgetRegistry::new();
    registry.register::<TestBindingWidget>(1);
    (world, registry)
}

#[test]
fn test_binding_modes_and_two_way_round_trip_converges_within_pass_limit() {
    let (mut world, registry) = setup_world_and_registry();
    let w_one_time = world.spawn((TestBindingWidget::default(), UiDirtyFlags::clean()));
    let w_one_way = world.spawn((TestBindingWidget::default(), UiDirtyFlags::clean()));
    let w_two_way = world.spawn((TestBindingWidget::default(), UiDirtyFlags::clean()));
    let w_to_src = world.spawn((
        TestBindingWidget {
            value: 42.0,
            ..TestBindingWidget::default()
        },
        UiDirtyFlags::clean(),
    ));

    let mut vm = UiViewModel::new("hud");
    vm.set("title", UiPropertyValue::Text("Init".to_string()))
        .unwrap();
    vm.write_path(
        &UiPropertyPath::parse("player.health").unwrap(),
        UiPropertyValue::Float(0.75),
    )
    .unwrap();
    vm.set("volume", UiPropertyValue::Float(0.6)).unwrap();
    vm.set("input_value", UiPropertyValue::Float(0.0)).unwrap();

    let mut engine = UiBindingEngine::new();
    engine.register_view_model(vm);

    engine.add_binding(
        "hud",
        UiPropertyPath::parse("title").unwrap(),
        UiBindingMode::OneTime,
        UiBindingTarget::WidgetProperty {
            entity: w_one_time,
            widget_type: "TestBindingWidget".to_string(),
            property: "text".to_string(),
        },
        UiConverterChain::empty(),
    );

    engine.add_binding(
        "hud",
        UiPropertyPath::parse("player.health").unwrap(),
        UiBindingMode::OneWay,
        UiBindingTarget::WidgetProperty {
            entity: w_one_way,
            widget_type: "TestBindingWidget".to_string(),
            property: "text".to_string(),
        },
        UiConverterChain::from_stages(vec![UiValueConverter::FloatToPercentText { decimals: 0 }]),
    );

    // Invertible TwoWay chain: VM [0..1] <-> Widget [0..100]
    engine.add_binding(
        "hud",
        UiPropertyPath::parse("volume").unwrap(),
        UiBindingMode::TwoWay,
        UiBindingTarget::WidgetProperty {
            entity: w_two_way,
            widget_type: "TestBindingWidget".to_string(),
            property: "value".to_string(),
        },
        UiConverterChain::from_stages(vec![
            UiValueConverter::ScaleBias {
                scale: 100.0,
                bias: 0.0,
            },
            UiValueConverter::ClampFloat {
                min: 0.0,
                max: 100.0,
            },
        ]),
    );

    engine.add_binding(
        "hud",
        UiPropertyPath::parse("input_value").unwrap(),
        UiBindingMode::OneWayToSource,
        UiBindingTarget::WidgetProperty {
            entity: w_to_src,
            widget_type: "TestBindingWidget".to_string(),
            property: "value".to_string(),
        },
        UiConverterChain::empty(),
    );

    let mut dirty = UiDirtyTracker::new();
    let r1 = engine.evaluate(&mut world, &registry, Some(&mut dirty));
    assert!(!r1.halted_by_cycle_breaker);
    assert!(r1.passes_executed <= MAX_PROPAGATION_PASSES);
    assert!(engine.diagnostics().is_empty());

    assert_eq!(
        registry
            .get_prop(&world, w_one_time, "TestBindingWidget", "text")
            .unwrap(),
        UiPropertyValue::Text("Init".to_string())
    );
    assert_eq!(
        registry
            .get_prop(&world, w_one_way, "TestBindingWidget", "text")
            .unwrap(),
        UiPropertyValue::Text("75%".to_string())
    );
    assert!(
        registry
            .get_prop(&world, w_two_way, "TestBindingWidget", "value")
            .unwrap()
            .approx_eq(&UiPropertyValue::Float(60.0))
    );
    assert_eq!(
        engine.view_model("hud").unwrap().get("input_value"),
        Some(&UiPropertyValue::Float(42.0))
    );
    assert!(dirty.record_for(w_one_way).is_some());

    // Mutate VM `title` (OneTime ignores) and `player.health` (OneWay updates).
    {
        let hud = engine.view_model_mut("hud").unwrap();
        hud.set("title", UiPropertyValue::Text("Later".to_string()))
            .unwrap();
        hud.write_path(
            &UiPropertyPath::parse("player.health").unwrap(),
            UiPropertyValue::Float(0.25),
        )
        .unwrap();
    }

    // Also simulate user dragging the TwoWay slider externally to 85.0.
    registry
        .set_prop(
            &mut world,
            w_two_way,
            "TestBindingWidget",
            "value",
            UiPropertyValue::Float(85.0),
        )
        .unwrap();

    let r2 = engine.evaluate(&mut world, &registry, None);
    assert!(!r2.halted_by_cycle_breaker);
    assert!(r2.passes_executed <= MAX_PROPAGATION_PASSES);
    assert!(engine.diagnostics().is_empty());

    assert_eq!(
        registry
            .get_prop(&world, w_one_time, "TestBindingWidget", "text")
            .unwrap(),
        UiPropertyValue::Text("Init".to_string())
    );
    assert_eq!(
        registry
            .get_prop(&world, w_one_way, "TestBindingWidget", "text")
            .unwrap(),
        UiPropertyValue::Text("25%".to_string())
    );
    assert!(
        engine
            .view_model("hud")
            .unwrap()
            .get("volume")
            .is_some_and(|v| v.approx_eq(&UiPropertyValue::Float(0.85)))
    );
}

#[test]
fn test_observable_collection_syncs_virtual_list_and_indexed_item_paths() {
    let (mut world, registry) = setup_world_and_registry();
    let vlist_entity = world.spawn((UiVirtualListController::new(
        VirtualListOrientation::Vertical,
        VirtualListItemSizeMode::Fixed {
            item_size: [200.0, 40.0],
            cross_axis_count: 1,
        },
    ),));
    let count_label = world.spawn((TestBindingWidget::default(),));
    let item_label = world.spawn((TestBindingWidget::default(),));

    let items = UiObservableCollection::from_items(vec![
        UiObservableItem::new().with_field("title", UiPropertyValue::Text("Sword".to_string())),
        UiObservableItem::new().with_field("title", UiPropertyValue::Text("Shield".to_string())),
    ]);
    let mut vm = UiViewModel::new("inv");
    vm.set_collection("items", items);

    let mut engine = UiBindingEngine::new();
    engine.register_view_model(vm);
    engine.add_binding(
        "inv",
        UiPropertyPath::parse("items").unwrap(),
        UiBindingMode::OneWay,
        UiBindingTarget::VirtualListCollection {
            entity: vlist_entity,
        },
        UiConverterChain::empty(),
    );
    engine.add_binding(
        "inv",
        UiPropertyPath::parse("items.count").unwrap(),
        UiBindingMode::OneWay,
        UiBindingTarget::WidgetProperty {
            entity: count_label,
            widget_type: "TestBindingWidget".to_string(),
            property: "text".to_string(),
        },
        UiConverterChain::from_stages(vec![UiValueConverter::FormatTemplate {
            template: "Items: {0}".to_string(),
        }]),
    );
    engine.add_binding(
        "inv",
        UiPropertyPath::parse("items[1].title").unwrap(),
        UiBindingMode::OneWay,
        UiBindingTarget::WidgetProperty {
            entity: item_label,
            widget_type: "TestBindingWidget".to_string(),
            property: "text".to_string(),
        },
        UiConverterChain::empty(),
    );

    let r1 = engine.evaluate(&mut world, &registry, None);
    assert_eq!(r1.passes_executed, 1);
    assert!(engine.diagnostics().is_empty());

    let mut slots: Vec<VirtualSlotAssignment> = Vec::new();
    world
        .inspect::<UiVirtualListController, _>(vlist_entity, |ctrl| {
            assert_eq!(ctrl.total_content_extent(), 80.0);
            ctrl.compute_visible_slots(200.0, &mut slots);
        })
        .unwrap();
    assert_eq!(slots.len(), 2);
    assert_eq!(
        registry
            .get_prop(&world, count_label, "TestBindingWidget", "text")
            .unwrap(),
        UiPropertyValue::Text("Items: 2".to_string())
    );
    assert_eq!(
        registry
            .get_prop(&world, item_label, "TestBindingWidget", "text")
            .unwrap(),
        UiPropertyValue::Text("Shield".to_string())
    );

    // Push a third item and update item[1] -> controller extent grows automatically.
    engine
        .view_model_mut("inv")
        .unwrap()
        .mutate_collection("items", |col| {
            col.push(
                UiObservableItem::new()
                    .with_field("title", UiPropertyValue::Text("Potion".to_string())),
            );
            col.replace(
                1,
                UiObservableItem::new()
                    .with_field("title", UiPropertyValue::Text("Greatshield".to_string())),
            );
        });
    engine.evaluate(&mut world, &registry, None);

    world
        .inspect::<UiVirtualListController, _>(vlist_entity, |ctrl| {
            assert_eq!(ctrl.total_content_extent(), 120.0);
        })
        .unwrap();
    assert_eq!(
        registry
            .get_prop(&world, count_label, "TestBindingWidget", "text")
            .unwrap(),
        UiPropertyValue::Text("Items: 3".to_string())
    );
    assert_eq!(
        registry
            .get_prop(&world, item_label, "TestBindingWidget", "text")
            .unwrap(),
        UiPropertyValue::Text("Greatshield".to_string())
    );
}

#[test]
fn test_artificial_cycle_trips_max_propagation_passes_circuit_breaker_and_warns() {
    let (mut world, registry) = setup_world_and_registry();
    let widget = world.spawn((TestBindingWidget::default(),));

    let mut vm = UiViewModel::new("loop_vm");
    vm.set("counter", UiPropertyValue::Float(1.0)).unwrap();

    let mut engine = UiBindingEngine::new();
    engine.register_view_model(vm);

    let expr = UiBindingExpr::parse("x + 1.0").expect("valid increment expr");
    // Forward edge increments value every time counter changes.
    engine.add_binding(
        "loop_vm",
        UiPropertyPath::parse("counter").unwrap(),
        UiBindingMode::OneWay,
        UiBindingTarget::WidgetProperty {
            entity: widget,
            widget_type: "TestBindingWidget".to_string(),
            property: "value".to_string(),
        },
        UiConverterChain::from_stages(vec![UiValueConverter::Expression(expr)]),
    );
    // Reverse edge copies mutated widget value straight back into `counter`, creating an artificial cycle.
    engine.add_binding(
        "loop_vm",
        UiPropertyPath::parse("counter").unwrap(),
        UiBindingMode::OneWayToSource,
        UiBindingTarget::WidgetProperty {
            entity: widget,
            widget_type: "TestBindingWidget".to_string(),
            property: "value".to_string(),
        },
        UiConverterChain::empty(),
    );

    let report = engine.evaluate(&mut world, &registry, None);
    assert!(report.halted_by_cycle_breaker);
    assert_eq!(report.passes_executed, MAX_PROPAGATION_PASSES);
    assert!(!engine.view_model("loop_vm").unwrap().has_dirty());

    assert!(engine.diagnostics().iter().any(|d| {
        d.severity == BindingDiagnosticSeverity::Warning
            && d.kind
                == BindingDiagnosticKind::MaxPropagationPassesExceeded {
                    passes: MAX_PROPAGATION_PASSES,
                }
    }));
}

#[test]
fn test_converters_expressions_and_negative_fault_rejection() {
    // Expression ternary, clamp, and arithmetic.
    let expr = UiBindingExpr::parse("x >= 0.5 ? min(x * 100.0, 80.0) : 0.0").unwrap();
    assert_eq!(
        expr.eval(&UiPropertyValue::Float(0.9), None).unwrap(),
        UiPropertyValue::Float(80.0)
    );
    assert_eq!(
        expr.eval(&UiPropertyValue::Float(0.2), None).unwrap(),
        UiPropertyValue::Float(0.0)
    );

    // Negative path/expression/NaN/non-invertible rejection.
    assert!(UiPropertyPath::parse("").is_err());
    assert!(UiPropertyPath::parse("a..b").is_err());
    assert!(UiPropertyPath::parse("items[abc].name").is_err());
    assert!(UiPropertyPath::parse("items[").is_err());
    assert!(UiBindingExpr::parse("").is_err());
    assert!(
        UiBindingExpr::parse("1.0 / 0.0")
            .unwrap()
            .eval(&UiPropertyValue::Float(1.0), None)
            .is_err()
    );

    let mut vm = UiViewModel::new("neg");
    assert!(vm.set("bad", UiPropertyValue::Float(f32::NAN)).is_err());
    assert_eq!(
        vm.set("ok", UiPropertyValue::Bool(true)).unwrap(),
        UiViewModelWriteOutcome::Changed
    );
    assert_eq!(
        vm.set("ok", UiPropertyValue::Bool(true)).unwrap(),
        UiViewModelWriteOutcome::Unchanged
    );

    let (mut world, registry) = setup_world_and_registry();
    let entity = world.spawn((TestBindingWidget {
        text: "Percent".to_string(),
        ..TestBindingWidget::default()
    },));

    let mut engine = UiBindingEngine::new();
    engine.register_view_model(vm);
    // Deliberately attach non-invertible FormatTemplate on TwoWay binding -> diagnostic error!
    engine.add_binding(
        "neg",
        UiPropertyPath::parse("ok").unwrap(),
        UiBindingMode::TwoWay,
        UiBindingTarget::WidgetProperty {
            entity,
            widget_type: "TestBindingWidget".to_string(),
            property: "text".to_string(),
        },
        UiConverterChain::from_stages(vec![UiValueConverter::FormatTemplate {
            template: "Flag={0}".to_string(),
        }]),
    );
    // Binding targeting missing VM emits error diagnostic without panicking.
    engine.add_binding(
        "missing_vm",
        UiPropertyPath::parse("x").unwrap(),
        UiBindingMode::OneWay,
        UiBindingTarget::WidgetProperty {
            entity,
            widget_type: "TestBindingWidget".to_string(),
            property: "value".to_string(),
        },
        UiConverterChain::empty(),
    );

    let rep = engine.evaluate(&mut world, &registry, None);
    assert!(!rep.halted_by_cycle_breaker);
    assert!(
        engine
            .diagnostics()
            .iter()
            .any(|d| matches!(d.kind, BindingDiagnosticKind::MissingViewModel { .. }))
    );
}
