// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! `UiWidgetAdapter` registrations for the 11 base ECS UI structural/layout/lifecycle components
//! (`UiCanvas`, `UiSizeConstraint`, `UiAspectRatio`, `UiRelayoutBoundary`, `UiRenderTransform`,
//! `UiCanvasGroup`, `UiSafeArea`, `UiWorldAnchor`, `UiDirtyFlags`, `UiPrefabInstanceLink`,
//! `UiSlot`) so reflection, semantics inspection, and schema lookups cover every ECS UI type.

use crate::registry_builtin::BuiltinWidget;
use ae_plugin_api::{
    UiAspectRatio, UiCanvas, UiCanvasGroup, UiDirtyFlags, UiPrefabInstanceLink, UiRelayoutBoundary,
    UiRenderTransform, UiSafeArea, UiSizeConstraint, UiSlot, UiWorldAnchor,
};
use ae_ui_core::UiResolvedWidgetStyle;
use ae_ui_core::contract::{UiSemanticRole, UiSemantics, UiWidgetAdapter, UiWidgetContext};
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue, UiReflectionError,
};

macro_rules! impl_base_ui_adapter {
    ($ty:ty, $name:literal, $role:expr, $props:expr, $get:expr, $set:expr) => {
        impl UiWidgetAdapter<$ty> for BuiltinWidget<$ty> {
            fn static_type_name() -> &'static str {
                $name
            }

            fn semantics(_widget: &$ty, ctx: &UiWidgetContext<'_>) -> UiSemantics {
                UiSemantics::new($role).with_disabled(!ctx.interactable)
            }

            fn apply_style(_widget: &mut $ty, _resolved: &UiResolvedWidgetStyle) {}

            fn list_descriptors() -> &'static [UiPropertyDescriptor] {
                $props
            }

            fn get_prop(widget: &$ty, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
                let f: fn(&$ty, &str) -> Result<UiPropertyValue, UiReflectionError> = $get;
                f(widget, name)
            }

            fn set_prop(
                widget: &mut $ty,
                name: &str,
                value: UiPropertyValue,
            ) -> Result<UiPropWriteOutcome, UiReflectionError> {
                let f: fn(
                    &mut $ty,
                    &str,
                    UiPropertyValue,
                ) -> Result<UiPropWriteOutcome, UiReflectionError> = $set;
                f(widget, name, value)
            }
        }
    };
}

fn outcome(changed: bool, layout: bool, paint: bool, reason: DirtyReason) -> UiPropWriteOutcome {
    if !changed {
        return UiPropWriteOutcome::Unchanged;
    }
    UiPropWriteOutcome::Changed {
        dirty_flags: UiDirtyFlags {
            layout_dirty: layout,
            paint_dirty: paint,
            style_dirty: false,
            render_transform_dirty: reason == DirtyReason::TransformChanged,
            semantics_dirty: false,
        },
        dirty_reason: reason,
    }
}

fn unknown_get(widget: &'static str, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
    Err(UiReflectionError::UnknownProperty {
        widget,
        property: name.to_owned(),
    })
}

fn unknown_set(widget: &'static str, name: &str) -> Result<UiPropWriteOutcome, UiReflectionError> {
    Err(UiReflectionError::UnknownProperty {
        widget,
        property: name.to_owned(),
    })
}

const EMPTY_PROPS: &[UiPropertyDescriptor] = &[];

const CANVAS_GROUP_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("alpha", UiPropertyKind::Float),
    UiPropertyDescriptor::new("interactable", UiPropertyKind::Bool),
    UiPropertyDescriptor::new("blocks_raycasts", UiPropertyKind::Bool),
];

const RENDER_TRANSFORM_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("translation", UiPropertyKind::Vec2),
    UiPropertyDescriptor::new("scale", UiPropertyKind::Vec2),
    UiPropertyDescriptor::new("rotation_deg", UiPropertyKind::Float),
];

const CANVAS_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("sorting_order", UiPropertyKind::Int),
    UiPropertyDescriptor::new("pixel_perfect", UiPropertyKind::Bool),
];

fn canvas_get(w: &UiCanvas, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
    match name {
        "sorting_order" => Ok(UiPropertyValue::Int(i64::from(w.sorting_order))),
        "pixel_perfect" => Ok(UiPropertyValue::Bool(w.pixel_perfect)),
        _ => unknown_get("UiCanvas", name),
    }
}

fn canvas_set(
    w: &mut UiCanvas,
    name: &str,
    val: UiPropertyValue,
) -> Result<UiPropWriteOutcome, UiReflectionError> {
    match (name, val) {
        ("sorting_order", UiPropertyValue::Int(v)) => {
            let next = v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            let changed = w.sorting_order != next;
            w.sorting_order = next;
            Ok(outcome(
                changed,
                false,
                changed,
                DirtyReason::HierarchyChanged,
            ))
        }
        ("pixel_perfect", UiPropertyValue::Bool(v)) => {
            let changed = w.pixel_perfect != v;
            w.pixel_perfect = v;
            Ok(outcome(
                changed,
                changed,
                changed,
                DirtyReason::HierarchyChanged,
            ))
        }
        _ => unknown_set("UiCanvas", name),
    }
}

fn group_get(w: &UiCanvasGroup, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
    match name {
        "alpha" => Ok(UiPropertyValue::Float(w.alpha)),
        "interactable" => Ok(UiPropertyValue::Bool(w.interactable)),
        "blocks_raycasts" => Ok(UiPropertyValue::Bool(w.blocks_raycasts)),
        _ => unknown_get("UiCanvasGroup", name),
    }
}

fn group_set(
    w: &mut UiCanvasGroup,
    name: &str,
    val: UiPropertyValue,
) -> Result<UiPropWriteOutcome, UiReflectionError> {
    match (name, val) {
        ("alpha", UiPropertyValue::Float(v)) if v.is_finite() => {
            let next = v.clamp(0.0, 1.0);
            let changed = (w.alpha - next).abs() > 1e-5;
            w.alpha = next;
            Ok(outcome(changed, false, changed, DirtyReason::StyleChanged))
        }
        ("interactable", UiPropertyValue::Bool(v)) => {
            let changed = w.interactable != v;
            w.interactable = v;
            Ok(outcome(changed, false, false, DirtyReason::StyleChanged))
        }
        ("blocks_raycasts", UiPropertyValue::Bool(v)) => {
            let changed = w.blocks_raycasts != v;
            w.blocks_raycasts = v;
            Ok(outcome(changed, false, false, DirtyReason::StyleChanged))
        }
        _ => unknown_set("UiCanvasGroup", name),
    }
}

fn rt_get(w: &UiRenderTransform, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
    match name {
        "translation" => Ok(UiPropertyValue::Vec2(w.translation)),
        "scale" => Ok(UiPropertyValue::Vec2(w.scale)),
        "rotation_deg" => Ok(UiPropertyValue::Float(w.rotation_deg)),
        _ => unknown_get("UiRenderTransform", name),
    }
}

fn rt_set(
    w: &mut UiRenderTransform,
    name: &str,
    val: UiPropertyValue,
) -> Result<UiPropWriteOutcome, UiReflectionError> {
    match (name, val) {
        ("translation", UiPropertyValue::Vec2(v)) if v[0].is_finite() && v[1].is_finite() => {
            let changed = w.translation != v;
            w.translation = v;
            Ok(outcome(
                changed,
                false,
                changed,
                DirtyReason::TransformChanged,
            ))
        }
        ("scale", UiPropertyValue::Vec2(v)) if v[0].is_finite() && v[1].is_finite() => {
            let changed = w.scale != v;
            w.scale = v;
            Ok(outcome(
                changed,
                false,
                changed,
                DirtyReason::TransformChanged,
            ))
        }
        ("rotation_deg", UiPropertyValue::Float(v)) if v.is_finite() => {
            let changed = (w.rotation_deg - v).abs() > 1e-5;
            w.rotation_deg = v;
            Ok(outcome(
                changed,
                false,
                changed,
                DirtyReason::TransformChanged,
            ))
        }
        _ => unknown_set("UiRenderTransform", name),
    }
}

impl_base_ui_adapter!(
    UiCanvas,
    "UiCanvas",
    UiSemanticRole::Container,
    CANVAS_PROPS,
    canvas_get,
    canvas_set
);
impl_base_ui_adapter!(
    UiCanvasGroup,
    "UiCanvasGroup",
    UiSemanticRole::Container,
    CANVAS_GROUP_PROPS,
    group_get,
    group_set
);
impl_base_ui_adapter!(
    UiRenderTransform,
    "UiRenderTransform",
    UiSemanticRole::Container,
    RENDER_TRANSFORM_PROPS,
    rt_get,
    rt_set
);
impl_base_ui_adapter!(
    UiSizeConstraint,
    "UiSizeConstraint",
    UiSemanticRole::Container,
    EMPTY_PROPS,
    |_, n| unknown_get("UiSizeConstraint", n),
    |_, n, _| unknown_set("UiSizeConstraint", n)
);
impl_base_ui_adapter!(
    UiAspectRatio,
    "UiAspectRatio",
    UiSemanticRole::Container,
    EMPTY_PROPS,
    |_, n| unknown_get("UiAspectRatio", n),
    |_, n, _| unknown_set("UiAspectRatio", n)
);
impl_base_ui_adapter!(
    UiRelayoutBoundary,
    "UiRelayoutBoundary",
    UiSemanticRole::Container,
    EMPTY_PROPS,
    |_, n| unknown_get("UiRelayoutBoundary", n),
    |_, n, _| unknown_set("UiRelayoutBoundary", n)
);
impl_base_ui_adapter!(
    UiSafeArea,
    "UiSafeArea",
    UiSemanticRole::Container,
    EMPTY_PROPS,
    |_, n| unknown_get("UiSafeArea", n),
    |_, n, _| unknown_set("UiSafeArea", n)
);
impl_base_ui_adapter!(
    UiWorldAnchor,
    "UiWorldAnchor",
    UiSemanticRole::Container,
    EMPTY_PROPS,
    |_, n| unknown_get("UiWorldAnchor", n),
    |_, n, _| unknown_set("UiWorldAnchor", n)
);
impl_base_ui_adapter!(
    UiDirtyFlags,
    "UiDirtyFlags",
    UiSemanticRole::Container,
    EMPTY_PROPS,
    |_, n| unknown_get("UiDirtyFlags", n),
    |_, n, _| unknown_set("UiDirtyFlags", n)
);
impl_base_ui_adapter!(
    UiPrefabInstanceLink,
    "UiPrefabInstanceLink",
    UiSemanticRole::Container,
    EMPTY_PROPS,
    |_, n| unknown_get("UiPrefabInstanceLink", n),
    |_, n, _| unknown_set("UiPrefabInstanceLink", n)
);
impl_base_ui_adapter!(
    UiSlot,
    "UiSlot",
    UiSemanticRole::Container,
    EMPTY_PROPS,
    |_, n| unknown_get("UiSlot", n),
    |_, n, _| unknown_set("UiSlot", n)
);
