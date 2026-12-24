// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`UiWidget`] implementations (reflection, `semantics()`, cascade `apply_style()`) for
//! menu & overlay composite components (`UiDropdown`, `UiTabs`, `UiTooltip`, `UiContextMenu`,
//! `UiRadialMenu`).

use crate::registry_builtin::BuiltinWidget;
use ae_plugin_api::{UiContextMenu, UiDirtyFlags, UiDropdown, UiRadialMenu, UiTabs, UiTooltip};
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

const DROPDOWN_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("placeholder", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("selected_index", UiPropertyKind::Int).with_category("Value"),
    UiPropertyDescriptor::new("is_open", UiPropertyKind::Bool)
        .with_category("State")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::HierarchyChanged),
    UiPropertyDescriptor::new("filterable", UiPropertyKind::Bool).with_category("Behavior"),
    UiPropertyDescriptor::new("filter_text", UiPropertyKind::Text).with_category("State"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const DROPDOWN_ACCESSORS: &[UiPropertyAccessor<UiDropdown>] = &[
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
        name: "placeholder",
        getter: |w| UiPropertyValue::Text(w.placeholder.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.placeholder = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "selected_index",
        getter: |w| {
            UiPropertyValue::Int(
                w.selected_index
                    .map_or(-1, |idx| i64::try_from(idx).unwrap_or(-1)),
            )
        },
        setter: |w, val| {
            if let UiPropertyValue::Int(idx) = val {
                if *idx < 0 {
                    w.selected_index = None;
                } else if let Ok(u) = usize::try_from(*idx)
                    && u < w.options.len()
                {
                    w.selected_index = Some(u);
                }
            }
        },
    },
    UiPropertyAccessor {
        name: "is_open",
        getter: |w| UiPropertyValue::Bool(w.is_open),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_open = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "filterable",
        getter: |w| UiPropertyValue::Bool(w.filterable),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.filterable = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "filter_text",
        getter: |w| UiPropertyValue::Text(w.filter_text.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.filter_text = s.clone();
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

impl UiWidgetAdapter<UiDropdown> for BuiltinWidget<UiDropdown> {
    fn static_type_name() -> &'static str {
        "UiDropdown"
    }

    fn semantics(widget: &UiDropdown, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::ComboBox)
            .with_label(&widget.label)
            .with_value(widget.display_text())
            .with_expanded(widget.is_open)
            .with_disabled(!widget.is_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiDropdown, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        DROPDOWN_PROPS
    }

    fn get_prop(widget: &UiDropdown, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), widget, DROPDOWN_ACCESSORS, name)
    }

    fn set_prop(
        widget: &mut UiDropdown,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            DROPDOWN_PROPS,
            DROPDOWN_ACCESSORS,
            name,
            value,
        )
    }
}

const TABS_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("active_tab", UiPropertyKind::Int)
        .with_category("Value")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::HierarchyChanged),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const TABS_ACCESSORS: &[UiPropertyAccessor<UiTabs>] = &[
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
        name: "active_tab",
        getter: |w| UiPropertyValue::Int(i64::try_from(w.active_tab).unwrap_or(0)),
        setter: |w, val| {
            if let UiPropertyValue::Int(idx) = val
                && *idx >= 0
                && let Ok(u) = usize::try_from(*idx)
                && u < w.tab_titles.len()
            {
                w.active_tab = u;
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

impl UiWidgetAdapter<UiTabs> for BuiltinWidget<UiTabs> {
    fn static_type_name() -> &'static str {
        "UiTabs"
    }

    fn semantics(widget: &UiTabs, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::TabList)
            .with_label(&widget.label)
            .with_value(widget.active_title())
            .with_disabled(!widget.is_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiTabs, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TABS_PROPS
    }

    fn get_prop(widget: &UiTabs, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), widget, TABS_ACCESSORS, name)
    }

    fn set_prop(
        widget: &mut UiTabs,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            TABS_PROPS,
            TABS_ACCESSORS,
            name,
            value,
        )
    }
}

const TOOLTIP_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("text", UiPropertyKind::Text)
        .with_category("Content")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("delay_sec", UiPropertyKind::Float)
        .with_category("Behavior")
        .with_range(0.0, 30.0),
    UiPropertyDescriptor::new("is_visible", UiPropertyKind::Bool)
        .with_category("State")
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("follow_pointer", UiPropertyKind::Bool).with_category("Behavior"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const TOOLTIP_ACCESSORS: &[UiPropertyAccessor<UiTooltip>] = &[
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
        name: "delay_sec",
        getter: |w| UiPropertyValue::Float(w.delay_sec),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.delay_sec = *v;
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
    UiPropertyAccessor {
        name: "follow_pointer",
        getter: |w| UiPropertyValue::Bool(w.follow_pointer),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.follow_pointer = *b;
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

impl UiWidgetAdapter<UiTooltip> for BuiltinWidget<UiTooltip> {
    fn static_type_name() -> &'static str {
        "UiTooltip"
    }

    fn semantics(widget: &UiTooltip, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Tooltip)
            .with_label(&widget.text)
            .with_expanded(widget.is_visible)
            .with_disabled(!widget.is_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiTooltip, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TOOLTIP_PROPS
    }

    fn get_prop(widget: &UiTooltip, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), widget, TOOLTIP_ACCESSORS, name)
    }

    fn set_prop(
        widget: &mut UiTooltip,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            TOOLTIP_PROPS,
            TOOLTIP_ACCESSORS,
            name,
            value,
        )
    }
}

const CONTEXT_MENU_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("is_open", UiPropertyKind::Bool)
        .with_category("State")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::HierarchyChanged),
    UiPropertyDescriptor::new("anchor_position", UiPropertyKind::Vec2).with_category("Layout"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const CONTEXT_MENU_ACCESSORS: &[UiPropertyAccessor<UiContextMenu>] = &[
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
        name: "is_open",
        getter: |w| UiPropertyValue::Bool(w.is_open),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_open = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "anchor_position",
        getter: |w| UiPropertyValue::Vec2(w.anchor_position),
        setter: |w, val| {
            if let UiPropertyValue::Vec2(p) = val {
                w.anchor_position = *p;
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

impl UiWidgetAdapter<UiContextMenu> for BuiltinWidget<UiContextMenu> {
    fn static_type_name() -> &'static str {
        "UiContextMenu"
    }

    fn semantics(widget: &UiContextMenu, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Menu)
            .with_label(&widget.label)
            .with_expanded(widget.is_open)
            .with_disabled(!widget.is_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiContextMenu, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        CONTEXT_MENU_PROPS
    }

    fn get_prop(widget: &UiContextMenu, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(
            Self::static_type_name(),
            widget,
            CONTEXT_MENU_ACCESSORS,
            name,
        )
    }

    fn set_prop(
        widget: &mut UiContextMenu,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            CONTEXT_MENU_PROPS,
            CONTEXT_MENU_ACCESSORS,
            name,
            value,
        )
    }
}

const RADIAL_MENU_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("is_open", UiPropertyKind::Bool)
        .with_category("State")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::HierarchyChanged),
    UiPropertyDescriptor::new("deadzone_radius", UiPropertyKind::Float)
        .with_category("Behavior")
        .with_range(0.0, 256.0),
    UiPropertyDescriptor::new("outer_radius", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(16.0, 1024.0),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const RADIAL_MENU_ACCESSORS: &[UiPropertyAccessor<UiRadialMenu>] = &[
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
        name: "is_open",
        getter: |w| UiPropertyValue::Bool(w.is_open),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_open = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "deadzone_radius",
        getter: |w| UiPropertyValue::Float(w.deadzone_radius),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.deadzone_radius = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "outer_radius",
        getter: |w| UiPropertyValue::Float(w.outer_radius),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.outer_radius = *v;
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

impl UiWidgetAdapter<UiRadialMenu> for BuiltinWidget<UiRadialMenu> {
    fn static_type_name() -> &'static str {
        "UiRadialMenu"
    }

    fn semantics(widget: &UiRadialMenu, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        let active_label = widget
            .selected_sector
            .and_then(|idx| widget.items.get(idx))
            .map_or("", |item| item.label.as_str());
        UiSemantics::new(UiSemanticRole::Menu)
            .with_label(&widget.label)
            .with_value(active_label)
            .with_expanded(widget.is_open)
            .with_disabled(!widget.is_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiRadialMenu, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        RADIAL_MENU_PROPS
    }

    fn get_prop(widget: &UiRadialMenu, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(
            Self::static_type_name(),
            widget,
            RADIAL_MENU_ACCESSORS,
            name,
        )
    }

    fn set_prop(
        widget: &mut UiRadialMenu,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            RADIAL_MENU_PROPS,
            RADIAL_MENU_ACCESSORS,
            name,
            value,
        )
    }
}
