# Aeon Engine Architecture

Aeon Engine is a modular, data-driven 2D and 3D game engine and desktop editor written in Rust (`edition = "2024"`). Its codebase is organized into **59 workspace crates** under `crates/` plus **2 standalone `#![no_std]` WebAssembly guest SDK crates** under `sdk/rust/`.

---

## 1. Core Architectural Pillars

1. **Memory Safety & Workspace Lint Enforcement (`57 / 59` `unsafe_code = "forbid"`):**  
   Root `[workspace.lints]` forbids `unsafe` code, lint suppression attributes (`allow_attributes`), debug leftovers (`todo`, `unimplemented`, `dbg_macro`, `print_stdout`), redundant/ref-counted clones, and disallowed mutation methods (`clippy.toml`). Only two explicit boundaries relax this lint:
   - `ae_runtime_android`: sets `unsafe_code = "allow"` solely for the native `#[unsafe(no_mangle)] android_main` entrypoint (zero `unsafe` blocks in source).
   - `ae_launcher`: configures `[lints.clippy]` locally while containing zero `unsafe` code.
   - `sdk/rust/aeon_wasm_sdk`: `#![no_std]` `wasm32` guest SDK outside workspace members, confining linear-memory allocation and `extern "C"` host ABI imports to guest scripts (`aeon_wasm_sdk_macros` remains `unsafe_code = "forbid"`).

2. **Unidirectional Dependencies & ECS Backend Isolation:**  
   Foundation crates (`ae_ecs`, `ae_plugin_api`, `ae_core`, `ae_time`, `ae_world`, `ae_animator`) never depend on rendering, audio, editor, or application hosts. External ECS storage (`hecs`) is isolated behind `crates/ae_ecs`, and simulation hosts execute headlessly through `ae_app` without windowing (`winit`) or editor dependencies.

3. **Dual UI Stack Separation (`irisui` vs. `crates/ae_ui/*`):**  
   - **Desktop & Editor UI (`crates/irisui/*`, 9 crates):** An independent retained-mode GPU UI framework (`crates.io`-ready) with zero dependencies on any `ae_*` crate. `ae_editor_ui` and `ae_launcher` consume `irisui` strictly through its declarative `UiScope` and `WorkbenchHost` APIs.
   - **Runtime In-Game UI (`crates/ae_ui/*`, 6 crates):** An acyclic headless ECS UI DAG (`ae-ui-core` -> `ae-ui-reactive` -> `ae-ui-flow` -> `ae-ui-widgets`, plus headless verification harness `ae-ui-test`) unified under the `ae_ui` facade and GPU pass crate.

4. **Isolated 2D / 3D Pipelines & Sandboxed Scripting:**  
   Projects launched under `ActiveDimensionMode::Mode2D` execute through `crates/ae_2d/*`, omitting 3D PBR/shadow VRAM targets (`Option<Render3DState>`) and 3D `PhysicsWorld` / `SpatialGrid` allocations. Gameplay extensibility runs inside sandboxed WebAssembly (`wasmi` / `wasmtime`) and `rhai` runtimes (`ae_scripting*`) using versioned C-ABI contracts and generic `ExtensionReadRegistry` / `ExtensionCommandQueue` channels rather than string-matching heuristics.

---

## 2. Layered Dependency Architecture

Solid arrows represent direct layer dependencies; dashed arrows indicate optional Cargo feature-gated subsystems orchestrated by `ae_app` (`default = ["gameplay", "2d"]`).

```mermaid
flowchart TB
    Hosts["<b>Desktop Studio & Standalone Players</b><br/>ae_editor_app • ae_runtime • ae_runtime_android • ae_launcher"]
    Editor["<b>Editor Tooling</b><br/>ae_editor • ae_editor_ui • ae_export • ae_mcp"]
    App["<b>Headless Runtime Host</b><br/>ae_app (Schedules, PluginRegistry, RenderHost, SimulationHost, AnimatorPipeline)"]

    Scene["<b>Scene & Asset Pipeline</b><br/>ae_scene • ae_assets"]
    Scripting["<b>Sandboxed Scripting</b><br/>ae_scripting • ae_scripting_wasm • ae_scripting_rhai<br/><i>(+ standalone sdk/rust/aeon_wasm_sdk)</i>"]

    Pipelines3D["<b>3D Engine & Rendering</b><br/>ae_renderer (Option&lt;Render3DState&gt;) • ae_pbr • ae_post_process<br/>ae_mesh • ae_texture • ae_physics • ae_audio • ae_animation<br/>ae_camera_controller • ae_gizmos • ae_gizmos_render"]
    Pipelines2D["<b>2D Engine Stack (crates/ae_2d)</b><br/>ae_2d • ae-2d-core • ae-2d-render<br/>ae-2d-physics • ae-2d-animation • ae-2d-skeleton"]

    RuntimeUI["<b>Runtime In-Game UI Stack (crates/ae_ui)</b><br/>ae_ui (facade + pass) • ae-ui-widgets • ae-ui-flow<br/>ae-ui-reactive • ae-ui-core <i>(+ ae-ui-test)</i>"]
    IrisUI["<b>Iris UI Framework (crates/irisui)</b><br/>irisui • workbench • winit • dock • widgets • wgpu • text • layout • core"]

    Foundation["<b>Foundation & Schemas</b><br/>ae_ecs • ae_plugin_api • ae_core • ae_world • ae_animator<br/>ae_transform • ae_camera • ae_light • ae_input • ae_time • ae_state • ae_diagnostic • ae_uidesign"]

    Hosts --> App
    Hosts --> Editor
    Hosts --> RuntimeUI
    Editor --> IrisUI
    Editor --> Scene
    Editor --> Pipelines3D

    App -. "scene / ui / features" .-> Scene
    App -. "scripting" .-> Scripting
    App -. "3D subsystems" .-> Pipelines3D
    App -. "2d" .-> Pipelines2D
    App -. "ui" .-> RuntimeUI

    RuntimeUI --> IrisUI
    Scene --> Pipelines3D
    Scene --> Pipelines2D
    Scripting --> Foundation
    Pipelines3D --> Foundation
    Pipelines2D --> Foundation
    RuntimeUI --> Foundation
```

---

## 3. Workspace Crates by Domain

### 3.1. Foundation, Math & Schemas

| Crate | Responsibility |
| :--- | :--- |
| `ae_ecs` | Isolates the `hecs` ECS backend behind safe `World`, `Entity`, `EcsQuery`, `structural_revision()`, scoped `inspect`/`mutate` closures, `EntityCommandBuffer`, and `ComponentRegistry`. |
| `ae_plugin_api` | Defines shared POD components (`Position`, `RigidBody2D`, `Collider2D`, `Joint2D`, `Animator`, `ScriptStack`, UI components), GUIDs (`EntityGuid`, `AssetGuid`), component type hashes, and `Resources`. |
| `ae_core` | Holds `DynamicEventBus`, `EngineMode`, `EngineModule`, and core behavior traits without windowing or math crate dependencies. |
| `ae_transform` | Centralizes TRS matrix math, `cgmath`/`glam` interop, `TransformDirty`-filtered hierarchy propagation, keep-world reparenting, and `SpatialGrid`. |
| `ae_camera` / `ae_light` | GPU-free camera projections/frustums (`ae_camera`) and lighting components, 4-cascade CSM math, procedural sky/fog parameters, and uniforms (`ae_light`). |
| `ae_input` / `ae_time` | Three-state keyboard/mouse `InputManager`, automatic device detection + cursor visibility policy, JSON `ActionMap` (`ae_input`), fixed-timestep accumulator, and `FramePacer` (`ae_time`). |
| `ae_state` / `ae_diagnostic` | Pushdown `StateManager` (`ae_state`) and lock-free frame pacing, CPU breakdown, draw-call, and VRAM metrics (`ae_diagnostic`). |
| `ae_world` / `ae_uidesign` | Virtual file system (`VfsProvider`), `.aeworld`/`.aechunk`/`.aepak`/`.aesave`/`.aedata`/`.aemeta` codecs, cooked asset formats (`ae_world`), and 2D UI designer canvas schema (`ae_uidesign`). |

### 3.2. 3D Pipeline, Physics, Audio & Animation

| Crate | Responsibility |
| :--- | :--- |
| `ae_renderer` | WGPU renderer hosting optional 3D PBR targets (`Render3DState`): persistent `GpuSceneBuffer` slots, sparse compute scatter uploads, Hi-Z `MAX` occlusion pyramid + compute culling, `DrawIndirect` recording, and GPU morph/skinning. |
| `ae_pbr` / `ae_post_process` | PBR material shaders, material palette SSBOs, 4-cascade shadow passes, sky, and grid (`ae_pbr`); MSAA targets, bloom, tonemapping, and selection outlines (`ae_post_process`). |
| `ae_mesh` / `ae_texture` | GPU-free mesh primitives, vertex formats, bounds, CPU skinning, and glTF 2.0 geometry parsing (`ae_mesh`); pixel/mipmap decoding and VFS texture loading (`ae_texture`). |
| `ae_physics` | Rapier3D integration with retained collider scale caching, kinematic character controller (KCC), spatial queries, and collision/trigger events (omitted from `SimulationHost` in 2D mode). |
| `ae_audio` | Spatial 3D mixing and one-shot playback via `rodio` over VFS streams or pre-cooked `CookedAudio`. |
| `ae_animator` / `ae_animation` | Shared 2D/3D finite-state machine, Delaunay 2D blend spaces, montages, and sync groups (`ae_animator`); 3D pose evaluation, retargeting, IK (`TwoBone`/`FABRIK`/`CCD`), spring bones, motion matching, and topological `PoseGraph` (`ae_animation`). |
| `ae_camera_controller` | Free-fly navigation, orthographic pan/zoom, target focus, and Play-mode orbit/follow tracking. |
| `ae_gizmos` / `ae_gizmos_render` | Pure `Vec2` 2D and 3D CPU transform gizmos, wireframe builders, and viewport compass (`ae_gizmos`); WGPU MSAA overlay renderers for gizmos, collider wireframes, 2D physics debuggers, and editor billboards (`ae_gizmos_render`). |

### 3.3. 2D Engine Subsystem (`crates/ae_2d/`)

All 2D crates operate cleanly under `ActiveDimensionMode::Mode2D` so 2D projects incur zero 3D PBR/physics overhead:

| Crate | Responsibility |
| :--- | :--- |
| `ae-2d-core` | 2D camera projection, `SpriteSortKey` sorting layers/orders, and sprite/tilemap data components. |
| `ae-2d-render` | Hardware-instanced 2D sprite batching plus indexed triangle `Mesh2DPipeline` / `Mesh2DBatcher`. |
| `ae-2d-physics` | Deterministic Rapier2D simulation (`enhanced-determinism` + `libm`): `Physics2DSettings`, `PhysicsMaterial2DAsset`, 32x32 broad-phase layer matrix, 9 `Joint2D` types, deterministic 60-bit dynamic joint slots, KCC, `PlatformOneWay` / `AreaForce` / `PointGravity` / `Buoyancy` effectors, chunked `1/256` fixed-point `CompositeGrid`, VHACD decomposition, sorted spatial queries, and `PhysicsWorldSnapshot2D` rollback state. |
| `ae-2d-animation` | Sprite frame clips, property curves, and chronological animation events. |
| `ae-2d-skeleton` | Planar `Skeleton2D` hierarchy, layered override/additive pose blending, `TwoBoneIk2D`, `FabrikChain2D`, and 4-bone linear blend skinning. |
| `ae_2d` | Unified 2D facade integrating 2D rendering, physics, and skeletal overlay collection. |

### 3.4. Sandboxed Scripting & Guest SDK (`ae_scripting*` + `sdk/rust/`)

Scripting subsystems communicate strictly through generic `ExtensionReadRegistry`, `ExtensionCommandQueue`, and deterministic `WorkerOutputShard` channels:

| Component | Responsibility |
| :--- | :--- |
| `ae_scripting` | `ScriptManager`, `SymbolInterner`, `HostScheduler`, `std::thread::scope` Wavefront parallel execution ordered deterministically by `(execution_order, entity_bits, stack_index)`, and sorted-`Vec` zero-steady-state `Physics2DReadCache` / lane-isolated `Physics2DWriteShadow`. |
| `ae_scripting_wasm` | Dual WebAssembly host (`WasmiBackend` default for desktop + Android; optional `WasmtimeBackend` JIT with memory guards & trap backtraces), shared ABI binders, and `notify`-driven background Rust `LiveScriptCompiler`. |
| `ae_scripting_rhai` | Sandboxed `rhai` VM with per-entity `Scope<'static>` isolation, execution quotas, `after`/`every` closures, strict `opts_map` validation, capped overlap telemetry, Watch REPL evaluation, and generated IDE `.aeon/aeon_api.rhai` stubs. |
| `sdk/rust/aeon_wasm_sdk` & `_macros` | Standalone `#![no_std]` guest SDK and `#[aeon_sequence]` proc-macro crate giving `wasm32` scripts ergonomic wrappers with full C-ABI parity. |

### 3.5. Runtime In-Game UI Stack (`crates/ae_ui/`)

`crates/ae_ui/*` mirrors `crates/ae_2d/` as an acyclic headless DAG topped by the `ae_ui` facade and GPU pass:

```txt
ae-ui-core ──▶ ae-ui-reactive ──▶ ae-ui-flow ──▶ ae-ui-widgets ──▶ ae_ui (facade + GPU pass)
                   └────────────▶ ae-ui-test (dev-dependencies verification harness)
```

| Crate | Responsibility |
| :--- | :--- |
| `ae-ui-core` | Platform traits (`UiTextMeasurer`, `UiClipboard`, `UiFeedbackQueue`), `UiDirtyTracker`, `taffy`/anchored `layout_solver` (`UiSafeArea`, RTL, `pixel_perfect`), `rich_text`, `text_edit` (UTF-8 IME/clipboard/password), `input_glyphs`, `geometry`, `virtual_list` (Fenwick tree), `world_anchor`, `alpha_mask`, contracts (`UiWidget`, `UiWidgetAdapter<W>`, `UiSemantics`, `UiResolvedWidgetStyle`), and `UiWidgetRegistry`. |
| `ae-ui-reactive` | `.aeuistyle`/`.aeuitheme` selector cascade + hot reload (`style`), `.aeuitemplate` variants & override diffs (`template`), `.aeuiloc` reactive string tables (`localization`), loop-guarded MVVM `binding`, `.aeuianim` timelines/springs/state machines/glyph FX (`animation`), and painter-ordered `ResolvedUiDrawStream`. |
| `ae-ui-flow` | `UiLayerStack`, per-player `UiFocusManager` + `FallbackFocus` (`layers`), `.aeuiflow` `ScreenFlow` transitions (`screen_flow`), affine/3D ray DOM `events`, `input_routing` + `HoldToConfirmTracker`, gamepad/virtual-cursor `navigation`, multi-touch `gestures`, `drag_drop`, and `.aeuiaction` no-code `action_graph`. |
| `ae-ui-widgets` | Built-in atomic (`UiPanel`..`UiTextInput`) and composite (`UiColorPicker`, `UiDropdown`, `UiTabs`, `UiTooltip`, `UiContextMenu`, `UiRadialMenu`, `UiScrollBar`, `UiScrollView`, `UiSplitter`, `UiToast`, `UiVirtualList`, `UiTreeView`, `UiTable`, `UiVirtualJoystick`, `UiActionBar`, `UiKeybindWidget`) components wired via zero-sized `BuiltinWidget<W>` adapters + pooled ECS subtrees. |
| `ae-ui-test` | Headless `UiTestDriver`, FNV-1a `golden` layout/draw snapshot comparison, `InputReplay`, and seeded layout/RTL/Rich-Text fuzz suites (strictly free of `[dev-dependencies]` cycles). |
| `ae_ui` | Unified `core` / `reactive` / `flow` / `widgets` facade + `prelude`, `UiLayoutResolver`, `InGamePauseState`, GPU Iris UI pass (`iris_builder`, `iris_pass`), and `RuntimeHudOverlay`. |

### 3.6. Assets, Scene, Studio Editor & Iris UI Framework

| Crate / Group | Responsibility |
| :--- | :--- |
| `ae_assets` | Headless project asset scanning, file operations, software thumbnails, alpha sprite outline extraction, versioned UI asset codecs (`.aeuistyle`, `.aeuitheme`, `.aeuiloc`, `.aeuitemplate`), and background `rayon` glTF / `FBX2glTF` / animation import pipelines. |
| `ae_scene` | World capture & CRC32 chunk saving, async VFS decoding, `RuntimeStreamingManager`, `.aeprefab` prefabs, Edit-mode background autosave, entity spawning, and the `migrate_ae_scene` CLI. |
| `crates/irisui/*` (9 crates) | Standalone desktop GUI framework (`irisui-core`, `irisui-layout`, `irisui-text`, `irisui-wgpu`, `irisui-widgets` declarative `UiScope`, `irisui-dock`, `irisui-winit` frameless window host, `irisui-workbench` `WorkbenchHost<A>` + partial panel invalidation, and `irisui` facade). |
| `ae_app` | Composable application runner (`AeApp`, `PluginRegistry`), `CoreWorld`, `RenderHost`, `SimulationHost`, `Physics2DRuntimeState`, and deterministic `AnimatorPipeline` orchestration. |
| `ae_editor` / `ae_editor_ui` | Dimension-aware ray/painter-order picking, selection, Hand/Move/Rotate/Scale gizmo routing, grid snapping, and Undo/Redo (`ae_editor`); declarative `UiScope` studio panels (`Inspector`, `Hierarchy`, `Assets`, `Console`, `Stats`, `Animator`, `Timeline`, `UI Designer`, `Material Editor`, `Preferences`) emitting typed `EngineUiAction` events (`ae_editor_ui`). |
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
 ├── Content/                    # Source assets (.glb, .png, .wav, .wgsl, .aeprefab, .aedata, .aeanim*, .aeui* + .aemeta)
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
* **Versioned Text UI & Data Formats (`.aeui*`, `.aedata`, `.aemeta`, `AECK*001`):** Text UI schema assets (`.aeuistyle`, `.aeuitheme`, `.aeuiloc`, `.aeuitemplate`, `.aeuiflow`, `.aeuianim`, `.aeuiaction`), structured script data (`AEDAT001`), persistent asset GUIDs (`AEMET001`), and pre-processed `CookedMesh` / `CookedTexture` / `CookedAudio` blobs.

---

## 5. Frame Execution Lifecycle

```mermaid
sequenceDiagram
    autonumber
    actor OS as OS / Winit
    participant Host as ae_editor_app / ae_runtime
    participant EditorUI as irisui & ae_editor_ui
    participant GameUI as ae_ui (core / reactive / flow / widgets)
    participant Stream as RuntimeStreamingManager
    participant Sim as SimulationHost (Physics + Scripting + Animator)
    participant Render as ae_renderer / ae-2d-render
    participant GPU as WGPU Surface

    OS->>Host: Window & Device Input Events
    opt Studio Editor
        Host->>EditorUI: Frameless Window Handling & UiEvent Dispatch
        EditorUI-->>Host: Queued EngineUiAction Intents
    end

    loop Fixed Timestep Accumulator (Capped by max_steps_per_frame)
        Host->>Sim: Fixed Physics Step (Rapier3D or Rapier2D) + Stay/Collision Events
        Sim->>Sim: Wavefront Scripting (FixedUpdate + Contact Callbacks) & Command Flush
    end

    opt Play Mode
        Host->>Stream: Stream Dirty/Save-Indexed World Chunks
        Host->>Sim: Variable Frame Step (Update/LateUpdate Scripts, Animator Pose/IK, Audio)
        Host->>GameUI: Layout / Binding / Flow Evaluation -> ResolvedUiDrawStream
        Host->>Stream: Handle Save/Load Requests (.aesave)
    end

    opt Studio Editor (Edit Mode)
        Host->>Stream: Background CRC32 Snapshot -> Saved/Autosaves/
        Host->>EditorUI: Partial Panel Layout Rebuild
    end

    Host->>Render: Prepare Scene (Render3DState Hi-Z Culling or 2D Sprite/Mesh Batches)
    Render->>GPU: Record Primary Geometry / Shadows / Gizmos Pass
    Host->>GPU: Record Runtime HUD or Editor Workbench UI Pass
    Host->>GPU: Present Frame
```

---

## 6. Build Verification & Lint Gates

* **Formatting & Static Analysis:** Workspace lints (`[workspace.lints.clippy]`) deny `allow_attributes`, debug leftovers (`todo`, `dbg_macro`, `print_stdout`), redundant/ref-counted clones, and disallowed mutation methods (`clippy.toml`). Verified via `cargo fmt --check` and `cargo clippy --workspace --all-targets`.
* **Headless Feature-Gate Matrix:** Modular decoupling is validated by compiling `ae_app` with `--no-default-features`, `--no-default-features --features gameplay`, `--features script-wasmtime`, and `--features 2d`.
* **Test Suites:** Workspace tests run via `cargo test --workspace`; UI verification harnesses (`ae-ui-test`) validate layout invariants, golden snapshots, input replay, and seeded fuzzing; dual-VM WebAssembly parity runs via `cargo test -p ae_scripting_wasm --all-features`; guest SDK `wasm32` compilation runs via `cargo check --manifest-path sdk/rust/aeon_wasm_sdk/Cargo.toml --target wasm32-unknown-unknown`.
