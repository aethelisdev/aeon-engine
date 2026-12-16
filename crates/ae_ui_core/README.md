# Aeon UI Core

Headless, deterministic runtime UI evaluation core for layout, widgets, reflection, MVVM binding, templates, styles, localization, animation, rich text, CPU geometry, virtual lists, world anchoring, and diagnostics.

## Scope
- **In scope**: `taffy` + `RectTransform` layout (`layout_solver`), dirty invalidation (`dirty`), `UiWidget` + `UiSemantics` + resolved styles (`widget`), property descriptors + `UiWidgetRegistry` (`reflection`), `UiViewModel` + converters + loop-guarded MVVM runtime (`binding`), parameterized `.aeuitemplate` + variant sets + override diffs (`template`), selector cascade + `.aeuitheme` tokens + `StyleSourceTrace` (`style`), `.aeuiloc` string tables + reactive formatting (`localization`), `EntityGuid`-targeted `.aeuianim` timelines + springs + state machines + glyph FX (`animation`), Rich Text parsing/fitting (`rich_text`), CPU NineSlice/Tiled/Radial geometry (`geometry`), 1-bit alpha hit masks (`alpha_mask`), Fenwick virtual lists (`virtual_list`), 3D world anchors (`world_anchor`), frame stats (`stats`), diagnostic traces (`trace`), deterministic test driver/fuzz harness (`test_driver`), and platform traits (`traits`).
- **Out of scope**: GPU rendering and glyph atlases (`ae_ui` / `wgpu`), desktop editor panels (`ae_editor_ui` / `irisui`), OS windowing (`winit`), and concrete OS clipboard/audio drivers (`ae_runtime` / `ae_editor_app`).
