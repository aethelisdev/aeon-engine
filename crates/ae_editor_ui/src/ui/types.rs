// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
/// Destination target context for operating system files dropped onto the editor window.
///
/// Separates explicit library-only Asset Browser drops from host workspace/viewport drops so
/// OS drops lacking live pointer coordinates (`None`) still route cleanly to the active 3D viewport
/// instead of silently collapsing to asset-library-only ingestion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DroppedFileTarget {
    /// File dropped into the editor workspace with optional logical window cursor coordinates.
    Workspace(Option<[f32; 2]>),
    /// File dropped directly onto the Asset Browser drop target (import into library only).
    AssetLibrary,
}

/// Command enum representing all possible UI-driven actions.
///
/// Each variant is dispatched from UI panels (Inspector, Hierarchy, Menu)
/// and consumed by the engine loop to modify ECS, scene, or editor state.
#[derive(Clone, Debug)]
pub enum EngineUiAction {
    SpawnModel(ae_renderer::asset::AssetHandle),
    SpawnModelAt(ae_renderer::asset::AssetHandle, [f32; 3]),
    SpawnModelPathAt(std::path::PathBuf, [f32; 3]),
    SpawnSprite(ae_renderer::asset::AssetHandle),
    SpawnSpriteAt(ae_renderer::asset::AssetHandle, [f32; 3]),
    SpawnSpritePathAt(std::path::PathBuf, [f32; 3]),
    ChangeMode(ae_core::modules::EngineMode),
    ResumeGame,
    /// Engages or releases the editor Play-mode pause lock cleanly without toggling HUD pause UI.
    SetPlayPaused(bool),
    /// Advances exactly one deterministic simulation step while Play mode is paused.
    StepPlayFrame,
    /// Opens a script source file in `$VISUAL` / `$EDITOR` positioned at optional 1-based line.
    OpenScriptAtLine {
        /// Project-relative or workspace script file path.
        path: String,
        /// Optional 1-based source line number.
        line: Option<u32>,
    },
    /// Creates a starter Rust WASM crate or Rhai behavior script from the Asset Browser menu.
    CreateScriptAsset {
        /// Target folder path selected in Asset Browser.
        folder: std::path::PathBuf,
        /// Guest scripting language (`Rust` or `Rhai`).
        language: crate::ui::scripting_types::CreateScriptLanguage,
        /// User-entered script stem name.
        name: String,
    },
    /// Creates a starter shared `.aedata` asset inside the specified Asset Browser folder.
    CreateScriptDataAsset {
        /// Target folder path selected in Asset Browser.
        folder: std::path::PathBuf,
        /// User-entered `.aedata` stem name.
        name: String,
    },
    /// Evaluates a Console Rhai Watch / REPL expression against `(entity, attachment_id)`.
    EvalScriptWatch {
        /// Selected entity hosting the active script attachment.
        entity: ae_ecs::Entity,
        /// Target script attachment identifier inside `ScriptStack`.
        attachment_id: u64,
        /// Rhai expression entered in the Console Watch input field.
        expression: String,
    },
    /// Executes an Inspector script, `.aedata`, or Scripting preference action.
    ScriptInspector(crate::ui::scripting_types::ScriptInspectorAction),

    /// Triggers an ECS-wide asset garbage collection sweep.
    ///
    /// Identifies all unused CPU/GPU resources that are no longer referenced in the
    /// active ECS scene and frees their memory.
    GarbageCollect,

    // --- HIERARCHY ACTIONS ---
    SpawnShape(ae_plugin_api::Shape),
    SpawnDefaultSprite,
    SpawnPlayerSprite,
    SpawnEmpty2D,
    SpawnUiElement(UiElementType),
    DeleteSelected,
    StressTest(usize),
    AaaOpenWorldTest,
    Explode,
    ParentEntity(ae_ecs::Entity, ae_ecs::Entity),
    UnparentEntity(ae_ecs::Entity),
    ToggleVisibility(ae_ecs::Entity),

    // --- UI/EDITOR STATE ACTIONS ---
    OpenPanel(crate::ui::panel_layout::PanelId),
    /// Toggles the visibility or active tab selection of the specified dock panel.
    TogglePanel(crate::ui::panel_layout::PanelId),
    /// Resets the dock layout hierarchy and floating window positions to the default layout preset.
    ResetLayout,
    /// Opens the editor global preferences and configuration modal window.
    OpenPreferences,
    SetUiScale(f32),
    /// Updates the workspace color elevation theme preset cleanly via the workbench action bus.
    SetThemePreset(crate::ui::iris_bridge::theme::ThemePreset),
    SelectEntity(Option<ae_ecs::Entity>),
    /// Toggles membership of an entity inside multi-selection (Ctrl click).
    ToggleSelectEntity(ae_ecs::Entity),
    /// Selects an inclusive entity range relative to the current anchor (Shift click).
    SelectEntityRange {
        /// Deterministic visible hierarchy order snapshot at click time.
        ordered: Vec<ae_ecs::Entity>,
        /// Target entity clicked while holding `Shift`.
        target: ae_ecs::Entity,
    },
    /// Commits an atomic multi-entity component modification batch onto Undo/Redo history.
    CommitComponentModifyBatch(Vec<(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>)>),
    SetWireframe(bool),
    /// Selects a viewport PBR shader diagnostic channel and exits wireframe overlay mode.
    SetPbrDebugView(ae_renderer::graphics_settings::PbrDebugView),
    SetShowAllColliders(bool),
    SetGridEnabled(bool),
    SetGizmoMode(ae_gizmos::GizmoMode),
    ToggleGizmoSpace,
    SetCameraMode(ae_camera::ProjectionMode),
    ToggleCameraProjection,
    SetCameraTransform {
        pitch: cgmath::Rad<f32>,
        yaw: cgmath::Rad<f32>,
        position: cgmath::Point3<f32>,
        mode: Option<ae_camera::ProjectionMode>,
    },

    // --- INSPECTOR ASSET / MATERIAL SLOT ACTIONS ---
    AssignTextureToEntity(ae_ecs::Entity, String),
    RemoveTextureFromEntity(ae_ecs::Entity),
    /// Opens the OS file dialog to pick and assign a texture to a 2D sprite entity.
    PickAndAssignEntityTexture(ae_ecs::Entity),
    SetModelSubmeshAlphaMode(
        ae_renderer::asset::AssetHandle,
        usize,
        ae_mesh::SubmeshAlphaMode,
    ),
    /// Updates editable material scalars, alpha settings, and UV scale on a 3D model submesh slot.
    SetModelSubmeshParameters(
        ae_renderer::asset::AssetHandle,
        usize,
        ae_mesh::ModelSubmesh,
    ),
    SetModelSubmeshTexture(ae_renderer::asset::AssetHandle, usize, String),
    /// Opens the OS file dialog to pick and assign a texture for a specific 3D submesh PBR slot.
    PickAndSetSubmeshTextureSlot(
        ae_renderer::asset::AssetHandle,
        usize,
        ae_plugin_api::PbrTextureSlot,
    ),
    /// Clears a bound texture channel on a 3D model submesh back to neutral 1x1 fallback.
    ClearSubmeshTextureSlot(
        ae_renderer::asset::AssetHandle,
        usize,
        ae_plugin_api::PbrTextureSlot,
    ),
    /// Opens the OS file dialog to assign one of 7 PBR textures on an entity's `PbrMaterial`.
    PickAndSetPbrMaterialTexture(ae_ecs::Entity, ae_plugin_api::PbrTextureSlot),
    /// Clears one of 7 PBR texture channels on an entity's `PbrMaterial`.
    ClearPbrMaterialTexture(ae_ecs::Entity, ae_plugin_api::PbrTextureSlot),

    // --- DYNAMIC COMPONENT ACTIONS (Generic ComponentRegistry Pattern) ---
    AddComponent(ae_ecs::Entity, &'static str),
    RemoveComponent(ae_ecs::Entity, &'static str),
    ModifyComponent(ae_ecs::Entity, &'static str, Vec<u8>),
    CommitComponentModify(ae_ecs::Entity, &'static str, Vec<u8>, Vec<u8>),

    // --- SCENE/SYSTEM ACTIONS ---
    OpenModelDialog,
    OpenSaveSceneDialog,
    OpenLoadSceneDialog,
    SaveScene,
    LoadScene,
    SaveSceneToPath(std::path::PathBuf),
    LoadSceneFromPath(std::path::PathBuf),
    SaveEntityAsPrefab(ae_ecs::Entity, std::path::PathBuf),
    OpenLoadPrefabDialog,
    InstantiatePrefab(std::path::PathBuf),
    Undo,
    Redo,
    UndoBatch(Vec<ae_editor::undo_redo::Command>), // For large spawn batches like stress test
    /// Ingests external files dropped from the host operating system into the engine asset pipeline.
    ImportDroppedFiles {
        /// Absolute or relative file system paths to the dropped assets.
        paths: Vec<std::path::PathBuf>,
        /// Destination target context distinguishing workspace/viewport drops from asset library drops.
        target: DroppedFileTarget,
    },
    /// Deletes a file or directory from the host file system.
    DeleteAssetOrFolder(std::path::PathBuf),
    /// Creates a new subfolder under the specified parent directory.
    CreateSubfolder {
        /// Parent directory path where the new folder will be created.
        parent: std::path::PathBuf,
        /// Name of the new folder.
        name: String,
    },
    /// Renames a file or directory on disk to a new name.
    RenameAssetOrFolder {
        /// Target file or directory path to be renamed.
        target: std::path::PathBuf,
        /// New name for the target asset.
        new_name: String,
    },

    // --- SETTINGS ACTIONS ---
    UpdateGraphicsSettings(ae_renderer::graphics_settings::GraphicsSettings),
    UpdateSnapSettings(ae_editor::snapping::SnapSettings),
    UpdateEditorConfig(ae_editor::editor_state::EditorConfig),
    SetLiveEditorUpdates(bool),
    Exit,
    /// Toggle the enable/disable state of a core engine module.
    ToggleModule(ae_core::modules::EngineModule),
    ModifyLodThresholds(ae_ecs::Entity, f32, f32),
    ModifyLodModel(ae_ecs::Entity, u8, Option<ae_renderer::asset::AssetHandle>),
    SpawnPhase1TestSandbox,
    /// Launches standalone project export using the configured request parameters.
    StartProjectExport(ae_export::ExportRequest),
    /// Launches standalone project export and runs the resulting desktop executable on success.
    StartProjectExportAndRun(ae_export::ExportRequest),
    /// Requests cancellation of the currently running background export pipeline.
    CancelProjectExport,
    /// Removes the target-specific `Intermediate/<profile>` cook cache directory.
    CleanExportCache,
    /// Persists the current Export window configuration into `export_presets.json`.
    SaveExportPreset,
    /// Reloads Export window configuration from `export_presets.json`.
    LoadExportPreset,
    /// Opens a native folder picker to update the export output directory.
    PickExportOutputDir,
    /// Opens the configured export output directory in the OS file explorer.
    OpenExportOutputDir,
    /// Refreshes export preflight toolchain checks and project `.aeworld` discovery.
    RefreshExportEnvironment,
    /// Dispatches an Animator Studio controller/override authoring, live param, or scrub action.
    Animator(crate::ui::iris_bridge::animator::AnimatorUiAction),
    /// Dispatches a 2D physics settings, material library, debug overlay, or authoring tool action.
    Physics2D(crate::ui::physics_2d_types::Physics2DUiAction),
    /// Dispatches a UI Designer disk I/O, state-machine compile, or undoable world preview action.
    UiDesigner(crate::ui::iris_bridge::ui_designer::types::UiDesignerHostAction),
}

pub use crate::ui::iris_bridge::animator::AnimatorUiAction;
pub use crate::ui::iris_bridge::export_modal::ExportDialogState;
pub use crate::ui::iris_bridge::ui_designer::types::{
    UiAssetImportKind, UiDesignerAssetKind, UiDesignerHostAction,
};
pub use crate::ui::scripting_types::{
    CreateScriptLanguage, EditorScriptingContext, EditorScriptingStatus, ScriptDataInspectorEntry,
    ScriptInspectorAction,
};

impl EngineUiAction {
    /// Creates a generic component modification action by serializing `component` data to binary `postcard` bytes.
    pub fn modify_component<T: serde::Serialize>(
        entity: ae_ecs::Entity,
        type_name: &'static str,
        component: &T,
    ) -> Self {
        Self::ModifyComponent(
            entity,
            type_name,
            postcard::to_stdvec(component).unwrap_or_default(),
        )
    }

    /// Creates an undoable component modification action serializing `old` and `new` snapshots.
    #[must_use]
    pub fn commit_component_modify<T: serde::Serialize>(
        entity: ae_ecs::Entity,
        type_name: &'static str,
        old: &T,
        new: &T,
    ) -> Self {
        Self::CommitComponentModify(
            entity,
            type_name,
            postcard::to_stdvec(old).unwrap_or_default(),
            postcard::to_stdvec(new).unwrap_or_default(),
        )
    }
}

/// Lightweight snapshot of a single log entry – owned, no Mutex dependency.
#[derive(Clone, Debug)]
pub struct ConsoleEntry {
    pub level: log::Level,
    pub target: String,
    pub msg: String,
    pub timestamp: String,
    /// Optional project-relative script source path enabling click-to-open navigation.
    pub source_file: Option<String>,
    /// Optional 1-based line number inside [`Self::source_file`].
    pub source_line: Option<u32>,
}

/// Batched per-frame performance and rendering telemetry snapshot passed from `ae_editor_app`.
#[derive(Debug, Default, Clone, Copy)]
pub struct EditorTelemetrySnapshot {
    pub profiler_ecs_ms: f32,
    pub profiler_physics_ms: f32,
    pub profiler_render_ms: f32,
    pub profiler_present_ms: f32,
    pub profiler_ui_ms: f32,
    pub profiler_frame_ms: f32,
    pub cpu_timings: ae_diagnostic::CpuSyncTimings,
    pub pass_recording_timings: ae_diagnostic::RenderPassRecordingTimings,
    pub gpu_timings: ae_diagnostic::GpuPassExecutionTimings,
    pub frame_pacing: ae_diagnostic::FrameRingBuffer<240>,
    pub frame_pacing_stats: ae_diagnostic::FramePacingStats,
    pub draw_call_stats: ae_diagnostic::DrawCallBreakdown,
    pub vram_stats: ae_diagnostic::VramStats,
    pub memory_models_mb: f32,
    pub memory_textures_mb: f32,
    pub render_draw_calls: u32,
    pub render_triangles: u64,
    pub render_vertices: u64,
}

/// Canonical UI element type variants for spawning from the editor hierarchy.
pub use ae_uidesign::UiElementType;

/// Complete borrowed frame state descriptor passed into [`crate::ui::EngineUi::render`].
pub struct EditorUiRenderParams<'a> {
    /// Active WGPU logical device handle.
    pub device: &'a wgpu::Device,
    /// Active WGPU command queue handle.
    pub queue: &'a wgpu::Queue,
    /// Frame command encoder for recording UI GPU passes.
    pub encoder: &'a mut wgpu::CommandEncoder,
    /// Native OS window reference used for cursor and input queries.
    pub window: &'a winit::window::Window,
    /// Swapchain target texture view for the editor window.
    pub window_surface_view: &'a wgpu::TextureView,
    /// Physical surface dimensions `(width, height)` in pixels.
    pub surface_size: (u32, u32),
    /// Offscreen 3D viewport render target view when available.
    pub viewport_texture_view: Option<&'a wgpu::TextureView>,
    /// Measured engine frames per second for status/telemetry readouts.
    pub fps: f32,
    /// Authoritative ECS world containing all entities and components.
    pub world: &'a ae_ecs::World,
    /// Active engine execution mode (`Edit`, `Play`, `Pause`).
    pub mode: &'a ae_core::modules::EngineMode,
    /// Current command undo stack slice for menu enablement.
    pub undo_stack: &'a [ae_editor::undo_redo::Command],
    /// Current command redo stack slice for menu enablement.
    pub redo_stack: &'a [ae_editor::undo_redo::Command],
    /// Active rendering quality and post-processing settings.
    pub graphics_settings: &'a ae_renderer::graphics_settings::GraphicsSettings,
    /// Active grid/angle snapping configuration.
    pub snapping: &'a ae_editor::snapping::SnapSettings,
    /// Authoritative editor state (selection, tools, overlays, revisions).
    pub editor_state: &'a ae_editor::editor_state::EditorState,
    /// Active editor or gameplay viewport camera.
    pub camera: &'a ae_camera::Camera,
    /// Resident 3D model storage pool.
    pub models: &'a ae_renderer::asset::AssetStorage<ae_renderer::render::ModelAsset>,
    /// Resident 2D texture storage pool.
    pub textures: &'a ae_renderer::asset::AssetStorage<ae_renderer::render::TextureAsset>,
    /// Resident WGSL shader storage pool.
    pub shaders: &'a ae_renderer::asset::AssetStorage<ae_renderer::asset::ShaderAsset>,
    /// Set of currently enabled runtime engine modules.
    pub enabled_modules: &'a std::collections::HashSet<ae_core::modules::EngineModule>,
    /// Whether the editor viewport is operating in 2D mode.
    pub is_2d_mode: bool,
    /// Borrowed live scripting, schema, budget, `.aedata`, and VM preference context.
    pub scripting: EditorScriptingContext<'a>,
    /// Borrowed 2D physics settings, debugger flags, and live telemetry snapshot.
    pub physics_2d: crate::ui::physics_2d_types::EditorPhysics2DContext<'a>,
    /// Output queue collecting UI-triggered engine actions for this frame.
    pub ui_actions: &'a mut Vec<EngineUiAction>,
}

/// Compact borrowed frame context supplied to registered panels via [`irisui::workbench::WorkbenchHost`].
pub struct EditorFrameData<'frame> {
    /// Whether the engine is currently in editor mode (not playing).
    pub is_editing: bool,
    /// Whether the scene is operating in 2D editing mode.
    pub is_2d_mode: bool,
    /// Borrowed live scripting, schema, budget, `.aedata`, and VM preference context.
    pub scripting: EditorScriptingContext<'frame>,
    /// Borrowed 2D physics settings, debugger flags, and live telemetry snapshot.
    pub physics_2d: crate::ui::physics_2d_types::EditorPhysics2DContext<'frame>,
    /// Bitmask tracking open panels for `View` / `Window` menu checkmarks.
    pub view_panel_mask: u64,
    /// Whether undo is currently available.
    pub can_undo: bool,
    /// Whether redo is currently available.
    pub can_redo: bool,
    /// Whether a valid 3D viewport render target texture is bound.
    pub has_viewport_texture: bool,
    /// Computed 3D viewport dock region in logical coordinates.
    pub viewport_rect: irisui::prelude::Rect,
    /// Active camera parameters for HUD and drop raycasting.
    pub camera: &'frame ae_camera::Camera,
    /// Authoritative ECS world.
    pub world: &'frame ae_ecs::World,
    /// Authoritative editor state (selection, gizmo, wireframe, grid, revision).
    pub editor_state: &'frame ae_editor::editor_state::EditorState,
    /// Read-only graphics settings reference for the active frame.
    pub graphics_settings: &'frame ae_renderer::graphics_settings::GraphicsSettings,
    /// Read-only snap settings reference for the active frame.
    pub snapping_settings: &'frame ae_editor::snapping::SnapSettings,
    /// Read-only general editor configuration reference for the active frame.
    pub editor_config: &'frame ae_editor::editor_state::EditorConfig,
    /// Active live hot-reload editor updates toggle.
    pub enable_live_updates: bool,
    /// Enabled optional engine modules.
    pub enabled_modules: &'frame std::collections::HashSet<ae_core::modules::EngineModule>,
    /// Latest CPU/GPU telemetry snapshot.
    pub telemetry: &'frame EditorTelemetrySnapshot,
    /// Cached physical GPU adapter display name.
    pub gpu_adapter_name: &'frame str,
    /// Cached GPU backend identifier string.
    pub gpu_backend: &'frame str,
    /// Mutable persistent Content / Asset Browser state.
    pub asset_browser: &'frame mut ae_assets::AssetBrowserState,
    /// Mutable persistent 2D UI Designer canvas state.
    pub ui_designer_state: &'frame mut ae_uidesign::UiDesignerState,
    /// Mutable Export Project modal dialog state.
    pub export_modal: &'frame mut ExportDialogState,
    /// Resident 2D texture storage pool.
    pub textures: &'frame ae_renderer::asset::AssetStorage<ae_renderer::render::TextureAsset>,
    /// Resident 3D model storage pool.
    pub models: &'frame ae_renderer::asset::AssetStorage<ae_renderer::render::ModelAsset>,
}
