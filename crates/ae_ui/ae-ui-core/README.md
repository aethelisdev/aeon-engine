# `ae-ui-core`

Foundational, headless, deterministic runtime UI primitives and contracts for Aeon Engine.

## Crate Boundary
- **Owned**: `traits` (`UiTextMeasurer`, `UiClipboard`, `UiFeedbackQueue`), `accessibility` (`UiAccessibilitySettings`, `UiColorBlindMode` linear matrices, `text_scale`, `high_contrast`, `reduce_motion`), `split_screen` (`UiSplitScreenLayout`, `UiPlayerViewport`, edge-aware `SafeAreaInsets` slicing, `resolve_canvas_viewport`), `dirty`, `alpha_mask`, `geometry`, `vector` (adaptive Bezier flattening, SVG `d` parser, ear-clipping fill & miter stroke tessellation), `particles` (deterministic `UiParticlePool` obeying quality budgets), `color_management` (`sRGB`/`Display P3`/`Rec.2020`, scRGB paper-white & ST 2084 PQ math), `quality` (`UiQualityTier`, `UiQualityProfile`, `UiQualityFallbackTable`), `stats`, `virtual_list`, `world_anchor`, `rich_text`, `text_edit`, `input_glyphs`, `layout_solver` (`taffy` + `RectTransform`), `trace` (`UiInspectorTrace`, `UiCpuProfiler`, `UiWidgetCostPhase`, `UiWidgetCpuCost`), `template_patch` (`UiTemplatePatch`, `UiTemplatePatchOp`, `UiTemplatePatchError`), `contract` (`UiWidget`, `UiSemantics`, `UiResolvedWidgetStyle`), and `reflection` (`UiWidgetRegistry`).
- **Allowed Dependencies**: `ae_ecs`, `ae_plugin_api`, `glam`, `serde`, `serde_json`, `taffy`.
- **Forbidden**: GPU (`wgpu`), desktop editor/toolkit (`irisui*`), windowing (`winit`), OS clipboard (`arboard`), concrete widgets, animations, styling cascades, or test harnesses.
