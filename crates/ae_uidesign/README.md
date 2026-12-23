# Aeon UI Designer

2D HUD visual design schema, UI canvas element presets, and spawning helpers for authoring in-game HUDs.

## Scope
- **In scope**: `UiElementType`, UI element presets, ECS entity spawning helpers, `UiDesignerState` lock/multi-drag capture (`capture_drag_start`), pure headless `outliner` model, exact `anchors` (`Anchors↔Corners`, `set_pivot_keep_rect`, `compute_anchor_box`), `snapping` (zoom-adaptive `RulerTick`, magnetic `compute_smart_snap` guides, `Alt` `MeasureArrow`), `layout_ops` (`Align`, `Distribute`, 8-point `UiResizeHandle`, `rotate_deg_delta`), and `nine_slice` (border clamping, 4-edge drag solving, preview line projection).
- **Out of scope**: Interactive editor viewport rendering (`ae_editor_ui`) and windowing.
