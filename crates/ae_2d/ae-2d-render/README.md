# Aeon 2D Render

WGPU instanced 2D sprite quad batching (`SpriteBatcher`, `Sprite2DPipeline`, `SpriteInstance`) and indexed deformed 2D skeletal mesh rendering (`Mesh2DBatcher`, `Mesh2DPipeline`, `Mesh2DVertex`).

## Scope
- **In scope**: GPU quad/instance buffers, indexed triangle mesh buffers, texture batch splitting, shared 2D camera/texture layouts, and WGSL 2D shaders (`sprite2d.wgsl`, `mesh2d.wgsl`).
- **Out of scope**: 3D forward PBR (`ae_pbr`), skeletal kinematics/IK (`ae-2d-skeleton`), window management, and asset scanning.
