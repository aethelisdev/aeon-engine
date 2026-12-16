// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified widget contract (`UiWidget`), built-in atomic widget implementations (`Panel`,
//! `Image`, `Text`, `ProgressBar`, `Button`, `CheckBox`, `RadioGroup`/`ToggleGroup`, `SpinBox`,
//! `Slider`), keyboard/gamepad interaction handlers, accessibility semantics (`UiSemantics`), and
//! resolved cascade style bag (`UiResolvedWidgetStyle`).

pub mod atomic_display;
pub mod atomic_groups;
pub mod atomic_interaction;
pub mod atomic_interactive;
pub mod atomic_text_input;
pub mod composite_color_picker;
#[cfg(test)]
mod composite_tests;
pub mod registry_builtin;
pub mod semantics;
pub mod style_resolved;
#[cfg(test)]
mod tests;
pub mod trait_def;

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
pub use registry_builtin::{ATOMIC_WIDGET_SCHEMA_VERSION, register_atomic_widgets};
pub use semantics::{UiSemanticChecked, UiSemanticRole, UiSemantics, UiWidgetContext};
pub use style_resolved::UiResolvedWidgetStyle;
pub use trait_def::UiWidget;
