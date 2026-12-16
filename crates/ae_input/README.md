# Aeon Input

Three-state physical keyboard/mouse/touch input tracking, active device auto-detection, cursor auto-hide policy, priority-layered context routing, and JSON-serializable virtual action/axis bindings (`InputManager`, `ActionMap`, `AxisBinding`, `InputContextRouter`, `InputDeviceTracker`, `TouchContactSnapshot`).

## Scope
- **In scope**: Pressed/just-pressed/just-released tracking, pointer/scroll deltas, multi-touch `TouchContactSnapshot` streaming, `InputDeviceKind`/`InputDeviceTracker` auto-detection & cursor hiding, priority `InputContextRouter` isolation, and `Config/input.json` serialization.
- **Out of scope**: UI hit-testing (`ae_ui_core` / `irisui`), UI navigation graphs, pointer capture arbitration, and window event loops.
