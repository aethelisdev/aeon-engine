// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`UiWidget`] implementations for atomic display/container controls (`UiPanel`, `UiImage`,
//! `UiText`, `UiProgressBar`), exposing accessibility semantics, cascade styling, and reflection.

use super::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use super::style_resolved::UiResolvedWidgetStyle;
use super::trait_def::UiWidget;
use crate::dirty::DirtyReason;
use crate::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};
use ae_plugin_api::{
    UiDirtyFlags, UiImage, UiPanel, UiProgressBar, UiSliceMode, UiText, UiTextAlignment,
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

const SLICE_MODE_VARIANTS: &[&str] = &["Stretch", "Fit", "NineSlice", "Tile"];
const TEXT_ALIGNMENT_VARIANTS: &[&str] = &["Left", "Center", "Right"];

const PANEL_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("background_color", UiPropertyKind::Color)
        .with_category("Appearance"),
    UiPropertyDescriptor::new("border_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("border_width", UiPropertyKind::Float)
        .with_category("Appearance")
        .with_range(0.0, 256.0),
    UiPropertyDescriptor::new("corner_radius", UiPropertyKind::Float)
        .with_category("Appearance")
        .with_range(0.0, 256.0),
];

const PANEL_ACCESSORS: &[UiPropertyAccessor<UiPanel>] = &[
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
    UiPropertyAccessor {
        name: "border_width",
        getter: |w| UiPropertyValue::Float(w.border_width),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.border_width = *v;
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
];

impl UiWidget for UiPanel {
    fn static_type_name() -> &'static str {
        "UiPanel"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Container).with_disabled(!ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(bg) = resolved.background_color {
            self.background_color = bg;
        }
        if let Some(border) = resolved.border_color {
            self.border_color = border;
        }
        if let Some(bw) = resolved.border_width {
            self.border_width = bw;
        }
        if let Some(cr) = resolved.corner_radius {
            self.corner_radius = cr;
        }
        if let Some(opacity) = resolved.opacity {
            self.background_color[3] = opacity;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        PANEL_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, PANEL_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            PANEL_PROPS,
            PANEL_ACCESSORS,
            name,
            value,
        )
    }
}

const IMAGE_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("tint", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("slice_mode", UiPropertyKind::Enum)
        .with_category("Appearance")
        .with_enum_variants(SLICE_MODE_VARIANTS),
];

const IMAGE_ACCESSORS: &[UiPropertyAccessor<UiImage>] = &[
    UiPropertyAccessor {
        name: "tint",
        getter: |w| UiPropertyValue::Color(w.tint),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.tint = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "slice_mode",
        getter: |w| slice_mode_to_prop(w.slice_mode),
        setter: |w, val| {
            if let Some(mode) = prop_to_slice_mode(val) {
                w.slice_mode = mode;
            }
        },
    },
];

impl UiWidget for UiImage {
    fn static_type_name() -> &'static str {
        "UiImage"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Image).with_disabled(!ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(fg) = resolved.foreground_color.or(resolved.background_color) {
            self.tint = fg;
        }
        if let Some(opacity) = resolved.opacity {
            self.tint[3] = opacity;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        IMAGE_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, IMAGE_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            IMAGE_PROPS,
            IMAGE_ACCESSORS,
            name,
            value,
        )
    }
}

const TEXT_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("text", UiPropertyKind::Text)
        .with_category("Content")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("font_size", UiPropertyKind::Float)
        .with_category("Typography")
        .with_range(1.0, 512.0)
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("color", UiPropertyKind::Color)
        .with_category("Appearance")
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("alignment", UiPropertyKind::Enum)
        .with_category("Typography")
        .with_enum_variants(TEXT_ALIGNMENT_VARIANTS),
];

const TEXT_ACCESSORS: &[UiPropertyAccessor<UiText>] = &[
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
        name: "font_size",
        getter: |w| UiPropertyValue::Float(w.font_size),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.font_size = *v;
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
    UiPropertyAccessor {
        name: "alignment",
        getter: |w| text_align_to_prop(w.alignment),
        setter: |w, val| {
            if let Some(a) = prop_to_text_align(val) {
                w.alignment = a;
            }
        },
    },
];

impl UiWidget for UiText {
    fn static_type_name() -> &'static str {
        "UiText"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Label)
            .with_label(&self.text)
            .with_disabled(!ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(fg) = resolved.foreground_color {
            self.color = fg;
        }
        if let Some(size) = resolved.font_size {
            self.font_size = size;
        }
        if let Some(opacity) = resolved.opacity {
            self.color[3] = opacity;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TEXT_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, TEXT_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            TEXT_PROPS,
            TEXT_ACCESSORS,
            name,
            value,
        )
    }
}

const PROGRESS_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("min", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("max", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("value", UiPropertyKind::Float).with_category("Value"),
    UiPropertyDescriptor::new("fraction", UiPropertyKind::Float)
        .with_category("Value")
        .read_only(),
    UiPropertyDescriptor::new("fill_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("background_color", UiPropertyKind::Color)
        .with_category("Appearance"),
    UiPropertyDescriptor::new("border_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("corner_radius", UiPropertyKind::Float)
        .with_category("Appearance")
        .with_range(0.0, 256.0),
];

const PROGRESS_ACCESSORS: &[UiPropertyAccessor<UiProgressBar>] = &[
    UiPropertyAccessor {
        name: "min",
        getter: |w| UiPropertyValue::Float(w.min),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.min = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "max",
        getter: |w| UiPropertyValue::Float(w.max),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.max = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "value",
        getter: |w| UiPropertyValue::Float(w.value),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.value = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "fraction",
        getter: |w| UiPropertyValue::Float(w.fraction()),
        setter: |_, _| {},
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
    UiPropertyAccessor {
        name: "corner_radius",
        getter: |w| UiPropertyValue::Float(w.corner_radius),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.corner_radius = *v;
            }
        },
    },
];

impl UiWidget for UiProgressBar {
    fn static_type_name() -> &'static str {
        "UiProgressBar"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        let pct = (self.fraction() * 100.0).round() as i32;
        UiSemantics::new(UiSemanticRole::ProgressBar)
            .with_value(format!("{pct}%"))
            .with_value_range(self.min, self.max, self.value)
            .with_disabled(!ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(fill) = resolved.foreground_color {
            self.fill_color = fill;
        }
        if let Some(bg) = resolved.background_color {
            self.background_color = bg;
        }
        if let Some(border) = resolved.border_color {
            self.border_color = border;
        }
        if let Some(cr) = resolved.corner_radius {
            self.corner_radius = cr;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        PROGRESS_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, PROGRESS_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            PROGRESS_PROPS,
            PROGRESS_ACCESSORS,
            name,
            value,
        )
    }
}

fn slice_mode_to_prop(mode: UiSliceMode) -> UiPropertyValue {
    let (index, name) = match mode {
        UiSliceMode::Stretch => (0, "Stretch"),
        UiSliceMode::Fit => (1, "Fit"),
        UiSliceMode::NineSlice => (2, "NineSlice"),
        UiSliceMode::Tile => (3, "Tile"),
    };
    UiPropertyValue::Enum {
        index,
        name: name.to_string(),
    }
}

fn prop_to_slice_mode(val: &UiPropertyValue) -> Option<UiSliceMode> {
    let UiPropertyValue::Enum { name, .. } = val else {
        return None;
    };
    match name.as_str() {
        "Stretch" => Some(UiSliceMode::Stretch),
        "Fit" => Some(UiSliceMode::Fit),
        "NineSlice" => Some(UiSliceMode::NineSlice),
        "Tile" => Some(UiSliceMode::Tile),
        _ => None,
    }
}

fn text_align_to_prop(alignment: UiTextAlignment) -> UiPropertyValue {
    let (index, name) = match alignment {
        UiTextAlignment::Left => (0, "Left"),
        UiTextAlignment::Center => (1, "Center"),
        UiTextAlignment::Right => (2, "Right"),
    };
    UiPropertyValue::Enum {
        index,
        name: name.to_string(),
    }
}

fn prop_to_text_align(val: &UiPropertyValue) -> Option<UiTextAlignment> {
    let UiPropertyValue::Enum { name, .. } = val else {
        return None;
    };
    match name.as_str() {
        "Left" => Some(UiTextAlignment::Left),
        "Center" => Some(UiTextAlignment::Center),
        "Right" => Some(UiTextAlignment::Right),
        _ => None,
    }
}
