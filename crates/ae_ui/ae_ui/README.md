# `ae_ui`

Unified in-game runtime UI facade and GPU UI pass integration for Aeon Engine.

## Crate Boundary
- **Sub-Ecosystem Architecture**:
  - `ae-ui-core` (`core`): Headless UI contracts (`UiWidget`, `UiSemantics`, `UiResolvedWidgetStyle`), `taffy`/anchored layout solver, rich text, text edit state, Fenwick virtual list, geometry, and reflection registry.
  - `ae-ui-reactive` (`reactive`): `.aeuistyle`/`.aeuitheme` cascade, `.aeuitemplate` variants, `.aeuiloc` string tables, loop-guarded MVVM binding, `.aeuianim` animations, and `ResolvedUiDrawStream`.
  - `ae-ui-flow` (`flow`): `UiLayerStack`, per-player focus, `.aeuiflow` screen transitions, affine/3D DOM events, gamepad/touch navigation, drag-drop, and `.aeuiaction` no-code action graphs.
  - `ae-ui-widgets` (`widgets`): Built-in atomic & composite ECS widgets + pooled subtree builders.
  - `ae-ui-test` (`dev-dependencies` harness): `UiTestDriver`, golden snapshots, `InputReplay`, and fuzz suites.
- **Owned Directly**: GPU UI pass integration (`iris_builder`, `iris_pass`, `unified_renderer` with per-canvas `UiFrameSnapshot`, `UiTextureRegistry` with `ExternalTextureId` slot reuse, dual-atlas HintedBitmap + MTSDF `UiGlyphAtlasCache` + `DynamicAtlasAllocator` LRU shelf eviction + `ShapedTextCache` + Outline/Shadow/Underlay WGSL support, shared downsampled Dual-Kawase `UiBackdropBlurHost`, `MAX_NESTED_SDF_MASKS = 4` + `Depth24PlusStencil8` overflow `mask_stack`, `LayerCompositeHost` pooled intermediate `isolated_layer` RGBA surfaces with soft-feathered `AlphaTexture` masks & CSS `Blur`/`Brightness`/`Contrast`/`Saturate`/`DropShadow` filter stack, `RetainedLayerCache` persistent offscreen subtree caching with zero-allocation FNV-1a fingerprinting, `PaintEffectsHost` analytical `Linear`/`Radial`/`Conic` gradients + gradient text + outer/inner `BoxShadow`/glow, CPU-tessellated `UiVectorCanvas` triangles, `ShaderEffectHost` parametric isolated post-processing [`Grayscale`, `Dissolve`, `GlowPulse`, `WaveDistort`, `ChromaticAberration`, `OutlinePulse`, `ColorRamp`], `UiHdrConfig` paper-white scRGB / wide-gamut `Display P3` / `Rec.2020` / ST 2084 PQ linear output, `UiQualityTier` fallbacks, Z-ordered scissor & `BackdropFilter` pass-splitting `UnifiedUiRenderer`), runtime layout/pause bridges (`layout`, `pause_menu`, `play_digest`, `runtime_overlay`), and unified facade/prelude re-exports.
- **Out of Scope**: `winit` windowing, `ae_renderer`, `ae_editor`, and desktop IDE panels (`ae_editor_ui`).
