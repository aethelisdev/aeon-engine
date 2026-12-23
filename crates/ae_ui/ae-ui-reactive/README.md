# `ae-ui-reactive`

Data-driven UI appearance, reactivity, animation, and backend-agnostic CPU draw stream generation.

## Crate Boundary
- **Owned**: `style` (`.aeuistyle` selector cascade + `.aeuitheme` hot reload), `template` (`.aeuitemplate` variants & override diffs), `localization` (`.aeuiloc` reactive string tables, `unicode-bidi` UAX #9 BiDi visual runs, pure-Rust CLDR/ICU plural/select/number/currency/date formatter), `binding` (loop-guarded MVVM expressions & converters), `animation` (`.aeuianim` timelines, springs, state machines, per-glyph FX, scroll-driven tracks, `ArcLengthPath` motion-path sampling, additive blending), and `draw_stream` (`ResolvedUiDrawStream`, external render-target surfaces, retained layer scopes, quality-budgeted UI particle quads).
- **Allowed Dependencies**: `ae-ui-core`, `ae_ecs`, `ae_plugin_api`, `serde`, `serde_json`, `unicode-bidi`.
- **Forbidden**: GPU (`wgpu`), pointer/focus routing, concrete widget ECS systems, or OS windowing.
