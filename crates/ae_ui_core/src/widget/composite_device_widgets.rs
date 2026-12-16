// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`UiWidget`] implementations (reflection, `semantics()`, cascade `apply_style()`) for
//! device & action composite components (`UiVirtualJoystick`, `UiActionBar`, `UiKeybindWidget`).

use super::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use super::style_resolved::UiResolvedWidgetStyle;
use super::trait_def::UiWidget;
use crate::dirty::DirtyReason;
use crate::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};
use ae_plugin_api::{UiActionBar, UiDirtyFlags, UiKeybindWidget, UiVirtualJoystick};

const LAYOUT_AND_PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

const JOYSTICK_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("base_radius_px", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(8.0, 512.0)
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("deadzone_ratio", UiPropertyKind::Float)
        .with_category("Behavior")
        .with_range(0.0, 0.9),
    UiPropertyDescriptor::new("recenter_on_release", UiPropertyKind::Bool)
        .with_category("Behavior"),
    UiPropertyDescriptor::new("normalized_axis", UiPropertyKind::Vec2)
        .with_category("Output")
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const JOYSTICK_ACCESSORS: &[UiPropertyAccessor<UiVirtualJoystick>] = &[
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
        name: "base_radius_px",
        getter: |w| UiPropertyValue::Float(w.base_radius_px),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.base_radius_px = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "deadzone_ratio",
        getter: |w| UiPropertyValue::Float(w.deadzone_ratio),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.deadzone_ratio = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "recenter_on_release",
        getter: |w| UiPropertyValue::Bool(w.recenter_on_release),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.recenter_on_release = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "normalized_axis",
        getter: |w| UiPropertyValue::Vec2(w.normalized_axis),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                w.normalized_axis = [v[0].clamp(-1.0, 1.0), v[1].clamp(-1.0, 1.0)];
            }
        },
    },
    UiPropertyAccessor {
        name: "is_enabled",
        getter: |w| UiPropertyValue::Bool(w.is_enabled),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_enabled = *b;
            }
        },
    },
];

impl UiWidget for UiVirtualJoystick {
    fn static_type_name() -> &'static str {
        "UiVirtualJoystick"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Slider)
            .with_label(&self.label)
            .with_value(format!(
                "{:.2},{:.2}",
                self.normalized_axis[0], self.normalized_axis[1]
            ))
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        JOYSTICK_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, JOYSTICK_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            JOYSTICK_PROPS,
            JOYSTICK_ACCESSORS,
            name,
            value,
        )
    }
}

const ACTION_BAR_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const ACTION_BAR_ACCESSORS: &[UiPropertyAccessor<UiActionBar>] = &[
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
        name: "is_enabled",
        getter: |w| UiPropertyValue::Bool(w.is_enabled),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_enabled = *b;
            }
        },
    },
];

impl UiWidget for UiActionBar {
    fn static_type_name() -> &'static str {
        "UiActionBar"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Group)
            .with_label(&self.label)
            .with_value(format!("{} actions", self.slots.len()))
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        ACTION_BAR_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, ACTION_BAR_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            ACTION_BAR_PROPS,
            ACTION_BAR_ACCESSORS,
            name,
            value,
        )
    }
}

const KEYBIND_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("action_name", UiPropertyKind::Text).with_category("Binding"),
    UiPropertyDescriptor::new("display_label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("bound_keyboard_label", UiPropertyKind::Text)
        .with_category("Binding")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("bound_gamepad_label", UiPropertyKind::Text)
        .with_category("Binding")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("is_listening", UiPropertyKind::Bool)
        .with_category("State")
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const KEYBIND_ACCESSORS: &[UiPropertyAccessor<UiKeybindWidget>] = &[
    UiPropertyAccessor {
        name: "action_name",
        getter: |w| UiPropertyValue::Text(w.action_name.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.action_name = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "display_label",
        getter: |w| UiPropertyValue::Text(w.display_label.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.display_label = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "bound_keyboard_label",
        getter: |w| UiPropertyValue::Text(w.bound_keyboard_label.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.bound_keyboard_label = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "bound_gamepad_label",
        getter: |w| UiPropertyValue::Text(w.bound_gamepad_label.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.bound_gamepad_label = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "is_listening",
        getter: |w| UiPropertyValue::Bool(w.is_listening),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_listening = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "is_enabled",
        getter: |w| UiPropertyValue::Bool(w.is_enabled),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_enabled = *b;
            }
        },
    },
];

impl UiWidget for UiKeybindWidget {
    fn static_type_name() -> &'static str {
        "UiKeybindWidget"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        let value = if self.is_listening {
            "Press key...".to_string()
        } else {
            format!(
                "{} / {}",
                self.bound_keyboard_label, self.bound_gamepad_label
            )
        };
        UiSemantics::new(UiSemanticRole::Keybind)
            .with_label(&self.display_label)
            .with_value(value)
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        KEYBIND_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, KEYBIND_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            KEYBIND_PROPS,
            KEYBIND_ACCESSORS,
            name,
            value,
        )
    }
}
