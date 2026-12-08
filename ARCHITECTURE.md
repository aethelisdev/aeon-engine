# Aeon Engine Architecture

This document describes the workspace crate topology, binary world and asset persistence formats, execution lifecycle, and engineering invariants of Aeon Engine and the Iris UI framework.

---

## 1. Architectural Principles

1. **Memory Safety & Minimal ABI `unsafe` Boundaries:**  
   53 of the 54 workspace crates inherit `[workspace.lints.rust]` enforcing `unsafe_code = "forbid"` with zero `#[allow(...)]` suppressions across core engine, physics, renderer, editor, and `irisui` crates. Only two isolated ABI boundaries permit `unsafe`:
   - `ae_runtime_android` overrides `[lints.rust] unsafe_code = "allow"` exclusively for the single `#[unsafe(no_mangle)]` `android_main` native loader entrypoint (zero `unsafe` blocks in source).
   - `sdk/rust/aeon_wasm_sdk` (`#![no_std]` `wasm32` guest SDK outside workspace members) isolates `GlobalAlloc` linear-memory management, `unsafe extern "C"` host ABI imports, raw pointer slice conversions, and `#[unsafe(no_mangle)]` guest callbacks. Extensible gameplay code runs inside sandboxed WebAssembly (`wasmi` / `wasmtime`) and `rhai` runtimes (`ae_scripting*`) without native dynamic library loading.

2. **Unidirectional Dependency Flow & Backend Isolation:**  
   Cycles between engine subsystems are disallowed. Foundation crates (`ae_ecs`, `ae_animator`, `ae_plugin_api`, `ae_core`, `ae_world`) have zero dependency on rendering, editor, or application host crates. The external ECS storage backend (`hecs`) is encapsulated strictly behind `crates/ae_ecs`.

3. **Engine vs. Iris UI Separation:**  
   `irisui` is a standalone retained-mode UI framework under `crates/irisui/` structured for independent publishing to `crates.io`. It carries zero dependencies on `ae_ecs`, `ae_core`, or any `ae_*` engine crate. Editor panels (`ae_editor_ui`) and runtime overlays (`ae_ui`) consume `irisui` exclusively through its public declarative API.

4. **Decoupled Scene, Scripting, Animation & App Host Layers (`ae_scene` & `ae_app` vs. `ae_runtime` & `ae_editor_app`):**  
   UI-free scene lifecycle responsibilities (`serialization`, `loader`, `streaming::RuntimeStreamingManager`, `.aeprefab` `Prefab`, `EditorAutosaveState`, entity `spawning`, `asset_spawning`, `components`, `builtin_components`, and `migrate_ae_scene`) live in `ae_scene` without `ae_editor`, `irisui`, or `rfd` dependencies. Transform math, TRS composition/decomposition, `cgmath <-> glam` interop, hierarchy propagation, keep-world reparenting, and `SpatialGrid` live in `ae_transform`.  
   Headless application orchestration (`AeApp`, `AppPhase`, `AppSchedule`, `AppPlugin`, `PluginRegistry`, `PluginGroup`, `PluginGroupBuilder`, `DefaultCorePlugins`, `CoreWorld`, `NonSendResources`, `RenderHost`, `SimulationHost`, `AnimatorPipeline`, `scripting_host`, `behavior_runner`, and `simulation`) resides in `ae_app` with zero `winit`, `ae_editor*`, `irisui`, `rfd`, `ae_export`, or `ae_mcp` dependencies and composable Cargo feature gates (`default = ["gameplay", "2d"]`). `ae_renderer` operates through `RenderSurfaceSize`, `wgpu::SurfaceTarget<'static>`, and `UiRenderCallback` with zero `winit`, `irisui`, or `gltf` dependencies, while `irisui` WGPU pass orchestration (`iris_render_pass`) lives in `ae_ui` (zero `ae_renderer` / `winit`). Standalone players (`ae_runtime` and `ae_runtime_android`) layer directly on `ae_app`, `ae_scene`, and `ae_ui`, while `ae_editor_app` (`EditorSession`) composes `ae_app`, `ae_editor`, `ae_editor_ui`, `ae_export`, and `ae_mcp` for desktop studio tooling.

5. **Data-Driven Type Identification:**  
   Subsystem dispatch, scripted property schemas, animation identity, and ECS serialization rely on deterministic 64-bit FNV-1a type hashes (`component_type_hash`), persistent GUIDs (`EntityGuid`, `AssetGuid`, `StableNodeId`/`StableParamId`), strongly typed Rust enums, and dense compiled indices rather than string-matching heuristics.

---

## 2. Workspace Dependency Topology

The workspace comprises **54 modular crates** organized across seven architectural layers (solid arrows `-->` denote unconditional workspace dependencies; dashed arrows `-. feature .->` denote Cargo feature-gated optional dependencies):

```mermaid
graph TD
    subgraph Foundation["Foundation, ECS & Animator Schema Layer"]
        ae_ecs["ae_ecs (Backend-Isolated ECS & ComponentRegistry)"]
        ae_animator["ae_animator (Unified State Machine, BlendSpace2D, Montage & SyncGroup Compiler)"]
        ae_camera["ae_camera (Camera, Projections, Frustum, CameraUniform, ViewportRect)"]
        ae_camera --> ae_light["ae_light (Light, Shadow/Sky Tiers, CSM Cascades, Atmosphere/Fog, Uniforms; Zero wgpu)"]
        ae_ecs --> ae_plugin_api["ae_plugin_api (GUIDs, POD Components, Animator, ScriptStack, Builtin Registry ABI)"]
        ae_animator --> ae_plugin_api
        ae_light --> ae_plugin_api
        ae_camera --> ae_camera_controller["ae_camera_controller (Free-Fly, Pan/Zoom, Focus, Follow/Orbit)"]
        ae_ecs --> ae_camera_controller
        ae_plugin_api --> ae_camera_controller
        ae_ecs --> ae_core["ae_core (Resources, DynamicEventBus, EngineMode, EngineModule, Behavior; Zero winit/glam)"]
        ae_plugin_api --> ae_core
        ae_ecs --> ae_state["ae_state (GameState, StateManager, StateTransition)"]
        ae_plugin_api --> ae_state
        ae_time["ae_time (Time, Fixed-Timestep Accumulator, FramePacer; Zero External Deps)"]
        ae_diagnostic["ae_diagnostic (Profiler, FrameRingBuffer, Timings, DrawCallBreakdown, VramStats)"]
        ae_ecs --> ae_transform["ae_transform (TRS Matrix, Conversions, Hierarchy, Reparent, SpatialGrid)"]
        ae_plugin_api --> ae_transform
        ae_input["ae_input (InputManager, ActionMap, AxisBinding, KeyCode, MouseButton)"]
        ae_plugin_api --> ae_world[".aeworld / .aechunk / .aepak / .aesave / .aedata, VFS, Cooked"]
        ae_plugin_api --> ae_texture["ae_texture (CPU Pixel/Mip Decoding & VFS Loaders)"]
        ae_world --> ae_texture
        ae_plugin_api --> ae_audio["ae_audio (Spatial 3D Audio & CookedAudio)"]
        ae_ecs --> ae_audio
        ae_world --> ae_audio
        ae_ecs --> ae_uidesign["ae_uidesign (In-Game UI Design Schema)"]
        ae_plugin_api --> ae_uidesign
    end

    subgraph Pipeline3D["3D Engine, Animation, Gizmos, Assets & GPU Layer"]
        ae_core --> ae_physics["ae_physics (Rapier3D & KCC)"]
        ae_ecs --> ae_physics
        ae_plugin_api --> ae_physics
        ae_transform --> ae_physics
        ae_animator --> ae_animation["ae_animation (PoseEvaluator, PoseGraph, MotionMatcher, RigAvatar, IK, SpringBone, .aeanim)"]
        ae_animation --> ae_mesh["ae_mesh (Vertex, Submesh, Primitives, Morphs, Skinning, Bounds, glTF 2.0; Zero wgpu)"]
        ae_texture --> ae_mesh
        ae_camera --> ae_gizmos["ae_gizmos (TransformGizmo, DebugShapes, RootMotion Wireframes, Compass; Zero wgpu)"]
        ae_camera --> ae_pbr["ae_pbr (PBR, Material Palette, CSM Shadows, Sky, Grid, Sprite/Indirect Pipelines)"]
        ae_light --> ae_pbr
        ae_mesh --> ae_pbr
        ae_plugin_api --> ae_pbr
        ae_post_process["ae_post_process (Bloom, Tonemapping, MSAA Targets, Selection Outline)"]
        ae_camera --> ae_renderer["ae_renderer (AeonGPU, GpuSceneBuffer, Hi-Z Compute Culling, DrawIndirect, MorphSkin; Zero winit/gltf)"]
        ae_diagnostic --> ae_renderer
        ae_light --> ae_renderer
        ae_mesh --> ae_renderer
        ae_pbr --> ae_renderer
        ae_post_process --> ae_renderer
        ae_transform --> ae_renderer
        ae_ecs --> ae_renderer
        ae_core --> ae_renderer
        ae_plugin_api --> ae_renderer
        ae_texture --> ae_renderer
        ae_animation --> ae_renderer
        ae_world --> ae_renderer
        ae_gizmos --> ae_gizmos_render["ae_gizmos_render (GizmoRenderer, DebugRenderer, BillboardSystem)"]
        ae_ecs --> ae_gizmos_render
        ae_light --> ae_gizmos_render
        ae_plugin_api --> ae_gizmos_render
        ae_renderer --> ae_gizmos_render
        ae_transform --> ae_gizmos_render
        ae_audio --> ae_gizmos_render
        ae_core --> ae_assets["ae_assets (Scanner, File Ops, glTF/.aeanim Import, Thumbnails, ScriptData)"]
        ae_mesh --> ae_assets
        ae_plugin_api --> ae_assets
        ae_renderer --> ae_assets
        ae_texture --> ae_assets
        ae_world --> ae_assets
    end

    subgraph Pipeline2D["2D Engine Subsystem (crates/ae_2d)"]
        ae_camera --> ae_2d_core["ae-2d-core (2D Camera, Transform, Sorting)"]
        ae_ecs --> ae_2d_core
        ae_plugin_api --> ae_2d_core
        ae_2d_core --> ae_2d_render["ae-2d-render (Instanced Sprite & Skinned Mesh2D Batcher)"]
        ae_2d_physics["ae-2d-physics (Rapier2D Simulation)"]
        ae_animator --> ae_2d_anim["ae-2d-animation (SpriteClip2D, Curves & Events)"]
        ae_animator --> ae_2d_skel["ae-2d-skeleton (Skeleton2D, TwoBone/FABRIK 2D IK & LBS Skinning)"]
        ae_2d_core --> ae_2d["ae_2d (Unified 2D Facade)"]
        ae_2d_render --> ae_2d
        ae_2d_physics --> ae_2d
        ae_2d_anim --> ae_2d
        ae_2d_skel --> ae_2d
        ae_camera --> ae_2d
        ae_ecs --> ae_2d
        ae_plugin_api --> ae_2d
        ae_renderer --> ae_2d
        ae_texture --> ae_2d
        ae_transform --> ae_2d
    end

    subgraph ScriptingAndScene["Scripting Sandbox & Scene Lifecycle"]
        ae_core --> ae_scripting["ae_scripting (Wavefront Parallel ScriptManager, WorkerOutputShard, Timers, Read Caches)"]
        ae_ecs --> ae_scripting
        ae_gizmos --> ae_scripting
        ae_input --> ae_scripting
        ae_light --> ae_scripting
        ae_physics --> ae_scripting
        ae_plugin_api --> ae_scripting
        ae_transform --> ae_scripting
        ae_world --> ae_scripting
        ae_scripting --> ae_scripting_wasm["ae_scripting_wasm (Wasmi, Wasmtime, Live Rust Compiler & ABI Linker)"]
        ae_scripting --> ae_scripting_rhai["ae_scripting_rhai (Rhai Engine, Scoped Isolation, Timers & Watch REPL)"]
        ae_scripting_wasm --> ae_scripting_rhai

        ae_assets --> ae_scene["ae_scene (World I/O, Streaming, Prefab, Autosave, Spawning, ComponentRegistry Ops)"]
        ae_transform --> ae_scene
        ae_mesh --> ae_scene
        ae_world --> ae_scene
        ae_renderer --> ae_scene
        ae_light --> ae_scene
        ae_audio --> ae_scene
        ae_animation --> ae_scene
        ae_2d --> ae_scene
    end

    subgraph IrisUI_Framework["Iris UI Framework (crates/irisui)"]
        iris_core["irisui-core"] --> iris_layout["irisui-layout"]
        iris_core --> iris_text["irisui-text"]
        iris_core --> iris_wgpu["irisui-wgpu"]
        iris_text --> iris_wgpu
        iris_core --> iris_widgets["irisui-widgets (clipboard-os)"]
        iris_layout --> iris_widgets
        iris_text --> iris_widgets
        iris_wgpu --> iris_widgets
        iris_widgets --> iris_dock["irisui-dock"]
        iris_widgets --> iris_winit["irisui-winit"]
        iris_dock --> iris_workbench["irisui-workbench"]
        iris_winit --> iris_workbench
        iris_wgpu --> iris_workbench
        iris_workbench --> irisui["irisui (Top-Level Facade)"]
    end

    subgraph Tooling["Export, Inspection & Project Management"]
        ae_mesh --> ae_export["ae_export (Cooker, .aepak Packer, Script/.aedata Bundler; Zero wgpu)"]
        ae_texture --> ae_export
        ae_audio --> ae_export
        ae_world --> ae_export
        irisui --> ae_mcp["ae_mcp (Inspect Server & Visual Overlay)"]
        ae_world --> ae_launcher["ae_launcher (Project Hub)"]
        irisui --> ae_launcher
    end

    subgraph Runtime_And_Hosts["App Core, Runtimes & Desktop Studio"]
        ae_core --> ae_ui["ae_ui (In-Game UI Layout, HUD State, Pause Menu, RuntimeHudOverlay, iris_render_pass; Zero winit)"]
        ae_ecs --> ae_ui
        ae_plugin_api --> ae_ui
        ae_state --> ae_ui
        iris_widgets --> ae_ui
        iris_wgpu --> ae_ui

        ae_core --> ae_app["ae_app (AeApp, Schedules, PluginRegistry, CoreWorld, RenderHost, SimulationHost, AnimatorPipeline)"]
        ae_ecs --> ae_app
        ae_input --> ae_app
        ae_plugin_api --> ae_app
        ae_time --> ae_app
        ae_world --> ae_app
        ae_scene -. "scene" .-> ae_app
        ae_ui -. "ui" .-> ae_app
        ae_state -. "state" .-> ae_app
        ae_camera -. "rendering/physics/audio" .-> ae_app
        ae_camera_controller -. "gameplay" .-> ae_app
        ae_physics -. "physics" .-> ae_app
        ae_audio -. "audio" .-> ae_app
        ae_animator -. "gameplay" .-> ae_app
        ae_transform -. "rendering/physics" .-> ae_app
        ae_renderer -. "rendering" .-> ae_app
        ae_light -. "rendering" .-> ae_app
        ae_animation -. "animation" .-> ae_app
        ae_scripting -. "scripting" .-> ae_app
        ae_scripting_wasm -. "script-wasmi / script-wasmtime / script-live-compiler" .-> ae_app
        ae_scripting_rhai -. "script-rhai" .-> ae_app
        ae_2d -. "2d" .-> ae_app

        ae_app --> ae_runtime["ae_runtime (Desktop Standalone Player; Zero irisui/ae_editor)"]
        ae_ui --> ae_runtime
        ae_scene --> ae_runtime
        ae_runtime --> ae_runtime_android["ae_runtime_android (Android cdylib Entrypoint; Wasmi + Rhai)"]

        ae_editor_deps["ae_editor (Picking, Selection, Snapping, Undo/Redo, Ground Drop; Zero wgpu/winit)"]
        ae_editor_deps --> ae_editor_ui["ae_editor_ui (Declarative IDE Views, Animator & Timeline Studios)"]
        irisui --> ae_editor_ui
        iris_winit --> ae_editor_ui
        ae_assets --> ae_editor_ui
        ae_scene --> ae_editor_ui
        ae_animator --> ae_editor_ui
        ae_animation --> ae_editor_ui
        ae_scripting --> ae_editor_ui

        ae_app --> ae_editor_app["ae_editor_app (Desktop Studio IDE & EditorSession)"]
        ae_editor_deps --> ae_editor_app
        ae_editor_ui --> ae_editor_app
        ae_gizmos_render --> ae_editor_app
        ae_export --> ae_editor_app
        ae_mcp -. "mcp" .-> ae_editor_app
    end
```

---

## 3. Binary Data Architecture & Modular Project Tree

Every project initialized by `ae_launcher` or opened via `--project` follows a partitioned workspace layout managed by `ae_world::ProjectWorkspaceLayout`:

```txt
<ProjectRoot>/
 ├── aeon_project.json           # Project metadata, entry world, active dimension mode
 ├── Config/                     # Render, physics, and input binding profiles
 ├── Content/                    # Source assets (.glb, .png, .wav, .wgsl, .aeprefab, .aedata, .aeanim* + .aemeta)
 ├── Scripts/                    # Generated Rust WASM workspace (Cargo.toml, src/*.rs) & .rhai gameplay scripts
 ├── Worlds/
 │    └── MainWorld/
 │         ├── world.aeworld     # Light manifest: header, string/asset pools, global entities, cell index
 │         └── cells/
 │              ├── 0_0_0.aechunk
 │              └── -1_0_2.aechunk  # Independent LZ4+CRC32 spatial cells (parallel dirty-only writes)
 ├── Intermediate/               # Platform-keyed cooked cache (<desktop|android>/<asset_hash>.<ext>) & script artifacts
 └── Saved/
      ├── Autosaves/             # Rotating background Edit-mode snapshots (*_autosave_{0..2}.aeworld)
      ├── Logs/                  # Session logs
      └── SaveGames/             # Runtime player slot_<id>.aesave (+ .bak recovery)
```

### Binary Containers (`crates/ae_world`):
* **`.aeworld` / `.aechunk`:** Envelope headers (`AEWLD001`, `AECHK001`), IEEE CRC32 validation, `postcard` component payloads keyed by FNV-1a 64-bit type hashes, and `lz4_flex` per-chunk compression written in parallel via `rayon`.
* **`.aepak` (`AEPAK001`):** Random-access 64 KiB block-compressed archive with `PAK_BLOCK_ALIGNMENT = 16` offsets and `AlignedBuffer` (`Vec<[u8; 16]>`) backing for safe zero-copy `bytemuck::try_cast_slice` uploads.
* **`.aesave` (`AESAV001` v2):** Cell-indexed delta snapshots (`global_delta` + `BTreeMap<SpatialCellCoord, CellDelta>`) supporting $O(\log C)$ chunk streaming application, cross-cell entity relocation (`relocate_entity`), and crash-safe `.tmp -> sync_all -> .bak -> rename` writes.
* **`.aedata` (`AEDAT001`) & `.aemeta` (`AEMET001`) & Cooked Assets (`AECKM001`, `AECKT001`, `AECKA001`):** Structured shared script data assets (`ScriptDataAsset`), persistent asset identities across disk moves (`AssetMeta`), and platform-profiled `CookedMesh` / `CookedTexture` / `CookedAudio` blobs.

---

## 4. Subsystem Breakdown

### 4.1. `ae_ecs`, `ae_animator`, `ae_plugin_api`, `ae_core` & Foundational Modules
* **`ae_ecs`:** Encapsulates the workspace ECS backend (`hecs` isolated inside this single crate), exposing `World`, `Entity`, `EntityBuilder`, `EntityCommandBuffer`, `EcsQuery`, `structural_revision()`, scoped `inspect`/`mutate` closures without borrow-guard leaks, `ComponentRegistry` (`ComponentHandler`, `TypedComponentHandler`), and FNV-1a `component_type_hash`.
* **`ae_animator`:** Engine- and GPU-free unified animation schema and runtime crate shared across 2D and 3D pipelines: `.aeanimctrl`/`.aeanimoverride` compilation with stable `u64` GUID -> dense `u32` indexing, Bowyer-Watson Delaunay 2D blend spaces, hierarchical `SubStateMachine`, `SyncGroup` phase locking, `MontagePlayer`, chronological `sweep_events_and_windows`, exponential float parameter damping, `PoseGraphSample` + `param_scalars` output, `AnimatorSnapshot` serialization/hot-reload reconciliation, and `update_interval` LOD replay.
* **`ae_plugin_api`:** Defines `EntityGuid`, `AssetGuid`, POD gameplay and rendering components (`LodGroup`, `VisualDirty`, `TransformDirty`, `Animator`, `ScriptStack`, `ScriptTag`, `ScriptDataAsset`), `engine_component_registry()`, `Resources`, and `DynamicEventBus::{save_slot, load_slot}`.
* **`ae_core`, `ae_state`, `ae_time`, `ae_diagnostic`, `ae_transform`, `ae_ui`:** `ae_core` holds `DynamicEventBus`, `EngineMode`, `EngineModule`, and `Behavior` traits with zero `winit`/`cgmath`/`glam` dependencies. Pushdown `StateManager` lives in `ae_state`; frame clock & phase-locked `FramePacer` live in `ae_time`; CPU/GPU/VRAM profiler metrics live in `ae_diagnostic`; TRS matrices, `SpatialGrid`, and incremental hierarchy propagation live in `ae_transform`; ECS HUD layout, `pause_menu`, `RuntimeHudOverlay`, and `iris_render_pass` live in `ae_ui` (zero `winit`, zero `ae_renderer`).
* **`ae_input`:** Owns the three-state `InputManager` (`pressed`, `just_pressed`, `just_released`) alongside serializable `ActionMap` / `AxisBinding` (`Config/input.json`).
* **`ae_camera` & `ae_camera_controller`:** `ae_camera` (free of `wgpu`, `ae_core`, `ae_ecs`, `ae_world`) owns `Camera`, `ProjectionMode`, `PerspectiveProjection`, `OrthographicProjection`, `OPENGL_TO_WGPU_MATRIX`, `Frustum`, POD `CameraUniform`, and `ViewportRect`/`Viewport`; `ae_camera_controller` unifies free-fly WASD/QE navigation, orthographic pan/zoom, target focus, and Play-mode orbit/follow tracking.

### 4.2. `ae_scripting`, `ae_scripting_wasm` & `ae_scripting_rhai`
* **`ae_scripting`:** Shared host script ABI (`ExtensionReadRegistry`, `ExtensionCommandQueue`, `ScriptHostContext`, `AnimatorReadCache`), `SymbolInterner`, deterministic `HostScheduler`, `WorkerOutputShard` with `std::thread::scope` Wavefront parallel execution, script state snapshots, and live inspection helpers.
* **`ae_scripting_wasm`:** Dual WebAssembly backend (`WasmiBackend` default for desktop + Android; `WasmtimeBackend` optional JIT behind `backend-wasmtime` with `64 MiB`/`64 KiB` virtual memory limits and trap backtraces) via shared `abi_binder` macros, plus `notify`-driven `LiveScriptCompiler` (`live-compiler`) and `#![no_std]` Rust guest SDK (`sdk/rust/`).
* **`ae_scripting_rhai`:** Sandboxed `rhai` scripting runtime with per-entity `Scope<'static>` isolation, bounded execution quotas, timer callbacks (`after`/`every`), live AST reload, Watch REPL evaluation, and generated `.aeon/aeon_api.rhai` IDE stubs.

### 4.3. `ae_world`, `ae_assets` & `ae_scene`
* **`ae_world`:** VFS providers (`DiskVfsProvider`, `PakMemoryVfsProvider`, `PakFileVfsProvider`, `CompositeVfs`), `CellStreamingPlanner`, `PendingGuidResolver`, `ScriptDataCache`, `AlignedBuffer`, and `CookedMesh`/`CookedTexture`/`CookedAudio`.
* **`ae_assets`:** Headless asset subsystem owning workspace scanning (`scanner`), file operations (`file_ops`), glTF ingestion (`ingestion`), software thumbnails (`thumbnails`), background `rayon` glTF/`FBX2glTF` + `.aeanim` clip import (`pipeline`, `clip_import`), and `.aeworld` asset discovery (`scene_assets`).
* **`ae_scene`:** UI-free scene lifecycle crate unifying world capture & CRC32 dirty-chunk saving (`serialization`), async & VFS `.aeworld` decoding (`loader`), `RuntimeStreamingManager` (`streaming`), LZ4+CRC32 binary prefabs (`prefab`), Edit-mode background auto-save (`autosave`), ECS entity spawning (`spawning`, `asset_spawning`), unified `ComponentRegistry` component mutations (`components`), defaults (`defaults`), authoritative built-in catalog (`builtin_components`), and the `migrate_ae_scene` CLI tool.

### 4.4. `ae_physics`, `ae_audio` & `ae_animation`
* **`ae_physics`:** Wraps Rapier3D with retained collider scale mapping (`entity_to_collider_scale`), kinematic character control (KCC), overlap queries, and collision/trigger events.
* **`ae_audio`:** Spatial 3D audio mixing and one-shot playback via `rodio`, reading directly from `VfsProvider` streams or zero-parse `CookedAudio` buffers.
* **`ae_animation`:** CPU 3D skeletal animation crate owning `.aeanim` clips (`sample_clip_stateless`, `ClipSamplingCursor`), `PoseBuffer`, `InertializationSolver`, continuous `RootMotionDelta` + `MotionWarpSolver`, `RigAvatar` global retargeting, `Pelvis Offset` / `TwoBoneIkSolver` / `FabrikSolver` / `CcdSolver` + look/aim/parent constraints, Verlet `SpringBoneSolver`, `TwistBoneSpec`, active ragdoll `PhysicsPoseBlend`, `PoseDatabase`/`MotionMatcherState` trajectory motion matching, and Kahn topologically compiled `PoseGraphEvaluator`.

### 4.5. `ae_renderer`, `ae_mesh`, `ae_texture`, `ae_pbr`, `ae_post_process`, `ae_gizmos` & `ae_gizmos_render`
* **`ae_mesh`:** GPU-free 3D geometry & glTF 2.0 parser (`Vertex`, `SpriteVertex`, `SkinVertex`, morph targets, primitives, bounds, CPU skinning).
* **`ae_texture`:** CPU pixel/mipmap decoding and VFS/GUID texture loading.
* **`ae_pbr` & `ae_post_process`:** `ae_pbr` hosts PBR material shaders, material palette SSBOs, 4-cascade CSM shadow pipelines, sky, grid, and sprite/indirect variants; `ae_post_process` owns MSAA render targets, bloom, tonemapping, and selection outline masks.
* **`ae_renderer`:** WGPU forward PBR and GPU-driven scene renderer (`GpuSceneBuffer`, persistent `GpuInstanceSlot` allocator, `GpuScatterUploader` sparse compute staging, Hi-Z `MAX` occlusion pyramid + compute frustum/occlusion culling via `GpuCullingSystem`, `DrawIndirect`/`DrawIndexedIndirect` recording, non-blocking readback stats, WGPU `MorphSkinPipeline`, `FloatingOrigin` precision helpers, and `AssetManager`). Operates with zero `winit`, `irisui`, or `gltf` dependencies.
* **`ae_gizmos` & `ae_gizmos_render`:** `ae_gizmos` holds GPU-free `TransformGizmo`, picking math, collider & root-motion wireframe builders (`DebugShapes`), billboard data, and viewport compass; `ae_gizmos_render` owns WGPU overlay pipelines (`GizmoRenderer`, `DebugRenderer`, `BillboardSystem`).

### 4.6. `ae_2d` (Six-Crate Decoupled 2D Subsystem)
Six-crate 2D suite (`ae-2d-core`, `ae-2d-render` with `Mesh2DPipeline`/`Mesh2DBatcher`, `ae-2d-physics` on Rapier2D, `ae-2d-animation`, `ae-2d-skeleton` with 2D IK + 4-bone LBS skinning, and unified facade `ae_2d`) operating under `ActiveDimensionMode::Mode2D`, isolating 2D scenes and memory from 3D PBR/Rapier3D paths.

### 4.7. Iris UI Framework (`crates/irisui/*`), `ae_editor` & `ae_editor_ui`
`irisui` is a GPU-accelerated retained-mode UI framework inside `crates/irisui/` with zero engine dependencies, powering both desktop tooling (`ae_editor_app`, `ae_launcher`, `ae_mcp`) and in-game HUD overlays (`ae_ui::iris_render_pass`):

| Crate | Scope |
| :--- | :--- |
| `irisui-core` | Arena node graph, geometry primitives, `RetainedTreeState`, layered hit-testing, and styling/theme structs |
| `irisui-layout` | `taffy`-backed flexbox/grid layout engine adapter and subtree boundary caching |
| `irisui-text` | GPU typography, font shaping, cursor hit-testing, and glyph caching via `glyphon` / `cosmic-text` |
| `irisui-wgpu` | GPU SDF pipeline (rounded quads, shadows, nested scissor stack, dynamic `TextureArrayAtlas` layers) |
| `irisui-widgets` | Pure declarative `UiScope` widgets, `PanZoomViewport`/`TimeRuler`, virtual lists/trees/tables/grids, dialogs, and optional OS clipboard (`clipboard-os`) |
| `irisui-dock` | Binary split-tree docking, autonomous splitters, and floating windows |
| `irisui-winit` | Window adapter, `WindowDragHost`, and 8-directional `FramelessWindowHost` |
| `irisui-workbench` | `WorkbenchHost<A>`, `ActionBus`, `ScopedPanelRegistry`, chrome, and $O(M)$ `DualLayoutEliminator` |
| `irisui` | Umbrella facade crate re-exporting all Iris UI subsystems |

* **`ae_editor` & `ae_editor_ui`:** `ae_editor` (free of `wgpu`, `winit`, and `ae_renderer`) owns raycast/ground picking, entity selection, snapping, and Undo/Redo command stacks; `ae_editor_ui` binds purely declarative `UiScope` views (`Inspector`, `Hierarchy`, `Assets`, `Console`, `Stats`, `Animator`, `Timeline`, `UI Designer`, `Material Editor`, `Preferences`) to `WorkbenchHost<EditorPanelApp>` with zero imperative production `let` bindings and zero direct ECS mutations (`ActionBus<EngineUiAction>`).

### 4.8. `ae_app`, `ae_mcp`, `ae_export`, `ae_launcher`, `ae_runtime`, `ae_runtime_android` & `ae_editor_app`
* **`ae_app`:** Headless runtime facade owning `AeApp`, `CoreWorld`, `RenderHost`, `SimulationHost`, `scripting_host`, and `AnimatorPipeline` (6-stage deterministic flow: Step-1 script command ingest -> Step-2 controller evaluation -> Step-3 `rayon` isolated pose/IK/2D skinning merged in `Entity::to_bits()` order -> Step-4 `fixed_dt` root motion physics -> Step-5 `alpha`-interpolated/budgeted IK -> Step-6 ordered script hooks & reactive command flush).
* **`ae_mcp`:** Local HTTP/stdio inspection server (`ae_mcp_server`) and visual cursor overlay attached optionally via `ae_editor_app --inspect <HOST:PORT>` (`feature = "mcp"`).
* **`ae_export`:** Dependency scanner, parallel asset cooker, `Scripts/` WASM/Rhai + `.aedata` bundler, `16`-byte aligned `.aepak` packer, and standalone desktop/Android export orchestrator (`ae_export_cli`).
* **`ae_launcher`:** Project Hub creating/managing project workspaces and launching `ae_editor_app`.
* **`ae_runtime` & `ae_runtime_android`:** Standalone desktop player (`--pak`, `--world`, `--save-dir`) and Android `cdylib` (`backend-wasmi` + `rhai`) runtime layered on `ae_app` and `ae_ui`.
* **`ae_editor_app`:** Desktop Studio IDE executable composing `EditorSession`, `EditorScriptingHost` (`LiveScriptCompiler` + live `.rhai` reload), host action dispatchers (`actions/`), input arbitration (`events/`), and Edit-mode autosave.

---

## 5. Execution Lifecycle (The Frame Highway)

```mermaid
sequenceDiagram
    autonumber
    actor OS as Operating System / Winit
    participant Host as ae_editor_app / ae_runtime
    participant UI as irisui (WorkbenchHost & ae_ui HUD)
    participant Stream as RuntimeStreamingManager (ae_scene + ae_world)
    participant Anim as AnimatorPipeline & ScriptManager (ae_app)
    participant Sim as Physics (Rapier3D or Rapier2D)
    participant Render as ae_renderer / ae-2d-render
    participant GPU as WGPU Surface

    OS->>Host: WindowEvent & DeviceEvent
    opt Editor Host (ae_editor_app)
        Host->>UI: Frameless Drag, Resize, Focus & UiEvent Dispatch
        UI-->>Host: EngineUiAction Queue & Consumption State
    end

    loop Fixed Timestep Accumulator
        Host->>Sim: SimulationHost::step_fixed_physics(fixed_dt)
        Sim->>Anim: RootMotion Consumption & Pre/Post Transform Snapshots
    end

    opt Play Mode
        Host->>Stream: Check Camera Cell & Boundary Migrations
        Stream->>Anim: Load Dirty/Save-Indexed Chunks & Unload Distant Cells
        Host->>Anim: SimulationHost::step_play_frame (Scripting Wavefront, Animator Step 1-6, Audio)
        Host->>Stream: Process SaveGameRequest / LoadGameRequest (.aesave)
    end

    opt Edit Mode Periodic Timer (ae_editor_app)
        Host->>Stream: Async CRC32-Filtered Snapshot -> Saved/Autosaves/
    end

    opt Editor Host (ae_editor_app)
        Host->>UI: DualLayoutEliminator::rebuild_dirty_panels()
    end

    Host->>Render: RenderHost::prepare_scene + prepare_2d_overlay (GpuSceneBuffer & Hi-Z Culling)
    Render->>GPU: 3D (DrawIndirect CSM/Forward/PBR -> Gizmos) or 2D Sprite/Mesh2D Pass
    opt Editor UI (ae_editor_app) or Runtime HUD (ae_runtime)
        Host->>GPU: ae_ui::iris_render_pass (Iris UI SDF & Text Pass) + Optional MCP Overlay
    end
    Host->>GPU: Present Swapchain
```

---

## 6. Workspace Lint & Build Policies

* **Memory Safety:** `unsafe_code = "forbid"` is set via `[workspace.lints.rust]` and inherited by 53 of the 54 workspace crates via `[lints] workspace = true`. The lone workspace exemption is `ae_runtime_android` (`[lints.rust] unsafe_code = "allow"` solely for `#[unsafe(no_mangle)] android_main`; zero `unsafe` blocks), while `wasm32` guest FFI/allocator `unsafe` code is confined to the standalone `sdk/rust/aeon_wasm_sdk` crate.
* **Static Analysis & Formatting:** `[workspace.lints.clippy]` denies `allow_attributes`, `clone_on_ref_ptr`, `disallowed_types`, `mem_forget`, `todo`, `unimplemented`, `dbg_macro`, `print_stdout`, `print_stderr`, `clone_on_copy`, `redundant_clone`, and warns on `disallowed_methods` (`clippy.toml`). Workspace formatting and lint cleanliness are checked with `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
* **Feature-Gate & Test Verification:** Full suite runs via `cargo test --workspace`; modular decoupling is verified via `cargo check -p ae_app --no-default-features` and `cargo check -p ae_app --no-default-features --features gameplay` (plus `--features script-wasmtime` / `--features 2d`).
