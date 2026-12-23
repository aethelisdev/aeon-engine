# Aeon UI Designer

2D HUD visual design schema, UI canvas element presets, and spawning helpers for authoring in-game HUDs.

## Scope
- **In scope**: `UiElementType`, UI element presets, ECS entity spawning helpers, `UiDesignerState` lock/multi-drag capture (`capture_drag_start`), pure headless `outliner` model, exact `anchors` (`Anchors↔Corners`, `set_pivot_keep_rect`, `compute_anchor_box`), `snapping` (zoom-adaptive `RulerTick`, magnetic `compute_smart_snap` guides, `Alt` `MeasureArrow`), `layout_ops` (`Align`, `Distribute`, 8-point `UiResizeHandle`, `rotate_deg_delta`), `nine_slice` (border clamping, 4-edge drag solving, preview line projection), `breakpoints` (7 responsive device presets, `ae_ui_core::SafeAreaInsets` guides, `FoldableDual` hinge rect), `preview_overrides` (`<Slot>` + `ExposedProp` + Variant template preview delegating to `ae_ui_reactive::template`, `MockViewModelPreview` backed by `UiViewModel`), `wcag` (WCAG 2.1 luminance/contrast & touch-target auditing reusing `ae_ui_core::srgb_to_linear_channel`), and `anim_editor` (`.aeuianim` timeline, `EntityGuid` track binding, `Step`/`CubicBezier` curve editing, and wrap-mode scrubbing delegating to `ae_ui_reactive::animation`).
- **Out of scope**: Interactive editor viewport rendering (`ae_editor_ui`) and windowing.
