// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration test verifying `#[derive(UiWidget)]` static widget registration,
//! reflection reads/writes, validation guards, accessibility `semantics()`, and
//! schema-versioned `save_state` / `restore_state` round-trip.

use ae_ecs::World;
use ae_plugin_api::{AssetGuid, EntityGuid};
use ae_ui_core::contract::{UiSemanticRole, UiWidgetContext};
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyValue, UiReflectionError, UiWidgetRegistry,
};
use ae_ui_macros::UiWidget;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, UiWidget)]
#[ui_widget(
    name = "CustomGauge",
    role = "ProgressBar",
    schema_version = 2,
    label_field = "title"
)]
struct CustomGaugeWidget {
    #[ui_prop(display = "Title", category = "Content", text)]
    title: String,
    #[ui_prop(display = "Fill", category = "Data", range(0.0, 100.0), step = 1.0)]
    fill: f32,
    #[ui_prop(read_only)]
    id_code: i32,
    #[ui_prop]
    tint: [f32; 4],
    #[ui_prop(layout)]
    size_hint: [f32; 2],
    #[ui_prop]
    enabled: bool,
    #[ui_prop]
    icon_asset: AssetGuid,
    #[ui_prop]
    linked_target: EntityGuid,
    internal_cache: u64,
}

#[test]
fn test_derived_ui_widget_registry_reflection_semantics_and_state_snapshot() {
    let mut registry = UiWidgetRegistry::new();
    CustomGaugeWidget::register_ui_widget(&mut registry);
    assert!(registry.contains("CustomGauge"));

    let descriptors = registry.list_props("CustomGauge").expect("descriptors");
    assert_eq!(descriptors.len(), 8);
    assert!(descriptors.iter().any(|d| d.name == "fill"));
    assert!(!descriptors.iter().any(|d| d.name == "internal_cache"));

    let mut world = World::new();
    let entity = world.spawn((CustomGaugeWidget {
        title: "Stamina".to_string(),
        fill: 45.0,
        id_code: 42,
        tint: [0.2, 0.9, 0.4, 1.0],
        size_hint: [180.0, 16.0],
        enabled: true,
        icon_asset: AssetGuid(11),
        linked_target: EntityGuid(22),
        internal_cache: 99,
    },));

    assert_eq!(
        registry
            .get_prop(&world, entity, "CustomGauge", "fill")
            .expect("get fill"),
        UiPropertyValue::Float(45.0)
    );
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "CustomGauge",
            "fill",
            UiPropertyValue::Float(75.0),
        ),
        Ok(UiPropWriteOutcome::Changed { .. })
    ));
    // Equality guard returns Unchanged for identical value.
    assert_eq!(
        registry
            .set_prop(
                &mut world,
                entity,
                "CustomGauge",
                "fill",
                UiPropertyValue::Float(75.0),
            )
            .expect("repeat fill"),
        UiPropWriteOutcome::Unchanged
    );

    // Negative cases: range violation, read-only mutation, unknown property.
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "CustomGauge",
            "fill",
            UiPropertyValue::Float(150.0),
        ),
        Err(UiReflectionError::OutOfRange { .. })
    ));
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "CustomGauge",
            "id_code",
            UiPropertyValue::Int(7),
        ),
        Err(UiReflectionError::ReadOnlyProperty { .. })
    ));
    assert!(matches!(
        registry.get_prop(&world, entity, "CustomGauge", "nonexistent"),
        Err(UiReflectionError::UnknownProperty { .. })
    ));

    // Semantics projection reflects role, label_field, and interactability.
    let ctx = UiWidgetContext {
        entity,
        world: &world,
        interactable: false,
        visible: true,
    };
    let sem = registry
        .semantics(&world, &ctx, "CustomGauge")
        .expect("semantics");
    assert_eq!(sem.role, UiSemanticRole::ProgressBar);
    assert_eq!(sem.label, "Stamina");
    assert!(sem.disabled);

    // Schema-versioned save_state / restore_state round-trip preserves state across reloads.
    let saved = registry
        .save_state(&world, entity, "CustomGauge")
        .expect("save state");
    assert_eq!(saved.schema_version, 2);

    let _ = registry
        .set_prop(
            &mut world,
            entity,
            "CustomGauge",
            "fill",
            UiPropertyValue::Float(10.0),
        )
        .expect("mutate");
    registry
        .restore_state(&mut world, entity, &saved)
        .expect("restore state");
    assert_eq!(
        registry
            .get_prop(&world, entity, "CustomGauge", "fill")
            .expect("restored fill"),
        UiPropertyValue::Float(75.0)
    );

    // Mismatched schema version must be rejected safely.
    let mut wrong_ver = saved;
    wrong_ver.schema_version = 99;
    assert!(matches!(
        registry.restore_state(&mut world, entity, &wrong_ver),
        Err(UiReflectionError::InvalidStateSchemaVersion {
            expected: 2,
            found: 99,
            ..
        })
    ));
}
