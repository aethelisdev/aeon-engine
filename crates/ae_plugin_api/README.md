# ae_plugin_api

Shared ECS component definitions, persistent entity/asset GUIDs, dynamic `Resources` map, `EngineModule` isolation flags, and `engine_component_registry()`.

- **In scope**: `EntityGuid`, `AssetGuid`, `component_type_hash`, POD gameplay/physics/UI (`UiPanel`, `UiText`, `UiProgressBar`, `UiButton`, `UiImage`, `UiSlider`, `UiCheckbox`, `UiTextInput`, `UiLayoutGroup`, `UiMask`, `UiFilterStack`, `UiGradient`, `UiBoxShadow`, `UiVectorCanvas`, `UiShaderEffect`, `ExternalTextureId`, `UiRenderTargetSurface`, `UiRetainedLayer`, `UiParticleEmitter`, `UiToggleGroup`, `UiRadioOption`, `UiSpinBox`, `UiColorPicker`, `UiDropdown`, `UiTabs`, `UiTooltip`, `UiContextMenu`, `UiRadialMenu`, `UiScrollBar`, `UiScrollView`, `UiSplitter`, `UiToast`, `UiVirtualList`, `UiTreeView`, `UiTable`, `UiVirtualJoystick`, `UiActionBar`, `UiKeybindWidget`)/scripting components (`ScriptStack`, `ScriptTag`), `DynamicEventBus`, and `engine_component_registry()`.
- **Out of scope**: Script runtime VMs (`ae_scripting`), rendering, and windowing.
