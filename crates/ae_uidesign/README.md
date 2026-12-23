# Aeon UI Designer

2D HUD visual design schema, UI canvas element presets, and spawning helpers for authoring in-game HUDs.

## Scope
- **In scope**: `UiElementType`, UI element presets, ECS entity spawning helpers, `UiDesignerState` lock/multi-drag capture (`capture_drag_start`), pure headless `outliner` model, exact `anchors` (`Anchors↔Corners`, `set_pivot_keep_rect`, `compute_anchor_box`), `snapping` (zoom-adaptive `RulerTick`, magnetic `compute_smart_snap` guides, `Alt` `MeasureArrow`), `layout_ops` (`Align`, `Distribute`, 8-point `UiResizeHandle`, `rotate_deg_delta`), `nine_slice` (border clamping, 4-edge drag solving, preview line projection), `breakpoints` (7 responsive device presets, `ae_ui_core::SafeAreaInsets` guides, `FoldableDual` hinge rect), `preview/` (`preview_overrides`, `template_catalog`, `flow_prototype`, `asset_diff`, and `productivity` with `Hug`/`Fill`/`Fixed` sizing, `:hover/:pressed` state locks, `UiDpiScaleCurve`, CPU overdraw heatmap, Locale/RTL overflow badges, and `AETP` Live Device Push frames), `wcag` (WCAG 2.1 luminance/contrast & touch-target auditing), and `editors/` (`anim_editor`, `state_machine_editor`, `action_graph_editor`, `binding_editor`, `theme_loc_editor`).
- **Out of scope**: Interactive editor viewport rendering (`ae_editor_ui`) and windowing.
