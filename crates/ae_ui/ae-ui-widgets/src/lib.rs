// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Built-in atomic and composite ECS UI widgets organized into [`atomic`], [`composite`],
//! [`registry_builtin`], and `tests`.

pub mod atomic;
pub mod composite;
pub mod registry_builtin;
#[cfg(test)]
mod tests;

pub use atomic::{
    display as atomic_display, groups as atomic_groups, interaction as atomic_interaction,
    interactive as atomic_interactive, layout as atomic_layout, text_input as atomic_text_input,
};
pub use composite::{
    color_picker as composite_color_picker, container_subtrees as composite_container_subtrees,
    containers as composite_containers, data_subtrees as composite_data_subtrees,
    data_widgets as composite_data_widgets, device_subtrees as composite_device_subtrees,
    device_widgets as composite_device_widgets, lifecycle as composite_lifecycle,
    menu_subtrees as composite_menu_subtrees, menus as composite_menus,
};

pub use ae_ui_core::{
    UiResolvedWidgetStyle, UiSemanticChecked, UiSemanticRole, UiSemantics, UiWidget,
    UiWidgetAdapter, UiWidgetContext,
};
pub use atomic_groups::resolve_option_group_entity;
pub use atomic_interaction::{
    AtomicWidgetCommand, AtomicWidgetInteractionContext, AtomicWidgetInteractionOutcome,
    dispatch_atomic_widget_command,
};
pub use atomic_text_input::{
    TextInputDispatchContext, dispatch_text_input_command, format_text_input_display,
    text_edit_config_from_input,
};
pub use composite_color_picker::{
    UiColorPickerSubtree, build_color_picker_template, spawn_color_picker_subtree,
    sync_color_picker_from_child, sync_color_picker_to_subtree,
};
pub use composite_container_subtrees::{
    ScrollInertiaStep, UiScrollBarSubtree, UiScrollViewSubtree, UiSplitterSubtree, UiToastSubtree,
    spawn_scrollbar_subtree, spawn_scrollview_subtree, spawn_splitter_subtree, spawn_toast_subtree,
    step_scrollview_inertia, step_toast_lifetime, sync_scrollbar_subtree, sync_scrollview_subtree,
    sync_splitter_subtree,
};
pub use composite_data_subtrees::{
    UiTableSubtree, UiTreeViewSubtree, UiVirtualListSubtree, UiVirtualListSyncStats,
    rebuild_treeview_rows, sort_table_column, spawn_table_subtree, spawn_treeview_subtree,
    spawn_virtual_list_subtree, sync_virtual_list_pool, toggle_treeview_node,
};
pub use composite_device_subtrees::{
    KeybindCapture, UiActionBarSubtree, UiKeybindSubtree, UiVirtualJoystickSubtree,
    begin_keybind_listen, commit_keybind_capture, spawn_action_bar_subtree, spawn_joystick_subtree,
    spawn_keybind_subtree, sync_action_bar_with_glyphs, sync_joystick_subtree,
};
pub use composite_lifecycle::{
    CompositeSyncContext, UiScrollInertiaState, step_all_scrollviews_inertia,
    sync_all_composite_subtrees, sync_composite_subtrees,
};
pub use composite_menu_subtrees::{
    UiContextMenuSubtree, UiDropdownSubtree, UiRadialMenuSubtree, UiTabsSubtree, UiTooltipSubtree,
    dismiss_popups_on_outside_click, open_context_menu, open_radial_menu, select_dropdown_option,
    select_tab_index, set_dropdown_open, spawn_context_menu_subtree, spawn_dropdown_subtree,
    spawn_radial_menu_subtree, spawn_tabs_subtree, spawn_tooltip_subtree, step_tooltip_hover,
};
pub use registry_builtin::{ATOMIC_WIDGET_SCHEMA_VERSION, BuiltinWidget, register_atomic_widgets};
