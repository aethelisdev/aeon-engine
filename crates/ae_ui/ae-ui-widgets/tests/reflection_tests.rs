// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit and fault-injection tests for [`UiPropertyDescriptor`], [`UiWidget`], [`UiSemantics`],
//! [`UiResolvedWidgetStyle`], and [`UiWidgetRegistry`].

use ae_ecs::World;
use ae_plugin_api::UiDirtyFlags;
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, UiWidgetRegistry, get_prop_from_table, set_prop_in_table,
};
use ae_ui_widgets::{
    UiResolvedWidgetStyle, UiSemanticChecked, UiSemanticRole, UiSemantics, UiWidget,
    UiWidgetContext,
};
use serde::{Deserialize, Serialize};

const ORIENTATIONS: &[&str] = &["Horizontal", "Vertical"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct MockSliderWidget {
    label: String,
    value: f32,
    min: f32,
    max: f32,
    disabled: bool,
    checked: bool,
    fill_color: [f32; 4],
    orientation_idx: u32,
    internal_id: i64,
}

impl Default for MockSliderWidget {
    fn default() -> Self {
        Self {
            label: "Master Volume".to_string(),
            value: 0.75,
            min: 0.0,
            max: 1.0,
            disabled: false,
            checked: true,
            fill_color: [0.2, 0.6, 1.0, 1.0],
            orientation_idx: 0,
            internal_id: 42,
        }
    }
}

const SLIDER_DESCRIPTORS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text)
        .with_display_name("Label")
        .with_category("Content")
        .with_dirty(
            UiDirtyFlags {
                paint_dirty: true,
                semantics_dirty: true,
                ..UiDirtyFlags::clean()
            },
            DirtyReason::SemanticsChanged,
        ),
    UiPropertyDescriptor::new("value", UiPropertyKind::Float)
        .with_display_name("Value")
        .with_category("Value")
        .with_range(0.0, 1.0)
        .with_step(0.05)
        .with_dirty(
            UiDirtyFlags {
                paint_dirty: true,
                semantics_dirty: true,
                ..UiDirtyFlags::clean()
            },
            DirtyReason::StyleChanged,
        ),
    UiPropertyDescriptor::new("checked", UiPropertyKind::Bool).with_category("State"),
    UiPropertyDescriptor::new("fill_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("orientation", UiPropertyKind::Enum)
        .with_enum_variants(ORIENTATIONS)
        .with_category("Layout"),
    UiPropertyDescriptor::new("internal_id", UiPropertyKind::Int)
        .read_only()
        .with_category("Diagnostics"),
];

const SLIDER_ACCESSORS: &[UiPropertyAccessor<MockSliderWidget>] = &[
    UiPropertyAccessor {
        name: "label",
        getter: |w| UiPropertyValue::Text(w.label.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.label = s.clone();
            }
        },
    },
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
        name: "checked",
        getter: |w| UiPropertyValue::Bool(w.checked),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.checked = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "fill_color",
        getter: |w| UiPropertyValue::Color(w.fill_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.fill_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "orientation",
        getter: |w| UiPropertyValue::Enum {
            index: w.orientation_idx,
            name: ORIENTATIONS
                .get(w.orientation_idx as usize)
                .copied()
                .unwrap_or("Horizontal")
                .to_string(),
        },
        setter: |w, val| {
            if let UiPropertyValue::Enum { index, .. } = val {
                w.orientation_idx = *index;
            }
        },
    },
    UiPropertyAccessor {
        name: "internal_id",
        getter: |w| UiPropertyValue::Int(w.internal_id),
        setter: |w, val| {
            if let UiPropertyValue::Int(i) = val {
                w.internal_id = *i;
            }
        },
    },
];

impl UiWidget for MockSliderWidget {
    fn static_type_name() -> &'static str {
        "MockSliderWidget"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        let pct = (self.value * 100.0).round() as i32;
        UiSemantics::new(UiSemanticRole::Slider)
            .with_label(self.label.clone())
            .with_value(format!("{pct}%"))
            .with_checked(self.checked)
            .with_disabled(self.disabled || !ctx.interactable)
            .with_value_range(self.min, self.max, self.value)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(fg) = resolved.foreground_color {
            self.fill_color = fg;
        }
        if let Some(disabled) = resolved.disabled {
            self.disabled = disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        SLIDER_DESCRIPTORS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, SLIDER_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            SLIDER_DESCRIPTORS,
            SLIDER_ACCESSORS,
            name,
            value,
        )
    }
}

#[test]
fn test_reflection_get_set_list_equality_guard_and_style_application() {
    let mut registry = UiWidgetRegistry::new();
    registry.register::<MockSliderWidget>(2);

    let props = registry
        .list_props("MockSliderWidget")
        .expect("widget descriptors listed");
    assert_eq!(props.len(), 6);
    assert_eq!(props[1].name, "value");
    assert_eq!(props[1].metadata.range, Some([0.0, 1.0]));

    let mut world = World::new();
    let entity = world.spawn((MockSliderWidget::default(),));

    assert_eq!(
        registry
            .get_prop(&world, entity, "MockSliderWidget", "value")
            .unwrap(),
        UiPropertyValue::Float(0.75)
    );

    // No-op write within float tolerance triggers equality guard -> Unchanged.
    let noop = registry
        .set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "value",
            UiPropertyValue::Float(0.750_001),
        )
        .unwrap();
    assert_eq!(noop, UiPropWriteOutcome::Unchanged);

    // Valid mutation updates ECS component and reports Changed + dirty flags/reason.
    let changed = registry
        .set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "value",
            UiPropertyValue::Float(0.5),
        )
        .unwrap();
    assert!(matches!(
        changed,
        UiPropWriteOutcome::Changed {
            dirty_reason: DirtyReason::StyleChanged,
            ..
        }
    ));
    assert_eq!(
        registry
            .get_prop(&world, entity, "MockSliderWidget", "value")
            .unwrap(),
        UiPropertyValue::Float(0.5)
    );

    // Valid Enum mutation updates variant cleanly.
    let enum_write = registry
        .set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "orientation",
            UiPropertyValue::Enum {
                index: 1,
                name: "Vertical".to_string(),
            },
        )
        .unwrap();
    assert!(matches!(enum_write, UiPropWriteOutcome::Changed { .. }));

    // Resolved style merge + apply_style pushes cascade tokens onto widget without NaN leaks.
    let mut base_style = UiResolvedWidgetStyle::new()
        .with_foreground_color([0.9, 0.1, 0.2, 1.0])
        .with_font_size(f32::NAN);
    let hover_style = UiResolvedWidgetStyle::new().with_opacity(0.8);
    base_style.merge_from(&hover_style);
    assert_eq!(base_style.font_size, None);
    assert_eq!(base_style.opacity, Some(0.8));

    registry
        .apply_style(&mut world, entity, "MockSliderWidget", &base_style)
        .unwrap();
    assert_eq!(
        registry
            .get_prop(&world, entity, "MockSliderWidget", "fill_color")
            .unwrap(),
        UiPropertyValue::Color([0.9, 0.1, 0.2, 1.0])
    );
}

#[test]
fn test_semantics_projection_and_world_state_schema_roundtrip() {
    let mut registry = UiWidgetRegistry::new();
    registry.register::<MockSliderWidget>(2);

    let mut world = World::new();
    let entity = world.spawn((MockSliderWidget::default(),));
    let other_entity = world.spawn((42_u32,));

    // Normal interactable context projects enabled Slider semantics.
    let ctx_enabled = UiWidgetContext::new(entity, &world);
    let sem_enabled = registry
        .semantics(&world, &ctx_enabled, "MockSliderWidget")
        .unwrap();
    assert_eq!(sem_enabled.role, UiSemanticRole::Slider);
    assert_eq!(sem_enabled.label, "Master Volume");
    assert_eq!(sem_enabled.value.as_deref(), Some("75%"));
    assert_eq!(sem_enabled.checked, Some(UiSemanticChecked::True));
    assert!(!sem_enabled.disabled);
    assert_eq!(sem_enabled.value_range, Some([0.0, 1.0, 0.75]));

    // Non-interactable ancestor canvas group projects disabled = true automatically.
    let ctx_blocked = UiWidgetContext::new(entity, &world).with_interactable(false);
    let sem_blocked = registry
        .semantics(&world, &ctx_blocked, "MockSliderWidget")
        .unwrap();
    assert!(sem_blocked.disabled);

    // Heading clamp & tri-state checks.
    let heading = UiSemantics::new(UiSemanticRole::Heading)
        .with_heading_level(99)
        .with_checked_state(UiSemanticChecked::Mixed)
        .with_expanded(true);
    assert_eq!(heading.heading_level, Some(6));
    assert_eq!(heading.checked, Some(UiSemanticChecked::Mixed));
    assert_eq!(heading.expanded, Some(true));

    // State save & restore roundtrip succeeds on matching schema version.
    let saved = registry
        .save_state(&world, entity, "MockSliderWidget")
        .unwrap();
    registry
        .set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "label",
            UiPropertyValue::Text("Changed".to_string()),
        )
        .unwrap();
    registry.restore_state(&mut world, entity, &saved).unwrap();
    assert_eq!(
        registry
            .get_prop(&world, entity, "MockSliderWidget", "label")
            .unwrap(),
        UiPropertyValue::Text("Master Volume".to_string())
    );

    // Schema version mismatch and missing entity component are explicitly rejected.
    let mut bad_env = saved;
    bad_env.schema_version = 99;
    assert!(matches!(
        registry.restore_state(&mut world, entity, &bad_env),
        Err(UiReflectionError::InvalidStateSchemaVersion {
            expected: 2,
            found: 99,
            ..
        })
    ));
    assert!(matches!(
        registry.get_prop(&world, other_entity, "MockSliderWidget", "value"),
        Err(UiReflectionError::EntityMissingWidget { .. })
    ));
}

#[test]
fn test_reflection_rejects_unknown_readonly_mismatch_nan_range_and_enum_faults() {
    let mut registry = UiWidgetRegistry::new();
    registry.register::<MockSliderWidget>(1);

    let mut world = World::new();
    let entity = world.spawn((MockSliderWidget::default(),));

    // Unknown widget type rejected.
    assert!(matches!(
        registry.list_props("DoesNotExist"),
        Err(UiReflectionError::UnknownWidgetType { .. })
    ));

    // Unknown property name rejected on both get and set.
    assert!(matches!(
        registry.get_prop(&world, entity, "MockSliderWidget", "missing_field"),
        Err(UiReflectionError::UnknownProperty { .. })
    ));
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "missing_field",
            UiPropertyValue::Bool(true),
        ),
        Err(UiReflectionError::UnknownProperty { .. })
    ));

    // Read-only field write rejected.
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "internal_id",
            UiPropertyValue::Int(7),
        ),
        Err(UiReflectionError::ReadOnlyProperty { .. })
    ));

    // Type mismatch rejected.
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "value",
            UiPropertyValue::Bool(false),
        ),
        Err(UiReflectionError::TypeMismatch {
            expected: UiPropertyKind::Float,
            found: UiPropertyKind::Bool,
            ..
        })
    ));

    // NaN / INFINITY rejected.
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "value",
            UiPropertyValue::Float(f32::NAN),
        ),
        Err(UiReflectionError::NonFiniteValue { .. })
    ));

    // Out-of-range value rejected.
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "value",
            UiPropertyValue::Float(1.5),
        ),
        Err(UiReflectionError::OutOfRange { .. })
    ));

    // Mismatched or out-of-bounds enum variant rejected.
    assert!(matches!(
        registry.set_prop(
            &mut world,
            entity,
            "MockSliderWidget",
            "orientation",
            UiPropertyValue::Enum {
                index: 1,
                name: "Diagonal".to_string(),
            },
        ),
        Err(UiReflectionError::InvalidEnumVariant { .. })
    ));
}
