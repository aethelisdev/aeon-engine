// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`UiWidget`] implementations for interactive atomic controls (`UiButton`, `UiCheckbox`,
//! `UiSlider`, `UiSpinBox`) with range clamping, accessibility projection, and style hooks.

use super::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use super::style_resolved::UiResolvedWidgetStyle;
use super::trait_def::UiWidget;
use crate::dirty::DirtyReason;
use crate::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};
use ae_plugin_api::{UiButton, UiCheckbox, UiDirtyFlags, UiSlider, UiSpinBox};

const LAYOUT_AND_PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

const BUTTON_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("text", UiPropertyKind::Text)
        .with_category("Content")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
    UiPropertyDescriptor::new("normal_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("hover_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("pressed_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("disabled_color", UiPropertyKind::Color).with_category("Appearance"),
];

const BUTTON_ACCESSORS: &[UiPropertyAccessor<UiButton>] = &[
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
        name: "is_enabled",
        getter: |w| UiPropertyValue::Bool(w.is_enabled),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_enabled = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "normal_color",
        getter: |w| UiPropertyValue::Color(w.normal_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.normal_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "hover_color",
        getter: |w| UiPropertyValue::Color(w.hover_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.hover_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "pressed_color",
        getter: |w| UiPropertyValue::Color(w.pressed_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.pressed_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "disabled_color",
        getter: |w| UiPropertyValue::Color(w.disabled_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.disabled_color = *c;
            }
        },
    },
];

impl UiWidget for UiButton {
    fn static_type_name() -> &'static str {
        "UiButton"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Button)
            .with_label(&self.text)
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(bg) = resolved.background_color {
            self.normal_color = bg;
        }
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        BUTTON_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, BUTTON_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            BUTTON_PROPS,
            BUTTON_ACCESSORS,
            name,
            value,
        )
    }
}

const CHECKBOX_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("is_checked", UiPropertyKind::Bool).with_category("Value"),
    UiPropertyDescriptor::new("label", UiPropertyKind::Text)
        .with_category("Content")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("box_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("check_color", UiPropertyKind::Color).with_category("Appearance"),
];

const CHECKBOX_ACCESSORS: &[UiPropertyAccessor<UiCheckbox>] = &[
    UiPropertyAccessor {
        name: "is_checked",
        getter: |w| UiPropertyValue::Bool(w.is_checked),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_checked = *b;
            }
        },
    },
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
        name: "box_color",
        getter: |w| UiPropertyValue::Color(w.box_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.box_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "check_color",
        getter: |w| UiPropertyValue::Color(w.check_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.check_color = *c;
            }
        },
    },
];

impl UiWidget for UiCheckbox {
    fn static_type_name() -> &'static str {
        "UiCheckbox"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::CheckBox)
            .with_label(&self.label)
            .with_checked(self.is_checked)
            .with_disabled(!ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(bg) = resolved.background_color {
            self.box_color = bg;
        }
        if let Some(fg) = resolved.foreground_color {
            self.check_color = fg;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        CHECKBOX_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, CHECKBOX_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            CHECKBOX_PROPS,
            CHECKBOX_ACCESSORS,
            name,
            value,
        )
    }
}

const SLIDER_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("min", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("max", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("value", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("track_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("thumb_color", UiPropertyKind::Color).with_category("Appearance"),
];

const SLIDER_ACCESSORS: &[UiPropertyAccessor<UiSlider>] = &[
    UiPropertyAccessor {
        name: "min",
        getter: |w| UiPropertyValue::Float(w.min),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.min = *v;
                let (lo, hi) = sorted_pair(w.min, w.max);
                w.value = w.value.clamp(lo, hi);
            }
        },
    },
    UiPropertyAccessor {
        name: "max",
        getter: |w| UiPropertyValue::Float(w.max),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.max = *v;
                let (lo, hi) = sorted_pair(w.min, w.max);
                w.value = w.value.clamp(lo, hi);
            }
        },
    },
    UiPropertyAccessor {
        name: "value",
        getter: |w| UiPropertyValue::Float(w.value),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                let (lo, hi) = sorted_pair(w.min, w.max);
                w.value = v.clamp(lo, hi);
            }
        },
    },
    UiPropertyAccessor {
        name: "track_color",
        getter: |w| UiPropertyValue::Color(w.track_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.track_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "thumb_color",
        getter: |w| UiPropertyValue::Color(w.thumb_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.thumb_color = *c;
            }
        },
    },
];

impl UiWidget for UiSlider {
    fn static_type_name() -> &'static str {
        "UiSlider"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Slider)
            .with_value(format!("{:.2}", self.value))
            .with_value_range(self.min, self.max, self.value)
            .with_disabled(!ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(bg) = resolved.background_color {
            self.track_color = bg;
        }
        if let Some(fg) = resolved.foreground_color {
            self.thumb_color = fg;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        SLIDER_PROPS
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
            SLIDER_PROPS,
            SLIDER_ACCESSORS,
            name,
            value,
        )
    }
}

const SPINBOX_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("min", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("max", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("value", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("step", UiPropertyKind::Float)
        .with_category("Value")
        .with_range(0.0001, 1_000_000.0),
    UiPropertyDescriptor::new("wrap", UiPropertyKind::Bool).with_category("Behavior"),
    UiPropertyDescriptor::new("prefix", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("suffix", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
    UiPropertyDescriptor::new("text_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("background_color", UiPropertyKind::Color)
        .with_category("Appearance"),
    UiPropertyDescriptor::new("border_color", UiPropertyKind::Color).with_category("Appearance"),
];

const SPINBOX_ACCESSORS: &[UiPropertyAccessor<UiSpinBox>] = &[
    UiPropertyAccessor {
        name: "min",
        getter: |w| UiPropertyValue::Float(w.min),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.min = *v;
                let _ = w.set_value_clamped(w.value);
            }
        },
    },
    UiPropertyAccessor {
        name: "max",
        getter: |w| UiPropertyValue::Float(w.max),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.max = *v;
                let _ = w.set_value_clamped(w.value);
            }
        },
    },
    UiPropertyAccessor {
        name: "value",
        getter: |w| UiPropertyValue::Float(w.value),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                let _ = w.set_value_clamped(*v);
            }
        },
    },
    UiPropertyAccessor {
        name: "step",
        getter: |w| UiPropertyValue::Float(w.step),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.step = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "wrap",
        getter: |w| UiPropertyValue::Bool(w.wrap),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.wrap = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "prefix",
        getter: |w| UiPropertyValue::Text(w.prefix.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.prefix = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "suffix",
        getter: |w| UiPropertyValue::Text(w.suffix.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.suffix = s.clone();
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
    UiPropertyAccessor {
        name: "text_color",
        getter: |w| UiPropertyValue::Color(w.text_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.text_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "background_color",
        getter: |w| UiPropertyValue::Color(w.background_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.background_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "border_color",
        getter: |w| UiPropertyValue::Color(w.border_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.border_color = *c;
            }
        },
    },
];

impl UiWidget for UiSpinBox {
    fn static_type_name() -> &'static str {
        "UiSpinBox"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::SpinBox)
            .with_value(self.formatted_value())
            .with_value_range(self.min, self.max, self.value)
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(fg) = resolved.foreground_color {
            self.text_color = fg;
        }
        if let Some(bg) = resolved.background_color {
            self.background_color = bg;
        }
        if let Some(border) = resolved.border_color {
            self.border_color = border;
        }
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        SPINBOX_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, SPINBOX_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            SPINBOX_PROPS,
            SPINBOX_ACCESSORS,
            name,
            value,
        )
    }
}

fn sorted_pair(a: f32, b: f32) -> (f32, f32) {
    if a <= b { (a, b) } else { (b, a) }
}
