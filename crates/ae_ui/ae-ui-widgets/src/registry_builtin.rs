// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Built-in atomic and composite widget adapter marker ([`BuiltinWidget`]) and registration
//! helper wiring all 27 built-in ECS UI components into [`UiWidgetRegistry`].

use ae_plugin_api::{
    UiActionBar, UiButton, UiCheckbox, UiColorPicker, UiContextMenu, UiDropdown, UiImage,
    UiKeybindWidget, UiPanel, UiProgressBar, UiRadialMenu, UiRadioOption, UiScrollBar,
    UiScrollView, UiSlider, UiSpinBox, UiSplitter, UiTable, UiTabs, UiText, UiTextInput, UiToast,
    UiToggleGroup, UiTooltip, UiTreeView, UiVirtualJoystick, UiVirtualList,
};
use ae_ui_core::reflection::UiWidgetRegistry;
use std::marker::PhantomData;

/// Zero-sized stateless adapter marker pairing a built-in `ae_plugin_api` UI component `W` with
/// [`UiWidgetAdapter`](ae_ui_core::UiWidgetAdapter) inside `ae-ui-widgets`.
pub struct BuiltinWidget<W>(PhantomData<fn() -> W>);

/// Canonical schema revision stamped for built-in atomic and composite widgets (`v1`).
pub const ATOMIC_WIDGET_SCHEMA_VERSION: u32 = 1;

/// Registers all built-in atomic and composite `U3.3a–d` UI widgets inside `registry` for unified
/// MVVM reflection, keyframe animation, accessibility semantics, and stylesheet cascades.
pub fn register_atomic_widgets(registry: &mut UiWidgetRegistry) {
    registry.register_adapter::<UiPanel, BuiltinWidget<UiPanel>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiImage, BuiltinWidget<UiImage>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiText, BuiltinWidget<UiText>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiProgressBar, BuiltinWidget<UiProgressBar>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter::<UiButton, BuiltinWidget<UiButton>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry
        .register_adapter::<UiCheckbox, BuiltinWidget<UiCheckbox>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiSlider, BuiltinWidget<UiSlider>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiSpinBox, BuiltinWidget<UiSpinBox>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiToggleGroup, BuiltinWidget<UiToggleGroup>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter::<UiRadioOption, BuiltinWidget<UiRadioOption>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter::<UiTextInput, BuiltinWidget<UiTextInput>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiColorPicker, BuiltinWidget<UiColorPicker>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter::<UiDropdown, BuiltinWidget<UiDropdown>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiTabs, BuiltinWidget<UiTabs>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiTooltip, BuiltinWidget<UiTooltip>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiContextMenu, BuiltinWidget<UiContextMenu>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter::<UiRadialMenu, BuiltinWidget<UiRadialMenu>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter::<UiScrollBar, BuiltinWidget<UiScrollBar>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiScrollView, BuiltinWidget<UiScrollView>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter::<UiSplitter, BuiltinWidget<UiSplitter>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiToast, BuiltinWidget<UiToast>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiVirtualList, BuiltinWidget<UiVirtualList>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter::<UiTreeView, BuiltinWidget<UiTreeView>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiTable, BuiltinWidget<UiTable>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiVirtualJoystick, BuiltinWidget<UiVirtualJoystick>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter::<UiActionBar, BuiltinWidget<UiActionBar>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter::<UiKeybindWidget, BuiltinWidget<UiKeybindWidget>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
}
