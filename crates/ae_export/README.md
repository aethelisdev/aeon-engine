# Aeon Export

Standalone project packager providing dependency graph scanning, parallel `Intermediate/` asset cooking, `.aepak` packing, and runtime distribution bundling (`ae_export_cli`).

## Scope
- **In scope**: Asset dependency traversal (reading `.aemeta` `generate_alpha_hit_mask` opt-in), `CookedMesh`/`CookedTexture`/`CookedAudio`/companion `.hitmask` baking and serialization, type-safe `BuildSizeBudget` enforcement (`budget.rs`), 16-byte aligned `.aepak` creation, and target platform launchers.
- **Out of scope**: `wgpu`, `winit`, and editor UI panels.
- **Notes**: Android `ASTC 4x4` invokes `astcenc` when installed on `PATH` (falling back to PNG with a warning when unavailable). Desktop encodes 4x4-aligned textures to `BC7` via pure-Rust `encode_bc7_rgba8` (falling back to `RGBA8` otherwise), and offline font subsetting writes `Content/ui/baked_font_subset.json` and `Content/ui/fonts/*.subset.{ttf,otf}` alongside packed static UI atlases.
