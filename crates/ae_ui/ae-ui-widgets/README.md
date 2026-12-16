# `ae-ui-widgets`

Built-in atomic and composite ECS UI widgets for Aeon Engine.

## Crate Boundary
- **Owned**: `register_atomic_widgets`, atomic `UiWidget` implementations (`UiPanel`, `UiImage`, `UiText`, `UiProgressBar`, `UiButton`, `UiCheckbox`, `UiToggleGroup`, `UiRadioOption`, `UiSpinBox`, `UiSlider`, `UiTextInput`), and thin state + inner ECS subtree builders (`UiColorPicker`, `UiDropdown`, `UiTabs`, `UiTooltip`, `UiContextMenu`, `UiRadialMenu`, `UiScrollBar`, `UiScrollView`, `UiSplitter`, `UiToast`, `UiVirtualList`, `UiTreeView`, `UiTable`, `UiVirtualJoystick`, `UiActionBar`, `UiKeybindWidget`).
- **Allowed Dependencies**: `ae-ui-core`, `ae-ui-reactive`, `ae-ui-flow`, `ae_ecs`, `ae_plugin_api` (`ae-ui-test` in `[dev-dependencies]`).
- **Forbidden**: GPU (`wgpu`), OS windowing (`winit`), or desktop editor panels (`ae_editor_ui` / `irisui`).
