// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Built-in atomic and composite widget adapter marker ([`BuiltinWidget`]) and registration
//! helper wiring all 31 built-in ECS UI components into [`UiWidgetRegistry`].

use ae_plugin_api::{
    UiActionBar, UiAspectRatio, UiButton, UiCanvas, UiCanvasGroup, UiCheckbox, UiColorPicker,
    UiContextMenu, UiDirtyFlags, UiDropdown, UiElement, UiImage, UiKeybindWidget, UiLayoutGroup,
    UiMask, UiPadding, UiPanel, UiPrefabInstanceLink, UiProgressBar, UiRadialMenu, UiRadioOption,
    UiRelayoutBoundary, UiRenderTransform, UiSafeArea, UiScrollBar, UiScrollView, UiSizeConstraint,
    UiSlider, UiSlot, UiSpinBox, UiSplitter, UiTable, UiTabs, UiText, UiTextInput, UiToast,
    UiToggleGroup, UiTooltip, UiTreeView, UiVirtualJoystick, UiVirtualList, UiWorldAnchor,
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
    registry.register_adapter_default::<UiElement, BuiltinWidget<UiElement>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiLayoutGroup, BuiltinWidget<UiLayoutGroup>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiPadding, BuiltinWidget<UiPadding>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter_default::<UiMask, BuiltinWidget<UiMask>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry
        .register_adapter_default::<UiPanel, BuiltinWidget<UiPanel>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry
        .register_adapter_default::<UiImage, BuiltinWidget<UiImage>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry
        .register_adapter_default::<UiText, BuiltinWidget<UiText>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter_default::<UiProgressBar, BuiltinWidget<UiProgressBar>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiButton, BuiltinWidget<UiButton>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiCheckbox, BuiltinWidget<UiCheckbox>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiSlider, BuiltinWidget<UiSlider>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiSpinBox, BuiltinWidget<UiSpinBox>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiToggleGroup, BuiltinWidget<UiToggleGroup>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiRadioOption, BuiltinWidget<UiRadioOption>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiTextInput, BuiltinWidget<UiTextInput>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiColorPicker, BuiltinWidget<UiColorPicker>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiDropdown, BuiltinWidget<UiDropdown>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter_default::<UiTabs, BuiltinWidget<UiTabs>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter_default::<UiTooltip, BuiltinWidget<UiTooltip>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiContextMenu, BuiltinWidget<UiContextMenu>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiRadialMenu, BuiltinWidget<UiRadialMenu>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiScrollBar, BuiltinWidget<UiScrollBar>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiScrollView, BuiltinWidget<UiScrollView>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiSplitter, BuiltinWidget<UiSplitter>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter_default::<UiToast, BuiltinWidget<UiToast>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter_default::<UiVirtualList, BuiltinWidget<UiVirtualList>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiTreeView, BuiltinWidget<UiTreeView>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter_default::<UiTable, BuiltinWidget<UiTable>>(ATOMIC_WIDGET_SCHEMA_VERSION);
    registry.register_adapter_default::<UiVirtualJoystick, BuiltinWidget<UiVirtualJoystick>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiActionBar, BuiltinWidget<UiActionBar>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiKeybindWidget, BuiltinWidget<UiKeybindWidget>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiCanvas, BuiltinWidget<UiCanvas>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiSizeConstraint, BuiltinWidget<UiSizeConstraint>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiAspectRatio, BuiltinWidget<UiAspectRatio>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiRelayoutBoundary, BuiltinWidget<UiRelayoutBoundary>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiRenderTransform, BuiltinWidget<UiRenderTransform>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiCanvasGroup, BuiltinWidget<UiCanvasGroup>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiSafeArea, BuiltinWidget<UiSafeArea>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiWorldAnchor, BuiltinWidget<UiWorldAnchor>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiDirtyFlags, BuiltinWidget<UiDirtyFlags>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry.register_adapter_default::<UiPrefabInstanceLink, BuiltinWidget<UiPrefabInstanceLink>>(
        ATOMIC_WIDGET_SCHEMA_VERSION,
    );
    registry
        .register_adapter_default::<UiSlot, BuiltinWidget<UiSlot>>(ATOMIC_WIDGET_SCHEMA_VERSION);
}
