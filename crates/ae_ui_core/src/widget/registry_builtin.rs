// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Built-in atomic widget registration helper wiring all `U3.3a` ECS components into
//! [`UiWidgetRegistry`].

use crate::reflection::UiWidgetRegistry;
use ae_plugin_api::{
    UiActionBar, UiButton, UiCheckbox, UiColorPicker, UiContextMenu, UiDropdown, UiImage,
    UiKeybindWidget, UiPanel, UiProgressBar, UiRadialMenu, UiRadioOption, UiScrollBar,
    UiScrollView, UiSlider, UiSpinBox, UiSplitter, UiTable, UiTabs, UiText, UiTextInput, UiToast,
    UiToggleGroup, UiTooltip, UiTreeView, UiVirtualJoystick, UiVirtualList,
};

/// Canonical schema revision stamped for built-in atomic widgets (`v1`).
pub const ATOMIC_WIDGET_SCHEMA_VERSION: u32 = 1;

/// Registers all built-in atomic and composite `U3.3a–d` UI widgets inside `registry` for unified
/// MVVM reflection, keyframe animation, and stylesheet cascades.
pub fn register_atomic_widgets(registry: &mut UiWidgetRegistry) {
    registry.register::<UiPanel>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiImage>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiText>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiProgressBar>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiButton>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiCheckbox>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiSlider>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiSpinBox>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiToggleGroup>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiRadioOption>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiTextInput>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiColorPicker>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiDropdown>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiTabs>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiTooltip>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiContextMenu>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiRadialMenu>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiScrollBar>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiScrollView>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiSplitter>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiToast>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiVirtualList>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiTreeView>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiTable>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiVirtualJoystick>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiActionBar>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register::<UiKeybindWidget>(ATOMIC_WIDGET_SCHEMA_VERSION);
}
