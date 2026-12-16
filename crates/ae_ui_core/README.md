# Aeon UI Core (`ae_ui_core`)

Headless, deterministic runtime UI evaluation engine independent of GPU rendering, windowing, and OS clipboard libraries.

## Scope
- **In scope**: Granular `DirtyReason` + `UiRelayoutBoundary` invalidation (`dirty`), pure traits (`UiTextMeasurer`, `UiClipboard`, `UiFeedbackEvent`), `taffy 0.16` + `RectTransform` layout solver (`layout_solver`), markup Rich Text / `AutoFit` / `Ellipsis` / `PseudoLocalization` (`rich_text`), NineSlice/Tiled/PreserveAspect/Radial360 generators (`geometry`), CPU 1-bit alpha hit masks (`alpha_mask`), `UiFrameStats` (`stats`), $O(\log N)$ Fenwick virtualized list offsets (`virtual_list`), and 3D world-to-screen anchor projection (`world_anchor`).
- **Out of scope**: GPU shader/surface rendering (`wgpu`), desktop editor framework (`irisui`), OS windowing (`winit`), OS clipboard concrete backends (`arboard`), and audio drivers.
