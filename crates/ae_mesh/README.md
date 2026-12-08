# Aeon Mesh

GPU-free 3D mesh layouts, procedural primitive generators, CPU linear-blend skinning, bounding spheres, and glTF 2.0 parsing.

- **Allowed dependencies**: `ae_animation`, `ae_animator`, `ae_texture`, `bytemuck`, `glam`, `gltf` (`extras`), `serde`, `serde_json`.
- **Forbidden dependencies**: `wgpu`, `winit`, `irisui`, `ae_renderer`, `ae_ecs`, `ae_core`.

## Scope
- **In scope**: `Vertex`, `SpriteVertex`, `SkinVertex`, `GpuSkinVertex`, `GpuMorphDelta`, `MorphTargetSet`, `SubmeshAlphaMode`, `ParsedModelData`, `compute_aabb_bounding_radius`, `apply_skinning_palette`, `apply_morphs_and_skinning_cpu`, primitives, and `gltf` geometry, morph target deltas, animation clip (`CubicSpline`, morph targets, `extras`), and texture extraction.
- **Out of scope**: `wgpu` buffers/textures (`ae_renderer`) and asset directory management (`ae_assets`).
