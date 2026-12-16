// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`UiWidget`] implementations (reflection, `semantics()`, cascade `apply_style()`) for
//! data presentation composite widgets (`UiVirtualList`, `UiTreeView`, `UiTable`).

use super::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use super::style_resolved::UiResolvedWidgetStyle;
use super::trait_def::UiWidget;
use crate::dirty::DirtyReason;
use crate::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};
use ae_plugin_api::{UiDirtyFlags, UiTable, UiTreeView, UiVirtualList};

const LAYOUT_AND_PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

const VIRTUAL_LIST_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("item_count", UiPropertyKind::Int)
        .with_category("Data")
        .with_range(0.0, 10_000_000.0)
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("item_extent", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(1.0, 4096.0)
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("scroll_offset", UiPropertyKind::Float)
        .with_category("Scroll")
        .with_range(0.0, 1_000_000_000.0)
        .with_dirty(PAINT_FLAGS, DirtyReason::StyleChanged),
    UiPropertyDescriptor::new("viewport_extent", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(0.0, 16384.0),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const VIRTUAL_LIST_ACCESSORS: &[UiPropertyAccessor<UiVirtualList>] = &[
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
        name: "item_count",
        getter: |w| UiPropertyValue::Int(i64::try_from(w.item_count).unwrap_or(i64::MAX)),
        setter: |w, val| {
            if let UiPropertyValue::Int(n) = val
                && let Ok(c) = usize::try_from(*n)
            {
                w.item_count = c;
            }
        },
    },
    UiPropertyAccessor {
        name: "item_extent",
        getter: |w| UiPropertyValue::Float(w.item_extent),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.item_extent = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "scroll_offset",
        getter: |w| UiPropertyValue::Float(w.scroll_offset),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.scroll_offset = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "viewport_extent",
        getter: |w| UiPropertyValue::Float(w.viewport_extent),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.viewport_extent = *v;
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

impl UiWidget for UiVirtualList {
    fn static_type_name() -> &'static str {
        "UiVirtualList"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::List)
            .with_label(&self.label)
            .with_value(format!("{} items", self.item_count))
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        VIRTUAL_LIST_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, VIRTUAL_LIST_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            VIRTUAL_LIST_PROPS,
            VIRTUAL_LIST_ACCESSORS,
            name,
            value,
        )
    }
}

const TREE_VIEW_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("indent_px", UiPropertyKind::Float)
        .with_category("Layout")
        .with_range(0.0, 256.0)
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::ConstraintChanged),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const TREE_VIEW_ACCESSORS: &[UiPropertyAccessor<UiTreeView>] = &[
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
        name: "indent_px",
        getter: |w| UiPropertyValue::Float(w.indent_px),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.indent_px = *v;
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

impl UiWidget for UiTreeView {
    fn static_type_name() -> &'static str {
        "UiTreeView"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Tree)
            .with_label(&self.label)
            .with_value(format!("{} rows", self.visible_rows().len()))
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TREE_VIEW_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, TREE_VIEW_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            TREE_VIEW_PROPS,
            TREE_VIEW_ACCESSORS,
            name,
            value,
        )
    }
}

const TABLE_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const TABLE_ACCESSORS: &[UiPropertyAccessor<UiTable>] = &[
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

impl UiWidget for UiTable {
    fn static_type_name() -> &'static str {
        "UiTable"
    }

    fn widget_type_name(&self) -> &'static str {
        Self::static_type_name()
    }

    fn semantics(&self, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Table)
            .with_label(&self.label)
            .with_value(format!(
                "{} rows x {} cols",
                self.rows.len(),
                self.columns.len()
            ))
            .with_disabled(!self.is_enabled || !ctx.interactable)
    }

    fn apply_style(&mut self, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            self.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TABLE_PROPS
    }

    fn list_props(&self) -> &'static [UiPropertyDescriptor] {
        Self::list_descriptors()
    }

    fn get_prop(&self, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), self, TABLE_ACCESSORS, name)
    }

    fn set_prop(
        &mut self,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            self,
            TABLE_PROPS,
            TABLE_ACCESSORS,
            name,
            value,
        )
    }
}
