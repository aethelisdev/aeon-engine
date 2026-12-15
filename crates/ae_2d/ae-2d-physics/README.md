# Aeon 2D Physics

Rapier2D rigid body simulation, collision detection, fixed-point `1/256` chunked `CompositeGrid` contour/polygon geometry, VHACD concave decomposition, deterministic `libm` math helpers, `postcard` world snapshots, and spatial queries (`Physics2DWorld`, `CompositeGridCache2D`, `build_rapier_shape`, `determinism`, `snapshot`).

## Scope
- **In scope**: 2D physics world stepping, body types, collider shapes (primitives, VHACD polygons, uniform `edge_radius`, fixed-point `Outlines`/`Polygons` grid composites), deterministic math/snapshot boundaries, and spatial queries.
- **Out of scope**: 3D physics (`ae_physics`), rendering, and editor UI.
