# Aeon UI

In-game ECS UI layout resolution, structural live-text digests, pause menu overlays, and isolated GPU UI pass rendering.

## Scope
- **In scope**: `UiLayoutResolver`, `compute_play_hud_digest` / `hud_text_tag`, `InGamePauseState`, shared pause/UI builders (`iris_builder`), `IrisRenderPassParams` / `iris_render_pass`, and `RuntimeHudOverlay`.
- **Out of scope**: `winit` windowing, `ae_renderer`, `ae_editor`, and desktop IDE panels (`ae_editor_ui`).
