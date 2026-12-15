# Aeon Engine Architecture

Aeon Engine is a modular, data-driven 2D and 3D game engine and desktop editor written in Rust (`edition = "2024"`). Its codebase is organized into **54 workspace crates** under `crates/` plus **2 standalone `#![no_std]` WebAssembly guest SDK crates** under `sdk/rust/`.

---

## 1. Core Architectural Pillars

1. **Strict Memory Safety (`53 / 54` `#![forbid(unsafe_code)]`):**  
   Workspace lints forbid `unsafe` code, lint suppression attributes, debug macros, and hidden global state across core engine, physics, rendering, editor, and UI crates. Only two isolated ABI boundaries permit `unsafe`:
   - `ae_runtime_android`: overrides `unsafe_code = "allow"` solely for the required `#[unsafe(no_mangle)] android_main` native loader entrypoint (zero `unsafe` blocks in source).
   - `sdk/rust/aeon_wasm_sdk`: `#![no_std]` `wasm32` guest SDK outside workspace members, confining linear-memory allocation and `extern "C"` host ABI FFI imports to guest scripts.

2. **Strict Unidirectional Dependencies & Backend Isolation:**  
   Foundation crates (`ae_ecs`, `ae_plugin_api`, `ae_core`, `ae_time`, `ae_world`, `ae_animator`) never depend on rendering, audio, editor, or application hosts. External ECS storage (`hecs`) is encapsulated behind `crates/ae_ecs`, and simulation hosts execute headlessly through `ae_app` without `winit` or editor dependencies.

3. **Autonomous UI Library Separation (`irisui` vs. Engine):**  
   `crates/irisui/*` forms an independent retained-mode GPU UI framework (`crates.io`-ready) with zero dependencies on any `ae_*` crate. Runtime HUDs (`ae_ui`) and the studio editor (`ae_editor_ui`) consume `irisui` strictly through its declarative `UiScope` and `WorkbenchHost` APIs.

4. **Isolated 2D & 3D Pipelines + Sandboxed Scripting:**  
   2D projects execute under `ActiveDimensionMode::Mode2D` (`crates/ae_2d/*`) with zero 3D PBR/physics allocations. Gameplay extensibility runs inside sandboxed WebAssembly (`wasmi` / `wasmtime`) and `rhai` runtimes (`ae_scripting*`) using versioned C-ABI contracts and type-safe `ExtensionReadRegistry` / `ExtensionCommandQueue` channels rather than string heuristics.

---

## 2. Layered Dependency Architecture

Solid arrows represent standard layer dependencies; dashed arrows indicate optional Cargo feature-gated subsystems orchestrated by `ae_app` (`default = ["gameplay", "2d"]`).

```mermaid
flowchart TB
    Hosts["<b>Desktop Studio & Standalone Players</b><br/>ae_editor_app • ae_runtime • ae_runtime_android • ae_launcher"]
    Editor["<b>Editor Tooling</b><br/>ae_editor • ae_editor_ui • ae_export • ae_mcp"]
    App["<b>Headless Runtime Host</b><br/>ae_app (Schedules, PluginRegistry, RenderHost, SimulationHost, AnimatorPipeline)"]

    Scene["<b>Scene & Asset Pipeline</b><br/>ae_scene • ae_assets"]
    Scripting["<b>Sandboxed Scripting</b><br/>ae_scripting • ae_scripting_wasm • ae_scripting_rhai<br/><i>(+ standalone sdk/rust/aeon_wasm_sdk)</i>"]

    Pipelines3D["<b>3D Engine & Rendering</b><br/>ae_renderer • ae_pbr • ae_post_process • ae_mesh • ae_texture<br/>ae_physics • ae_audio • ae_animation • ae_camera_controller<br/>ae_gizmos • ae_gizmos_render"]
    Pipelines2D["<b>2D Engine Stack (crates/ae_2d)</b><br/>ae_2d • ae-2d-core • ae-2d-render<br/>ae-2d-physics • ae-2d-animation • ae-2d-skeleton"]

    IrisUI["<b>Iris UI Framework (crates/irisui)</b><br/>irisui • workbench • winit • dock • widgets • wgpu • text • layout • core"]
    InGameUI["<b>Runtime UI Bridge</b><br/>ae_ui"]

    Foundation["<b>Foundation & Schemas</b><br/>ae_ecs • ae_plugin_api • ae_core • ae_world • ae_animator<br/>ae_transform • ae_camera • ae_light • ae_input • ae_time • ae_state • ae_diagnostic • ae_uidesign"]

    Hosts --> App
    Hosts --> Editor
    Hosts --> InGameUI
    Editor --> IrisUI
    Editor --> Scene
    Editor --> Pipelines3D

    App -. "scene / ui / features" .-> Scene
    App -. "scripting" .-> Scripting
    App -. "3D subsystems" .-> Pipelines3D
    App -. "2d" .-> Pipelines2D
    App --> InGameUI

    InGameUI --> IrisUI
    Scene --> Pipelines3D
    Scene --> Pipelines2D
    Scripting --> Foundation
    Pipelines3D --> Foundation
    Pipelines2D --> Foundation
    InGameUI --> Foundation
```

---

## 3. Workspace Crates by Domain

### 3.1. Foundation, Math & Schemas

| Crate | Responsibility |
| :--- | :--- |
| `ae_ecs` | Isolates the `hecs` ECS backend behind safe `World`, `Entity`, `EcsQuery`, `structural_revision()`, scoped `inspect`/`mutate` closures, `EntityCommandBuffer`, and `ComponentRegistry`. |
| `ae_plugin_api` | Defines shared POD components (`Position`, `RigidBody2D`, `Collider2D`, `Joint2D`, `Animator`, `ScriptStack`), GUIDs (`EntityGuid`, `AssetGuid`), component type hashes, and `Resources`. |
| `ae_core` | Holds `DynamicEventBus`, `EngineMode`, `EngineModule`, and core behavior traits without windowing or math crate dependencies. |
| `ae_transform` | Centralizes TRS matrix math, `cgmath`/`glam` interop, `TransformDirty`-filtered hierarchy propagation, keep-world reparenting, and `SpatialGrid`. |
| `ae_camera` / `ae_light` | GPU-free camera projections/frustums (`ae_camera`) and lighting components, 4-cascade CSM math, procedural sky/fog parameters, and uniforms (`ae_light`). |
| `ae_input` / `ae_time` | Three-state keyboard/mouse `InputManager` + JSON `ActionMap` (`ae_input`), fixed-timestep accumulator and `FramePacer` (`ae_time`). |
| `ae_state` / `ae_diagnostic` | Pushdown `StateManager` (`ae_state`) and lock-free frame pacing, CPU breakdown, draw-call, and VRAM metrics (`ae_diagnostic`). |
| `ae_world` / `ae_uidesign` | Virtual file system (`VfsProvider`), `.aeworld`/`.aechunk`/`.aepak`/`.aesave`/`.aedata`/`.aemeta` codecs, cooked asset formats (`ae_world`), and UI design data schema (`ae_uidesign`). |

### 3.2. 3D Pipeline, Physics, Audio & Animation

| Crate | Responsibility |
| :--- | :--- |
| `ae_renderer` | WGPU GPU-driven PBR renderer: persistent `GpuSceneBuffer` slots, sparse compute scatter uploads, Hi-Z `MAX` occlusion pyramid + compute frustum/occlusion culling, `DrawIndirect` recording, and GPU morph/skinning. |
| `ae_pbr` / `ae_post_process` | PBR material shaders, material palette SSBOs, 4-cascade shadow passes, sky, and grid (`ae_pbr`); MSAA targets, bloom, tonemapping, and selection outlines (`ae_post_process`). |
| `ae_mesh` / `ae_texture` | GPU-free mesh primitives, vertex formats, bounds, CPU skinning, and glTF 2.0 geometry parsing (`ae_mesh`); pixel/mipmap decoding and VFS texture loading (`ae_texture`). |
| `ae_physics` | Rapier3D integration with retained collider scale caching, kinematic character controller (KCC), spatial queries, and collision/trigger events. |
| `ae_audio` | Spatial 3D mixing and one-shot playback via `rodio` over VFS streams or pre-cooked `CookedAudio`. |
| `ae_animator` / `ae_animation` | Shared 2D/3D finite-state machine, Delaunay 2D blend spaces, montages, and sync groups (`ae_animator`); 3D pose evaluation, retargeting, IK (`TwoBone`/`FABRIK`/`CCD`), spring bones, motion matching, and topological `PoseGraph` (`ae_animation`). |
| `ae_camera_controller` | Free-fly navigation, orthographic pan/zoom, target focus, and Play-mode orbit/follow tracking. |
| `ae_gizmos` / `ae_gizmos_render` | CPU transform gizmos, wireframe builders, and viewport compass (`ae_gizmos`); WGPU overlay renderers for gizmos, collider wireframes, 2D physics debuggers, and editor billboards (`ae_gizmos_render`). |

### 3.3. 2D Engine Subsystem (`crates/ae_2d/`)

All 2D crates operate exclusively under `ActiveDimensionMode::Mode2D` so 2D projects incur zero 3D render/physics overhead.

| Crate | Responsibility |
| :--- | :--- |
| `ae-2d-core` | 2D camera projection, sorting layers/orders, and sprite/tilemap data components. |
| `ae-2d-render` | Hardware-instanced 2D sprite batching plus indexed triangle `Mesh2DPipeline` / `Mesh2DBatcher`. |
| `ae-2d-physics` | Deterministic Rapier2D simulation (`enhanced-determinism` + `libm`): `Physics2DSettings`, `PhysicsMaterial2DAsset`, 32x32 broad-phase layer matrix, 9 `Joint2D` types, deterministic 60-bit dynamic joint slots, KCC (rotating platforms, corner correction), `PlatformOneWay` / `AreaForce` / `PointGravity` / `Buoyancy` effectors, chunked `1/256` fixed-point `CompositeGrid`, VHACD concave decomposition, unbounded sorted spatial queries, and full `PhysicsWorldSnapshot2D` rollback/trajectory state. |
| `ae-2d-animation` | Sprite frame clips, property curves, and chronological animation events. |
| `ae-2d-skeleton` | Planar `Skeleton2D` hierarchy, layered override/additive pose blending, `TwoBoneIk2D`, `FabrikChain2D`, and 4-bone linear blend skinning. |
| `ae_2d` | Unified 2D facade integrating 2D rendering, physics, and skeletal overlay collection. |

### 3.4. Sandboxed Scripting & Guest SDK (`ae_scripting*` + `sdk/rust/`)

Scripting subsystems communicate strictly through generic `ExtensionReadRegistry`, `ExtensionCommandQueue`, and deterministic `WorkerOutputShard` channels:

| Component | Responsibility |
| :--- | :--- |
| `ae_scripting` | `ScriptManager`, `SymbolInterner`, `HostScheduler`, `std::thread::scope` Wavefront parallel execution ordered deterministically by `(execution_order, entity_bits, stack_index)`, and sorted-`Vec` zero-steady-state `Physics2DReadCache` / lane-isolated `Physics2DWriteShadow`. |
| `ae_scripting_wasm` | Dual WebAssembly host (`WasmiBackend` default for desktop + Android; optional `WasmtimeBackend` JIT with memory guards & trap backtraces), shared ABI binders (`WasmJointAttachDescV1`, `snprintf`-style 4-shape overlaps, `ContactPhase`/`JointBroken2D` callbacks), and `notify`-driven background Rust `LiveScriptCompiler`. |
| `ae_scripting_rhai` | Sandboxed `rhai` VM with per-entity `Scope<'static>` isolation, execution quotas, `after`/`every` closures, strict `opts_map` validation, capped overlap telemetry, Watch REPL evaluation, and generated IDE `.aeon/aeon_api.rhai` stubs. |
| `sdk/rust/aeon_wasm_sdk` & `_macros` | Standalone `#![no_std]` guest SDK and `#[aeon_sequence]` proc-macro crate giving user `wasm32` scripts ergonomic wrappers with full C-ABI parity. |

### 3.5. Assets, Scene & Iris UI Framework

| Crate / Group | Responsibility |
| :--- | :--- |
| `ae_assets` | Headless project asset scanning, file operations, software thumbnails, rgba sprite outline extraction, and background `rayon` glTF / `FBX2glTF` / animation import pipelines. |
| `ae_scene` | World capture & CRC32 chunk saving, async VFS decoding, `RuntimeStreamingManager`, `.aeprefab` prefabs, Edit-mode background autosave, entity spawning, and the `migrate_ae_scene` CLI. |
| `ae_ui` | Bridges ECS UI components, in-game HUD state, pause menu, and `RuntimeHudOverlay` onto `irisui`'s WGPU pass without touching `ae_editor*` or `winit`. |
| `crates/irisui/*` (9 crates) | Standalone UI framework (`irisui-core`, `irisui-layout` via `taffy`, `irisui-text` via `glyphon`/`cosmic-text`, `irisui-wgpu` SDF renderer + dynamic atlas, `irisui-widgets` declarative `UiScope`, `irisui-dock`, `irisui-winit` frameless window host, `irisui-workbench` `WorkbenchHost<A>` + partial panel invalidation, and `irisui` facade). |

### 3.6. Applications, Editor & Tooling

| Crate | Responsibility |
| :--- | :--- |
| `ae_app` | Composable application runner (`AeApp`, `PluginRegistry`), `CoreWorld`, `RenderHost`, `SimulationHost`, `Physics2DRuntimeState`, and deterministic `AnimatorPipeline` orchestration. |
| `ae_editor` / `ae_editor_ui` | Pure-logic picking, selection, gizmo snapping, 2D handle editing, and Undo/Redo (`ae_editor`); declarative `UiScope` panels (`Inspector`, `Hierarchy`, `Assets`, `Console`, `Stats`, `Animator`, `Timeline`, `UI Designer`, `Material Editor`, `Preferences`) dispatching typed `EngineUiAction` events (`ae_editor_ui`). |
| `ae_editor_app` | Desktop Studio executable owning `EditorSession`, input arbitration, `LiveScriptCompiler` host polling, and action execution. |
| `ae_runtime` / `ae_runtime_android` | Standalone desktop player (`--pak`, `--world`, `--save-dir`) and Android `GameActivity` `cdylib` entrypoint (`Wasmi` + `Rhai`). |
| `ae_launcher` / `ae_export` / `ae_mcp` | Project creation hub (`ae_launcher`), asset cooker + `.aepak` bundler + standalone exporter (`ae_export`), and live `--inspect` automation server + stdio CLI `ae_mcp_server` (`ae_mcp`). |

---

## 4. Project Workspace & Binary Formats

Projects opened by `ae_launcher` or `--project` share a uniform workspace layout managed by `ae_world::ProjectWorkspaceLayout`:

```txt
<ProjectRoot>/
 ├── aeon_project.json           # Project metadata, entry world, active dimension mode
 ├── Config/                     # Render, physics, and input binding profiles
 ├── Content/                    # Source assets (.glb, .png, .wav, .wgsl, .aeprefab, .aedata, .aeanim* + .aemeta)
 ├── Scripts/                    # Generated Rust WASM workspace (Cargo.toml, src/*.rs) & .rhai scripts
 ├── Worlds/
 │    └── MainWorld/
 │         ├── world.aeworld     # Manifest: header, string/asset pools, global entities, cell index
 │         └── cells/
 │              ├── 0_0_0.aechunk
 │              └── -1_0_2.aechunk  # Parallel LZ4 + CRC32 spatial cells (dirty-only writes)
 ├── Intermediate/               # Platform-keyed cooked cache (<desktop|android>/<hash>.<ext>) & build outputs
 └── Saved/
      ├── Autosaves/             # Rotating Edit-mode snapshots (*_autosave_{0..2}.aeworld)
      ├── Logs/                  # Session logs
      └── SaveGames/             # Player save slots (slot_<id>.aesave + .bak backup)
```

* **Worlds & Chunks (`.aeworld` / `.aechunk`):** Magic headers (`AEWLD001`, `AECHK001`), IEEE CRC32 integrity verification, FNV-1a type-hashed `postcard` component payloads, and per-chunk `lz4_flex` compression written in parallel.
* **Packaged Archives (`.aepak`):** `AEPAK001` 64 KiB block-compressed random-access archives with 16-byte block alignment (`AlignedBuffer`) for zero-copy slice casting.
* **Delta Save Games (`.aesave` v2):** Cell-indexed snapshots (`global_delta` + `BTreeMap<SpatialCellCoord, CellDelta>`) supporting $O(\log C)$ streamed updates and crash-safe `.tmp -> sync_all -> .bak -> rename` swaps.
* **Shared Data & Cooked Assets (`.aedata`, `.aemeta`, `AECK*001`):** Type-checked structured script data (`AEDAT001`), persistent move-safe asset GUIDs (`AEMET001`), and pre-processed `CookedMesh` / `CookedTexture` / `CookedAudio` blobs.

---

## 5. Frame Execution Lifecycle

```mermaid
sequenceDiagram
    autonumber
    actor OS as OS / Winit
    participant Host as ae_editor_app / ae_runtime
    participant UI as irisui & ae_ui
    participant Stream as RuntimeStreamingManager
    participant Sim as SimulationHost (Physics + Scripting + Animator)
    participant Render as ae_renderer / ae-2d-render
    participant GPU as WGPU Surface

    OS->>Host: Window & Device Input Events
    opt Studio Editor
        Host->>UI: Frameless Window Handling & UiEvent Dispatch
        UI-->>Host: Queued EngineUiAction Intents
    end

    loop Fixed Timestep Accumulator (Capped by max_steps_per_frame)
        Host->>Sim: Fixed Physics Step (Rapier3D or Rapier2D) + Stay/Collision Events
        Sim->>Sim: Wavefront Scripting (FixedUpdate + Contact Callbacks) & Command Flush
    end

    opt Play Mode
        Host->>Stream: Stream Dirty/Save-Indexed World Chunks
        Host->>Sim: Variable Frame Step (Update/LateUpdate Scripts, Animator Pose/IK, Audio)
        Host->>Stream: Handle Save/Load Requests (.aesave)
    end

    opt Studio Editor (Edit Mode)
        Host->>Stream: Background CRC32 Snapshot -> Saved/Autosaves/
        Host->>UI: Partial Panel Layout Rebuild
    end

    Host->>Render: Prepare Scene (GpuSceneBuffer + Hi-Z Culling) or 2D Sprite/Mesh Batches
    Render->>GPU: Record Primary Geometry / Shadows / Gizmos Pass
    Host->>GPU: Record Runtime HUD or Editor Workbench UI Pass
    Host->>GPU: Present Frame
```

---

## 6. Build Verification & Lint Gates

* **Formatting & Static Analysis:** Workspace lints (`[workspace.lints.clippy]`) deny `allow_attributes`, debug leftovers (`todo`, `dbg_macro`, `print_stdout`), redundant/ref-counted clones, and disallowed mutation methods (`clippy.toml`). Verified via `cargo fmt --check` and `cargo clippy --workspace --all-targets`.
* **Headless Feature-Gate Matrix:** Modular decoupling is validated by compiling `ae_app` with `--no-default-features`, `--no-default-features --features gameplay`, `--features script-wasmtime`, and `--features 2d`.
* **Test Suites:** Core workspace tests run via `cargo test --workspace`; dual-VM WebAssembly parity is verified via `cargo test -p ae_scripting_wasm --all-features`; guest SDK `wasm32` compilation is verified via `cargo check --manifest-path sdk/rust/aeon_wasm_sdk/Cargo.toml --target wasm32-unknown-unknown`.
