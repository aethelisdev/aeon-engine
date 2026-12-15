# Aeon 2D Physics

Rapier2D rigid body simulation, hierarchical ECS synchronization (`sync_ecs`/`sync_physics`), fixed-point `1/256` chunked `CompositeGrid` contour/polygon geometry, VHACD concave decomposition, deterministic `libm` math helpers, broad-phase layer matrix groups, hot-reloadable materials, `postcard` world snapshots, and spatial queries (`Physics2DWorld`, `EcsSyncState2D`, `PhysicsCommand2D`, `CompositeGridCache2D`, `build_rapier_shape`, `determinism`, `snapshot`).

## Scope
- **In scope**: 2D physics world stepping, hierarchical ECS/physics synchronization (`Parent`/`RigidBody2D`/`Collider2D`/static colliders, bitwise teleport detection, shear orthonormalization, `InteractionGroups`, `PhysicsMaterial2DAsset` hot-reload, FIFO commands, pending joint resolution), collider shapes (primitives, VHACD polygons, uniform `edge_radius`, fixed-point `Outlines`/`Polygons` grid composites), deterministic math/snapshot boundaries, and spatial queries.
- **Out of scope**: 3D physics (`ae_physics`), rendering, and editor UI.
