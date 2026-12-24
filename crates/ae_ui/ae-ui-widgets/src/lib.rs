// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Built-in atomic and composite ECS UI widgets (`Panel`, `Image`, `Text`, `ProgressBar`,
//! `Button`, `CheckBox`, `RadioGroup`/`ToggleGroup`, `SpinBox`, `Slider`, `TextInput`,
//! `ColorPicker`, `Dropdown`, `Tabs`, `Tooltip`, `ContextMenu`, `RadialMenu`, `ScrollBar`,
//! `ScrollView`, `Splitter`, `Toast`, `VirtualList`, `TreeView`, `Table`, `VirtualJoystick`,
//! `ActionBar`, `KeybindWidget`) implementing [`UiWidget`] semantics, reflection, and cascade
//! styling.

pub mod atomic_display;
pub mod atomic_groups;
pub mod atomic_interaction;
pub mod atomic_interactive;
pub mod atomic_layout;
pub mod atomic_text_input;
pub mod composite_color_picker;
pub mod composite_container_subtrees;
pub mod composite_containers;
pub mod composite_data_subtrees;
pub mod composite_data_widgets;
pub mod composite_device_subtrees;
pub mod composite_device_widgets;
pub mod composite_lifecycle;
pub mod composite_menu_subtrees;
pub mod composite_menus;
#[cfg(test)]
mod composite_tests;
#[cfg(test)]
mod data_device_tests;
#[cfg(test)]
mod menu_container_tests;
pub mod registry_builtin;
#[cfg(test)]
mod tests;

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
