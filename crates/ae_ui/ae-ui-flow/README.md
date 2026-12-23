# `ae-ui-flow`

Runtime UI interaction, focus management, navigation, and declarative event-to-action execution.

## Crate Boundary
- **Owned**: `layers` (`UiLayerStack`, per-player `UiFocusManager`, `FallbackFocus`), `split_input` (`UiInputDeviceId`, `UiPlayerInputRouter`, `UiPlayerNavContext`, `UiRoutedPlayerPointer`), `screen_flow` (`.aeuiflow` screen stack & transition policy), `events` (`inv_world_matrix_2d` / 3D ray hit-test & DOM `Capture -> Target -> Bubble`), `input_routing` (`UiActionRouter`, `HoldToConfirmTracker`), `navigation` (gamepad spatial nav, `UiVirtualList` handoff, `UiVirtualCursor`), `gestures` (multi-touch), `drag_drop`, and `action_graph` (`.aeuiaction` no-code graph).
- **Allowed Dependencies**: `ae-ui-core`, `ae-ui-reactive`, `ae_ecs`, `ae_plugin_api`, `glam`, `serde`, `serde_json` (`ae-ui-test` in `[dev-dependencies]`).
- **Forbidden**: GPU (`wgpu`), OS clipboard/audio drivers, concrete built-in widget implementations.
