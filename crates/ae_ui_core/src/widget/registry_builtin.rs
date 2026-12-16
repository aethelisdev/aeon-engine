// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Built-in atomic widget registration helper wiring all `U3.3a` ECS components into
//! [`UiWidgetRegistry`].

use crate::reflection::UiWidgetRegistry;
use ae_plugin_api::{
    UiButton, UiCheckbox, UiColorPicker, UiImage, UiPanel, UiProgressBar, UiRadioOption, UiSlider,
    UiSpinBox, UiText, UiTextInput, UiToggleGroup,
};

/// Canonical schema revision stamped for built-in atomic widgets (`v1`).
pub const ATOMIC_WIDGET_SCHEMA_VERSION: u32 = 1;

/// Registers all built-in atomic and composite `U3.3a–b` UI widgets inside `registry` for unified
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
}
