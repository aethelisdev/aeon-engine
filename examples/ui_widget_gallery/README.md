# UI Widget Gallery (Out-of-Core Example Kit)

Standalone sample kit demonstrating game-specific HUD widgets built strictly outside engine core (`ae_ui` / `ae_plugin_api`):

- **Minimap** (`minimap.rs`): Rotation-aware world XZ → radar projection with circular/square edge clamping.
- **Nameplate** (`nameplate.rs`): Screen-space anchor projection reusing `ae_ui::core::project_world_anchor`.
- **Floating Damage Numbers** (`floating_damage.rs`): Fixed-capacity pooled arc/fade combat text entries honoring `reduce_motion`.
- **Golden Showcase** (`gallery_scene.rs`): Deterministic `ResolvedUiDrawStream` rendered via `UnifiedUiRenderer` offscreen `wgpu` tests (`tests/gallery_golden.rs`).
