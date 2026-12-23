# `ae-ui-test`

Deterministic headless verification harness for Aeon UI systems.

## Crate Boundary
- **Owned**: `golden` (`UiGoldenSnapshot`, `LayoutTreeSnapshot`, FNV-1a snapshot diffing, `UiInputRecording`, `InputReplay`) and `test_driver` (`UiTestDriver`, fluent `dsl` helpers `click_at`/`type_text`/`assert_rect_approx`/`verify_golden_matches`/`is_rtl_mirrored`, layout invariant assertions, deterministic seed fuzz suites).
- **Allowed Dependencies**: `ae-ui-core`, `ae-ui-reactive`, `ae_ecs`, `ae_plugin_api`, `serde`, `serde_json`.
- **Forbidden**: Concrete runtime widget crates (`ae-ui-flow`, `ae-ui-widgets`) in `[dependencies]` (ensures a strictly acyclic `[dev-dependencies]` graph), GPU (`wgpu`), and OS windowing (`winit`).
