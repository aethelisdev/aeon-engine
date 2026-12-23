# Aeon UI Designer

2D HUD visual design schema, UI canvas element presets, and spawning helpers for authoring in-game HUDs.

## Scope
- **In scope**: `UiElementType`, UI element presets, ECS entity spawning helpers, `UiDesignerState` lock/multi-drag capture (`capture_drag_start`), and pure headless `outliner` model (`UiOutlinerRow`, cycle-safe DFS hierarchy traversal, component-driven kind detection, search filtering).
- **Out of scope**: Interactive editor viewport rendering (`ae_editor_ui`) and windowing.
