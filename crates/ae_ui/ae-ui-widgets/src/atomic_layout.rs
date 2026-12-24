// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`UiWidgetAdapter`] implementations for structural layout and masking components
//! (`UiElement`, `UiLayoutGroup`, `UiPadding`, `UiMask`) enabling unified reflection across
//! `.aeuitree` import, PSD import, TCP live-push, and template propagation.

use crate::registry_builtin::BuiltinWidget;
use ae_plugin_api::{
    UiDirtyFlags, UiElement, UiLayoutGroup, UiLayoutType, UiMask, UiMaskShape, UiPadding,
};
use ae_ui_core::contract::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use ae_ui_core::contract::style_resolved::UiResolvedWidgetStyle;
use ae_ui_core::contract::trait_def::UiWidgetAdapter;
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};

const LAYOUT_AND_PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const LAYOUT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    ..UiDirtyFlags::clean()
};

const LAYOUT_TYPE_VARIANTS: &[&str] = &["Horizontal", "Vertical", "Grid"];
const MASK_SHAPE_VARIANTS: &[&str] = &["Rect", "RoundedRect", "Circle", "AlphaTexture"];

const ELEMENT_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("anchor_min", UiPropertyKind::Vec2)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TransformChanged),
    UiPropertyDescriptor::new("anchor_max", UiPropertyKind::Vec2)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TransformChanged),
    UiPropertyDescriptor::new("anchored_position", UiPropertyKind::Vec2)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TransformChanged),
    UiPropertyDescriptor::new("size_delta", UiPropertyKind::Vec2)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TransformChanged),
    UiPropertyDescriptor::new("pivot", UiPropertyKind::Vec2)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TransformChanged),
    UiPropertyDescriptor::new("z_index", UiPropertyKind::Int)
        .with_category("Layout")
        .with_dirty(PAINT_FLAGS, DirtyReason::HierarchyChanged),
    UiPropertyDescriptor::new("alpha", UiPropertyKind::Float)
        .with_category("Appearance")
        .with_range(0.0, 1.0)
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("visible", UiPropertyKind::Bool)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("raycast_target", UiPropertyKind::Bool)
        .with_category("Interaction")
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("ignore_layout", UiPropertyKind::Bool)
        .with_category("Layout")
        .with_dirty(LAYOUT_FLAGS, DirtyReason::HierarchyChanged),
];

const ELEMENT_ACCESSORS: &[UiPropertyAccessor<UiElement>] = &[
    UiPropertyAccessor {
        name: "anchor_min",
        getter: |w| UiPropertyValue::Vec2(w.anchor_min),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                w.anchor_min = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "anchor_max",
        getter: |w| UiPropertyValue::Vec2(w.anchor_max),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                w.anchor_max = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "anchored_position",
        getter: |w| UiPropertyValue::Vec2(w.anchored_position),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                w.anchored_position = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "size_delta",
        getter: |w| UiPropertyValue::Vec2(w.size_delta),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                w.size_delta = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "pivot",
        getter: |w| UiPropertyValue::Vec2(w.pivot),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                w.pivot = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "z_index",
        getter: |w| UiPropertyValue::Int(i64::from(w.z_index)),
        setter: |w, val| {
            if let UiPropertyValue::Int(v) = val {
                w.z_index = (*v).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            }
        },
    },
    UiPropertyAccessor {
        name: "alpha",
        getter: |w| UiPropertyValue::Float(w.alpha),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.alpha = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "visible",
        getter: |w| UiPropertyValue::Bool(w.visible),
        setter: |w, val| {
            if let UiPropertyValue::Bool(v) = val {
                w.visible = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "raycast_target",
        getter: |w| UiPropertyValue::Bool(w.raycast_target),
        setter: |w, val| {
            if let UiPropertyValue::Bool(v) = val {
                w.raycast_target = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "ignore_layout",
        getter: |w| UiPropertyValue::Bool(w.ignore_layout),
        setter: |w, val| {
            if let UiPropertyValue::Bool(v) = val {
                w.ignore_layout = *v;
            }
        },
    },
];

impl UiWidgetAdapter<UiElement> for BuiltinWidget<UiElement> {
    fn static_type_name() -> &'static str {
        "UiElement"
    }

    fn semantics(_widget: &UiElement, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Container).with_disabled(!ctx.interactable)
    }

    fn apply_style(widget: &mut UiElement, resolved: &UiResolvedWidgetStyle) {
        if let Some(opacity) = resolved.opacity {
            widget.alpha = opacity.clamp(0.0, 1.0);
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        ELEMENT_PROPS
    }

    fn get_prop(widget: &UiElement, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), widget, ELEMENT_ACCESSORS, name)
    }

    fn set_prop(
        widget: &mut UiElement,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            ELEMENT_PROPS,
            ELEMENT_ACCESSORS,
            name,
            value,
        )
    }
}

const LAYOUT_GROUP_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("layout_type", UiPropertyKind::Enum)
        .with_category("Layout")
        .with_enum_variants(LAYOUT_TYPE_VARIANTS)
        .with_dirty(LAYOUT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("spacing", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(0.0, 1024.0)
        .with_dirty(LAYOUT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("padding", UiPropertyKind::Color)
        .with_category("Layout")
        .with_dirty(LAYOUT_FLAGS, DirtyReason::ConstraintChanged),
];

const LAYOUT_GROUP_ACCESSORS: &[UiPropertyAccessor<UiLayoutGroup>] = &[
    UiPropertyAccessor {
        name: "layout_type",
        getter: |w| layout_type_to_prop(w.layout_type),
        setter: |w, val| {
            if let Some(kind) = prop_to_layout_type(val) {
                w.layout_type = kind;
            }
        },
    },
    UiPropertyAccessor {
        name: "spacing",
        getter: |w| UiPropertyValue::Float(w.spacing),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.spacing = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "padding",
        getter: |w| UiPropertyValue::Color(w.padding),
        setter: |w, val| {
            if let UiPropertyValue::Color(p) = val {
                w.padding = [p[0].max(0.0), p[1].max(0.0), p[2].max(0.0), p[3].max(0.0)];
            }
        },
    },
];

impl UiWidgetAdapter<UiLayoutGroup> for BuiltinWidget<UiLayoutGroup> {
    fn static_type_name() -> &'static str {
        "UiLayoutGroup"
    }

    fn semantics(_widget: &UiLayoutGroup, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Group).with_disabled(!ctx.interactable)
    }

    fn apply_style(widget: &mut UiLayoutGroup, resolved: &UiResolvedWidgetStyle) {
        if let Some(pad) = resolved.padding {
            widget.padding = [pad.left, pad.top, pad.right, pad.bottom];
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        LAYOUT_GROUP_PROPS
    }

    fn get_prop(widget: &UiLayoutGroup, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(
            Self::static_type_name(),
            widget,
            LAYOUT_GROUP_ACCESSORS,
            name,
        )
    }

    fn set_prop(
        widget: &mut UiLayoutGroup,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            LAYOUT_GROUP_PROPS,
            LAYOUT_GROUP_ACCESSORS,
            name,
            value,
        )
    }
}

const PADDING_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("left", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(0.0, 2048.0)
        .with_dirty(LAYOUT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("top", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(0.0, 2048.0)
        .with_dirty(LAYOUT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("right", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(0.0, 2048.0)
        .with_dirty(LAYOUT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("bottom", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(0.0, 2048.0)
        .with_dirty(LAYOUT_FLAGS, DirtyReason::ConstraintChanged),
];

const PADDING_ACCESSORS: &[UiPropertyAccessor<UiPadding>] = &[
    UiPropertyAccessor {
        name: "left",
        getter: |w| UiPropertyValue::Float(w.left),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.left = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "top",
        getter: |w| UiPropertyValue::Float(w.top),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.top = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "right",
        getter: |w| UiPropertyValue::Float(w.right),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.right = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "bottom",
        getter: |w| UiPropertyValue::Float(w.bottom),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.bottom = *v;
            }
        },
    },
];

impl UiWidgetAdapter<UiPadding> for BuiltinWidget<UiPadding> {
    fn static_type_name() -> &'static str {
        "UiPadding"
    }

    fn semantics(_widget: &UiPadding, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Container).with_disabled(!ctx.interactable)
    }

    fn apply_style(widget: &mut UiPadding, resolved: &UiResolvedWidgetStyle) {
        if let Some(pad) = resolved.padding {
            *widget = pad;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        PADDING_PROPS
    }

    fn get_prop(widget: &UiPadding, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), widget, PADDING_ACCESSORS, name)
    }

    fn set_prop(
        widget: &mut UiPadding,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            PADDING_PROPS,
            PADDING_ACCESSORS,
            name,
            value,
        )
    }
}

const MASK_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("shape", UiPropertyKind::Enum)
        .with_category("Mask")
        .with_enum_variants(MASK_SHAPE_VARIANTS)
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("corner_radius", UiPropertyKind::Float)
        .with_category("Mask")
        .with_range(0.0, 1024.0)
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("padding", UiPropertyKind::Float)
        .with_category("Mask")
        .with_range(0.0, 512.0)
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
];

const MASK_ACCESSORS: &[UiPropertyAccessor<UiMask>] = &[
    UiPropertyAccessor {
        name: "shape",
        getter: |w| mask_shape_to_prop(w.shape),
        setter: |w, val| {
            if let Some(shape) = prop_to_mask_shape(val) {
                w.shape = shape;
            }
        },
    },
    UiPropertyAccessor {
        name: "corner_radius",
        getter: |w| UiPropertyValue::Float(w.corner_radius),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.corner_radius = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "padding",
        getter: |w| UiPropertyValue::Float(w.padding),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.padding = *v;
            }
        },
    },
];

impl UiWidgetAdapter<UiMask> for BuiltinWidget<UiMask> {
    fn static_type_name() -> &'static str {
        "UiMask"
    }

    fn semantics(_widget: &UiMask, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Container).with_disabled(!ctx.interactable)
    }

    fn apply_style(widget: &mut UiMask, resolved: &UiResolvedWidgetStyle) {
        if let Some(radius) = resolved.corner_radius {
            widget.corner_radius = radius.max(0.0);
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        MASK_PROPS
    }

    fn get_prop(widget: &UiMask, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), widget, MASK_ACCESSORS, name)
    }

    fn set_prop(
        widget: &mut UiMask,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            MASK_PROPS,
            MASK_ACCESSORS,
            name,
            value,
        )
    }
}

fn layout_type_to_prop(kind: UiLayoutType) -> UiPropertyValue {
    let (index, name) = match kind {
        UiLayoutType::Horizontal => (0, "Horizontal"),
        UiLayoutType::Vertical => (1, "Vertical"),
        UiLayoutType::Grid => (2, "Grid"),
    };
    UiPropertyValue::Enum {
        index,
        name: name.to_string(),
    }
}

fn prop_to_layout_type(val: &UiPropertyValue) -> Option<UiLayoutType> {
    let UiPropertyValue::Enum { name, .. } = val else {
        return None;
    };
    match name.as_str() {
        "Horizontal" => Some(UiLayoutType::Horizontal),
        "Vertical" => Some(UiLayoutType::Vertical),
        "Grid" => Some(UiLayoutType::Grid),
        _ => None,
    }
}

fn mask_shape_to_prop(shape: UiMaskShape) -> UiPropertyValue {
    let (index, name) = match shape {
        UiMaskShape::Rect => (0, "Rect"),
        UiMaskShape::RoundedRect => (1, "RoundedRect"),
        UiMaskShape::Circle => (2, "Circle"),
        UiMaskShape::AlphaTexture { .. } => (3, "AlphaTexture"),
    };
    UiPropertyValue::Enum {
        index,
        name: name.to_string(),
    }
}

fn prop_to_mask_shape(val: &UiPropertyValue) -> Option<UiMaskShape> {
    let UiPropertyValue::Enum { name, .. } = val else {
        return None;
    };
    match name.as_str() {
        "Rect" => Some(UiMaskShape::Rect),
        "RoundedRect" => Some(UiMaskShape::RoundedRect),
        "Circle" => Some(UiMaskShape::Circle),
        "AlphaTexture" => Some(UiMaskShape::AlphaTexture {
            texture_id: 0,
            threshold: Some(0.5),
            inverted: false,
            feather_px: 0.0,
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry_builtin::register_atomic_widgets;
    use ae_ecs::World;
    use ae_ui_core::reflection::UiWidgetRegistry;

    #[test]
    fn test_layout_and_mask_adapters_ensure_and_reflect_props() {
        let mut reg = UiWidgetRegistry::new();
        register_atomic_widgets(&mut reg);

        let mut world = World::new();
        let ent = world.spawn(());

        assert_eq!(reg.ensure_component(&mut world, ent, "UiElement"), Ok(true));
        assert_eq!(
            reg.ensure_component(&mut world, ent, "UiElement"),
            Ok(false)
        );
        assert_eq!(
            reg.ensure_component(&mut world, ent, "UiLayoutGroup"),
            Ok(true)
        );
        assert_eq!(reg.ensure_component(&mut world, ent, "UiPadding"), Ok(true));
        assert_eq!(reg.ensure_component(&mut world, ent, "UiMask"), Ok(true));

        assert!(
            reg.set_prop(
                &mut world,
                ent,
                "UiElement",
                "size_delta",
                UiPropertyValue::Vec2([320.0, 180.0]),
            )
            .is_ok()
        );
        assert!(
            reg.set_prop(
                &mut world,
                ent,
                "UiLayoutGroup",
                "layout_type",
                UiPropertyValue::Enum {
                    index: 0,
                    name: "Horizontal".to_owned(),
                },
            )
            .is_ok()
        );
        assert!(
            reg.set_prop(
                &mut world,
                ent,
                "UiPadding",
                "left",
                UiPropertyValue::Float(12.0),
            )
            .is_ok()
        );
        assert!(
            reg.set_prop(
                &mut world,
                ent,
                "UiMask",
                "shape",
                UiPropertyValue::Enum {
                    index: 1,
                    name: "RoundedRect".to_owned(),
                },
            )
            .is_ok()
        );

        assert_eq!(
            world
                .get_copied::<UiElement>(ent)
                .expect("UiElement")
                .size_delta,
            [320.0, 180.0]
        );
        assert_eq!(
            world
                .get_copied::<UiLayoutGroup>(ent)
                .expect("UiLayoutGroup")
                .layout_type,
            UiLayoutType::Horizontal
        );
        assert!((world.get_copied::<UiPadding>(ent).expect("UiPadding").left - 12.0).abs() < 1e-5);
        assert_eq!(
            world.get_copied::<UiMask>(ent).expect("UiMask").shape,
            UiMaskShape::RoundedRect
        );

        // Negative cases: unknown component, non-finite float, and out-of-range alpha.
        assert!(
            reg.ensure_component(&mut world, ent, "NoSuchWidget")
                .is_err()
        );
        assert!(
            reg.set_prop(
                &mut world,
                ent,
                "UiPadding",
                "left",
                UiPropertyValue::Float(f32::NAN),
            )
            .is_err()
        );
        assert!(
            reg.set_prop(
                &mut world,
                ent,
                "UiElement",
                "alpha",
                UiPropertyValue::Float(2.5),
            )
            .is_err()
        );
    }
}
