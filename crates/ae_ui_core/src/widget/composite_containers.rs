// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`UiWidget`] implementations (reflection, `semantics()`, cascade `apply_style()`) for
//! scrolling, splitting, and transient toast components (`UiScrollBar`, `UiScrollView`,
//! `UiSplitter`, `UiToast`).

use super::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use super::style_resolved::UiResolvedWidgetStyle;
use super::trait_def::UiWidget;
use crate::dirty::DirtyReason;
use crate::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};
use ae_plugin_api::{
    UiDirtyFlags, UiScrollBar, UiScrollOrientation, UiScrollView, UiSplitter,
    UiSplitterOrientation, UiToast, UiToastSeverity,
};

const PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const LAYOUT_AND_PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

const SCROLL_ORIENTATION_VARIANTS: &[&str] = &["Vertical", "Horizontal"];
const SPLITTER_ORIENTATION_VARIANTS: &[&str] = &["Horizontal", "Vertical"];
const TOAST_SEVERITY_VARIANTS: &[&str] = &["Info", "Success", "Warning", "Error"];

const SCROLLBAR_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("orientation", UiPropertyKind::Enum)
        .with_category("Layout")
        .with_enum_variants(SCROLL_ORIENTATION_VARIANTS),
    UiPropertyDescriptor::new("min", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("max", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("value", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("viewport_fraction", UiPropertyKind::Float)
        .with_category("Value")
        .with_range(0.05, 1.0),
    UiPropertyDescriptor::new("track_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("thumb_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const SCROLLBAR_ACCESSORS: &[UiPropertyAccessor<UiScrollBar>] = &[
    UiPropertyAccessor {
        name: "orientation",
        getter: |w| scroll_orientation_to_prop(w.orientation),
        setter: |w, val| {
            if let Some(o) = prop_to_scroll_orientation(val) {
                w.orientation = o;
            }
        },
    },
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
        name: "viewport_fraction",
        getter: |w| UiPropertyValue::Float(w.viewport_fraction),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.viewport_fraction = *v;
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

impl UiWidget for UiScrollBar {
    fn static_type_name() -> &'static str {
        "UiScrollBar"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Slider)
            .with_label("ScrollBar")
            .with_value(format!("{:.0}", self.value))
            .with_value_range(self.min, self.max, self.value)
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(bg) = resolved.background_color {
            self.track_color = bg;
        }
        if let Some(fg) = resolved.foreground_color {
            self.thumb_color = fg;
        }
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        SCROLLBAR_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, SCROLLBAR_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            SCROLLBAR_PROPS,
            SCROLLBAR_ACCESSORS,
            name,
            value,
        )
    }
}

const SCROLLVIEW_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("scroll_offset", UiPropertyKind::Vec2)
        .with_category("Scroll")
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("content_size", UiPropertyKind::Vec2)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("viewport_size", UiPropertyKind::Vec2)
        .with_category("Layout")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("inertia_damping", UiPropertyKind::Float)
        .with_category("Behavior")
        .with_range(0.0, 64.0),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const SCROLLVIEW_ACCESSORS: &[UiPropertyAccessor<UiScrollView>] = &[
    UiPropertyAccessor {
        name: "scroll_offset",
        getter: |w| UiPropertyValue::Vec2(w.scroll_offset),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                let max = w.max_scroll_offset();
                w.scroll_offset = [v[0].clamp(0.0, max[0]), v[1].clamp(0.0, max[1])];
            }
        },
    },
    UiPropertyAccessor {
        name: "content_size",
        getter: |w| UiPropertyValue::Vec2(w.content_size),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                w.content_size = [v[0].max(0.0), v[1].max(0.0)];
            }
        },
    },
    UiPropertyAccessor {
        name: "viewport_size",
        getter: |w| UiPropertyValue::Vec2(w.viewport_size),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(v) = val {
                w.viewport_size = [v[0].max(0.0), v[1].max(0.0)];
            }
        },
    },
    UiPropertyAccessor {
        name: "inertia_damping",
        getter: |w| UiPropertyValue::Float(w.inertia_damping),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.inertia_damping = *v;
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

impl UiWidget for UiScrollView {
    fn static_type_name() -> &'static str {
        "UiScrollView"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::ScrollView)
            .with_label("ScrollView")
            .with_value(format!(
                "{:.0},{:.0}",
                self.scroll_offset[0], self.scroll_offset[1]
            ))
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        SCROLLVIEW_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, SCROLLVIEW_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            SCROLLVIEW_PROPS,
            SCROLLVIEW_ACCESSORS,
            name,
            value,
        )
    }
}

const SPLITTER_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("orientation", UiPropertyKind::Enum)
        .with_category("Layout")
        .with_enum_variants(SPLITTER_ORIENTATION_VARIANTS),
    UiPropertyDescriptor::new("split_ratio", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(0.0, 1.0)
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("handle_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const SPLITTER_ACCESSORS: &[UiPropertyAccessor<UiSplitter>] = &[
    UiPropertyAccessor {
        name: "orientation",
        getter: |w| splitter_orientation_to_prop(w.orientation),
        setter: |w, val| {
            if let Some(o) = prop_to_splitter_orientation(val) {
                w.orientation = o;
            }
        },
    },
    UiPropertyAccessor {
        name: "split_ratio",
        getter: |w| UiPropertyValue::Float(w.split_ratio),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.split_ratio = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "handle_color",
        getter: |w| UiPropertyValue::Color(w.handle_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.handle_color = *c;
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

impl UiWidget for UiSplitter {
    fn static_type_name() -> &'static str {
        "UiSplitter"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Group)
            .with_label("Splitter")
            .with_value(format!("{:.0}%", self.split_ratio * 100.0))
            .with_value_range(0.0, 1.0, self.split_ratio)
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(bg) = resolved.background_color.or(resolved.border_color) {
            self.handle_color = bg;
        }
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        SPLITTER_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, SPLITTER_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            SPLITTER_PROPS,
            SPLITTER_ACCESSORS,
            name,
            value,
        )
    }
}

const TOAST_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("title", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("message", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("severity", UiPropertyKind::Enum)
        .with_category("Appearance")
        .with_enum_variants(TOAST_SEVERITY_VARIANTS),
    UiPropertyDescriptor::new("duration_sec", UiPropertyKind::Float)
        .with_category("Behavior")
        .with_range(0.0, 120.0),
    UiPropertyDescriptor::new("dismissible", UiPropertyKind::Bool).with_category("Behavior"),
    UiPropertyDescriptor::new("is_visible", UiPropertyKind::Bool)
        .with_category("State")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::HierarchyChanged),
];

const TOAST_ACCESSORS: &[UiPropertyAccessor<UiToast>] = &[
    UiPropertyAccessor {
        name: "title",
        getter: |w| UiPropertyValue::Text(w.title.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.title = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "message",
        getter: |w| UiPropertyValue::Text(w.message.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.message = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "severity",
        getter: |w| severity_to_prop(w.severity),
        setter: |w, val| {
            if let Some(sev) = prop_to_severity(val) {
                w.severity = sev;
            }
        },
    },
    UiPropertyAccessor {
        name: "duration_sec",
        getter: |w| UiPropertyValue::Float(w.duration_sec),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.duration_sec = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "dismissible",
        getter: |w| UiPropertyValue::Bool(w.dismissible),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.dismissible = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "is_visible",
        getter: |w| UiPropertyValue::Bool(w.is_visible),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_visible = *b;
            }
        },
    },
];

impl UiWidget for UiToast {
    fn static_type_name() -> &'static str {
        "UiToast"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Region)
            .with_label(&self.title)
            .with_value(&self.message)
            .with_expanded(self.is_visible)
            .with_disabled(!ctx.interactable)
    }

    fn apply_style(&mut self, _resolved: &UiResolvedWidgetStyle) {}

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TOAST_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, TOAST_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            TOAST_PROPS,
            TOAST_ACCESSORS,
            name,
            value,
        )
    }
}

fn scroll_orientation_to_prop(o: UiScrollOrientation) -> UiPropertyValue {
    let (index, name) = match o {
        UiScrollOrientation::Vertical => (0, "Vertical"),
        UiScrollOrientation::Horizontal => (1, "Horizontal"),
    };
    UiPropertyValue::Enum {
        index,
        name: name.to_string(),
    }
}

fn prop_to_scroll_orientation(v: &UiPropertyValue) -> Option<UiScrollOrientation> {
    let UiPropertyValue::Enum { name, .. } = v else {
        return None;
    };
    match name.as_str() {
        "Vertical" => Some(UiScrollOrientation::Vertical),
        "Horizontal" => Some(UiScrollOrientation::Horizontal),
        _ => None,
    }
}

fn splitter_orientation_to_prop(o: UiSplitterOrientation) -> UiPropertyValue {
    let (index, name) = match o {
        UiSplitterOrientation::Horizontal => (0, "Horizontal"),
        UiSplitterOrientation::Vertical => (1, "Vertical"),
    };
    UiPropertyValue::Enum {
        index,
        name: name.to_string(),
    }
}

fn prop_to_splitter_orientation(v: &UiPropertyValue) -> Option<UiSplitterOrientation> {
    let UiPropertyValue::Enum { name, .. } = v else {
        return None;
    };
    match name.as_str() {
        "Horizontal" => Some(UiSplitterOrientation::Horizontal),
        "Vertical" => Some(UiSplitterOrientation::Vertical),
        _ => None,
    }
}

fn severity_to_prop(sev: UiToastSeverity) -> UiPropertyValue {
    let (index, name) = match sev {
        UiToastSeverity::Info => (0, "Info"),
        UiToastSeverity::Success => (1, "Success"),
        UiToastSeverity::Warning => (2, "Warning"),
        UiToastSeverity::Error => (3, "Error"),
    };
    UiPropertyValue::Enum {
        index,
        name: name.to_string(),
    }
}

fn prop_to_severity(v: &UiPropertyValue) -> Option<UiToastSeverity> {
    let UiPropertyValue::Enum { name, .. } = v else {
        return None;
    };
    match name.as_str() {
        "Info" => Some(UiToastSeverity::Info),
        "Success" => Some(UiToastSeverity::Success),
        "Warning" => Some(UiToastSeverity::Warning),
        "Error" => Some(UiToastSeverity::Error),
        _ => None,
    }
}
