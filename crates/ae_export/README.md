# Aeon Export

Standalone project packager providing dependency graph scanning, parallel `Intermediate/` asset cooking, `.aepak` packing, and runtime distribution bundling (`ae_export_cli`).

## Scope
- **In scope**: Asset dependency traversal (reading `.aemeta` `generate_alpha_hit_mask` opt-in), `CookedMesh`/`CookedTexture`/`CookedAudio`/companion `.hitmask` baking and serialization, type-safe `BuildSizeBudget` enforcement (`budget.rs`), 16-byte aligned `.aepak` creation, and target platform launchers.
- **Out of scope**: `wgpu`, `winit`, and editor UI panels.
- **Notes**: Android `ASTC 4x4` invokes `astcenc` when installed on `PATH` (falling back to pure-Rust `ETC2`). Desktop currently stores `RGBA8` (`CookedTextureFormat::Bc7` schema is reserved; no pure-Rust BC7 encoder is bundled).
