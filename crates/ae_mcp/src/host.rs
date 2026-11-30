// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host abstraction decoupling `ae_mcp` from any specific engine or editor crate.

use irisui::core::{Rect, UiEvent};
use irisui::workbench::{UiInspectionSummary, UiTreeDump};
use serde_json::{Map, Value};
use winit::keyboard::KeyCode as WinitKeyCode;

/// Floating dock window descriptor reported by `ui.tree_dump`.
#[derive(Debug, Clone)]
pub struct McpFloatingWindow {
    /// Unique floating window identifier.
    pub id: u64,
    /// Display window title.
    pub title: String,
    /// Outer floating window bounding rectangle.
    pub rect: Rect,
    /// Inner dock content bounding rectangle.
    pub content_rect: Rect,
}

/// Live 3D/2D camera snapshot reported by `/health`, `camera.get`, and `camera.*` mutations.
#[derive(Debug, Clone, Default)]
pub struct McpCameraState {
    /// World-space eye position `[x, y, z]`.
    pub position: [f32; 3],
    /// Orbit/focus target point `[x, y, z]`.
    pub target: [f32; 3],
    /// Horizontal yaw angle in degrees.
    pub yaw_deg: f32,
    /// Vertical pitch angle in degrees.
    pub pitch_deg: f32,
    /// Projection mode (`"Perspective"` or `"Orthographic"`).
    pub mode: String,
    /// Perspective vertical field of view in degrees.
    pub fov_y: f32,
    /// Orthographic vertical world span.
    pub ortho_scale: f32,
    /// `true` when right-mouse Edit viewport camera look/fly is active.
    pub look_active: bool,
}

/// Partial or full camera update request consumed by [`McpHost::set_camera_state`].
#[derive(Debug, Clone, Default)]
pub struct McpCameraUpdate {
    /// Optional new world-space position `[x, y, z]`.
    pub position: Option<[f32; 3]>,
    /// Optional world-space look target `[x, y, z]` (recomputes yaw/pitch).
    pub target: Option<[f32; 3]>,
    /// Optional absolute horizontal yaw in degrees.
    pub yaw_deg: Option<f32>,
    /// Optional absolute vertical pitch in degrees (clamped safely away from poles).
    pub pitch_deg: Option<f32>,
    /// Optional relative yaw offset in degrees.
    pub delta_yaw_deg: Option<f32>,
    /// Optional relative pitch offset in degrees.
    pub delta_pitch_deg: Option<f32>,
    /// Optional projection mode (`"Perspective"` or `"Orthographic"`).
    pub mode: Option<String>,
    /// Optional perspective FOV in degrees.
    pub fov_y: Option<f32>,
    /// Optional orthographic vertical span.
    pub ortho_scale: Option<f32>,
}

/// Viewport gizmo tool and debug overlay update specification consumed by [`McpHost::configure_viewport`].
#[derive(Debug, Clone, Default)]
pub struct McpGizmoSpec {
    /// Optional gizmo manipulation mode (`"Translate"`, `"Rotate"`, `"Scale"`).
    pub mode: Option<String>,
    /// Optional coordinate space (`"World"`, `"Local"`).
    pub space: Option<String>,
    /// Optional 3D viewport floor grid visibility toggle.
    pub show_grid: Option<bool>,
    /// Optional wireframe shading mode toggle.
    pub wireframe: Option<bool>,
    /// Optional all-entity physics collider wireframe overlay toggle.
    pub show_colliders: Option<bool>,
}

/// Mouse button variant supported inside [`McpGameInputCommand`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpMouseButton {
    /// Primary left mouse button.
    Left,
    /// Secondary right mouse button (Play aim or Edit viewport look/fly).
    Right,
    /// Middle wheel mouse button.
    Middle,
}

/// Window, DPI, mode, selection, camera, and UI input capture telemetry returned by `health`.
#[derive(Debug, Clone)]
pub struct McpHealthSnapshot {
    /// Physical framebuffer dimensions `(width, height)`.
    pub physical_size: (u32, u32),
    /// Active UI scale / DPI factor.
    pub scale_factor: f32,
    /// Human-readable active engine mode (e.g. `"Edit"`, `"Play"`).
    pub mode: String,
    /// Currently selected entity bits, if any.
    pub selected_entity_bits: Option<u64>,
    /// Whether the UI currently captures keyboard input (focused text box).
    pub wants_keyboard_input: bool,
    /// Live active viewport camera telemetry.
    pub camera: McpCameraState,
}

/// Summary descriptor for an entity in the host's scene graph.
#[derive(Debug, Clone)]
pub struct McpEntityInfo {
    /// Encoded `u64` entity identifier bits.
    pub id_bits: u64,
    /// Optional entity display name.
    pub name: Option<String>,
}

/// Structured host logger entry exposed via `engine.logs`.
#[derive(Debug, Clone)]
pub struct McpLogEntry {
    /// Formatted timestamp string.
    pub timestamp: String,
    /// Log severity string (`"ERROR"`, `"WARN"`, `"INFO"`, `"DEBUG"`, `"TRACE"`).
    pub level: String,
    /// Log source module target.
    pub target: String,
    /// Formatted log payload message.
    pub message: String,
}

/// Borrowed WGPU device/queue/format handles required for overlay rendering and screenshot readback.
pub struct McpGpuHandles<'a> {
    /// Logical GPU device.
    pub device: &'a wgpu::Device,
    /// Hardware command submission queue.
    pub queue: &'a wgpu::Queue,
    /// Target surface texture format.
    pub format: wgpu::TextureFormat,
    /// Current physical surface width and height.
    pub physical_size: (u32, u32),
}

/// Entity spawn specification consumed by [`McpHost::spawn_entity`] and [`McpHost::batch_spawn_entities`].
#[derive(Debug, Clone)]
pub struct McpSpawnEntitySpec {
    /// Optional human-readable entity display name (`Name`).
    pub name: Option<String>,
    /// World-space spawn position (`[x, y, z]`).
    pub position: [f32; 3],
    /// Optional dynamic components keyed by registry type name (`"Scale"`, `"RigidBody"`, etc.).
    pub components: Map<String, Value>,
    /// When `true`, selects the spawned entity in editor state.
    pub select: bool,
}

/// Metadata summarizing an entity created via MCP automation.
#[derive(Debug, Clone)]
pub struct McpSpawnResult {
    /// Newly assigned entity bit handle.
    pub id_bits: u64,
    /// Attached entity name, if supplied.
    pub name: Option<String>,
    /// Registry component names applied during spawn.
    pub attached_components: Vec<String>,
}

/// Result of verifying a binary `.aesave` capture, write, and reload roundtrip on a slot.
#[derive(Debug, Clone)]
pub struct McpSaveSlotReport {
    /// Save slot index exercised (`0..=65535`).
    pub slot_index: u16,
    /// Filesystem path of the atomic `.aesave` snapshot file.
    pub saved_path: String,
    /// Total ECS entity count captured into the snapshot.
    pub entities_captured: usize,
    /// Total ECS entity count present after reloading the snapshot.
    pub entities_after_reload: usize,
    /// `true` when roundtrip write, read, CRC verification, and entity restoration matched cleanly.
    pub verified: bool,
}

/// Per-frame gameplay or Edit free-fly input payload injected into `InputManager` via `input.game`.
#[derive(Debug, Clone)]
pub struct McpGameInputCommand {
    /// Winit physical keys transitioned to pressed state.
    pub keys_pressed: Vec<WinitKeyCode>,
    /// Winit physical keys transitioned to released state.
    pub keys_released: Vec<WinitKeyCode>,
    /// Mouse buttons transitioned to pressed state (`Left`, `Right`, `Middle`).
    pub mouse_buttons_pressed: Vec<McpMouseButton>,
    /// Mouse buttons transitioned to released state (`Left`, `Right`, `Middle`).
    pub mouse_buttons_released: Vec<McpMouseButton>,
    /// Relative hardware mouse look delta (`[dx, dy]`).
    pub mouse_delta: Option<[f32; 2]>,
    /// Mouse scroll wheel delta (`[dx, dy]`).
    pub scroll_delta: Option<[f32; 2]>,
    /// When `true`, resets all active held key, mouse, and delta states prior to applying new inputs.
    pub clear: bool,
}

/// Parameter bundle configuring standalone project packaging invoked via `project.export`.
#[derive(Debug, Clone)]
pub struct McpExportRequestSpec {
    /// Project workspace root directory (`aeon_project.json`, `Content/`, `Worlds/`).
    pub project_root: String,
    /// Destination directory where `game.aepak` and runtime artifacts are written.
    pub output_dir: String,
    /// Target identifier (`"linux"`, `"windows-gnu"`, `"windows-msvc"`, `"android"`).
    pub target: String,
    /// Asset archive compression profile (`"lz4"` or `"raw"`).
    pub compression: String,
    /// When `true`, compiles or stages the target runtime binary/APK.
    pub build_binary: bool,
    /// Optional explicit `.aeworld` paths overriding manifest defaults.
    pub selected_worlds: Vec<String>,
}

/// Host application contract implemented by `ae_editor_app` (or any Iris UI desktop host)
/// to expose live UI inspection, input injection, GPU readback, and scene queries to [`crate::McpSession`].
///
/// Keeping all engine/ECS concrete types behind this trait allows `ae_mcp` to remain 100%
/// independent of internal engine crates.
pub trait McpHost {
    /// Returns live window, scale, mode, and focus telemetry.
    fn health_snapshot(&self) -> McpHealthSnapshot;

    /// Returns a read-only telemetry summary of the retained UI without exposing internal tree storage.
    fn ui_inspection_summary(&self) -> UiInspectionSummary;

    /// Captures a filtered node & tag-bounds snapshot of the active UI for diagnostics.
    fn inspect_ui_nodes(
        &self,
        tag_filter: Option<u64>,
        name_filter: Option<&str>,
        only_popups: bool,
    ) -> UiTreeDump;

    /// Resolves the bounding rectangle for a semantic widget `tag`, if laid out with non-zero size.
    fn resolve_tag_rect(&self, tag: u64) -> Option<Rect>;

    /// Resolves the non-zero bounding rectangle for the `index`-th widget matching `name` or text.
    fn resolve_widget_rect(&self, name: &str, index: usize) -> Option<Rect>;

    /// Returns active floating dock window bounds for layout introspection.
    fn floating_windows(&self) -> Vec<McpFloatingWindow>;

    /// Returns the workbench's current logical viewport extent `(width, height)`, if known.
    fn logical_screen_size(&self) -> Option<[f32; 2]>;

    /// Dispatches a synthetic [`UiEvent`] through the host's normal UI arbiter.
    fn dispatch_ui_event(&mut self, event: &UiEvent) -> bool;

    /// Feeds a hardware key state change into the host's global shortcut/input tracker.
    fn inject_shortcut_key(&mut self, key: WinitKeyCode, pressed: bool);

    /// Flags retained UI panels for rebuild (`mark_all = true` forces full shell/panel refresh) and requests a redraw.
    fn invalidate_ui(&mut self, mark_all: bool);

    /// Requests a platform window redraw for the next frame.
    fn request_redraw(&self);

    /// Returns borrowed WGPU device, queue, and surface metadata for offscreen capture.
    fn gpu_handles(&self) -> McpGpuHandles<'_>;

    /// Renders the host UI into an offscreen target `view` during screenshot capture.
    fn render_ui_to_view(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        physical_size: (u32, u32),
        scale_factor: f32,
    );

    /// Lists all entities in the active scene along with the active selection bits.
    fn list_entities(&self) -> (Option<u64>, Vec<McpEntityInfo>);

    /// Selects an entity by `id_bits` or `name` and flags relevant UI panels dirty.
    ///
    /// # Errors
    /// Returns an error string when no matching entity exists.
    fn select_entity(&mut self, id_bits: Option<u64>, name: Option<&str>) -> Result<u64, String>;

    /// Serializes all components of the target (or currently selected) entity into JSON fields.
    ///
    /// # Errors
    /// Returns an error string when no matching entity exists.
    fn inspect_entity(
        &self,
        id_bits: Option<u64>,
        name: Option<&str>,
    ) -> Result<(u64, Map<String, Value>), String>;

    /// Fetches up to `limit` recent log entries optionally filtered by severity `level`.
    ///
    /// # Errors
    /// Returns an error string when the host log buffer cannot be accessed.
    fn recent_logs(
        &self,
        limit: usize,
        level: Option<&str>,
    ) -> Result<(u64, Vec<McpLogEntry>), String>;

    /// Spawns a single ECS entity from `spec`, attaches dynamic components, and returns its descriptor.
    ///
    /// # Errors
    /// Returns an error string when any requested component name or JSON payload is invalid.
    fn spawn_entity(&mut self, spec: &McpSpawnEntitySpec) -> Result<McpSpawnResult, String>;

    /// Batch-spawns multiple entities inside one atomic undo record, returning created descriptors.
    ///
    /// # Errors
    /// Returns an error string if any spawn spec contains invalid component data.
    fn batch_spawn_entities(
        &mut self,
        specs: &[McpSpawnEntitySpec],
    ) -> Result<Vec<McpSpawnResult>, String>;

    /// Attaches or updates JSON `fields` on `component_type` for the target (or selected) entity.
    ///
    /// # Errors
    /// Returns an error string when entity lookup fails or component deserialization fails.
    fn set_entity_component(
        &mut self,
        id_bits: Option<u64>,
        name: Option<&str>,
        component_type: &str,
        fields: &Value,
        merge: bool,
    ) -> Result<(u64, Value), String>;

    /// Removes `component_type` from the target (or selected) entity and refreshes physics/UI.
    ///
    /// # Errors
    /// Returns an error string when entity lookup fails or `component_type` is unknown.
    fn remove_entity_component(
        &mut self,
        id_bits: Option<u64>,
        name: Option<&str>,
        component_type: &str,
    ) -> Result<(u64, bool), String>;

    /// Despawns the target (or selected) entity from the world and refreshes physics/UI.
    ///
    /// # Errors
    /// Returns an error string when entity resolution or despawn fails.
    fn despawn_entity(&mut self, id_bits: Option<u64>, name: Option<&str>) -> Result<u64, String>;

    /// Saves the active ECS world synchronously as a partitioned `.aeworld` archive at `path`
    /// (defaulting to the active scene path).
    ///
    /// # Errors
    /// Returns an error string if serialization or disk I/O fails.
    fn save_world_to_path(&mut self, path: Option<&str>) -> Result<Value, String>;

    /// Loads an `.aeworld` archive (monolithic or partitioned directory) into the live world
    /// and resynchronizes physics state.
    ///
    /// # Errors
    /// Returns an error string if the archive is missing, incompatible, or fails decoding.
    fn load_world_from_path(&mut self, path: &str) -> Result<Value, String>;

    /// Captures an atomic runtime `.aesave` snapshot on `slot_index`, reloads it back into memory
    /// and the ECS world, and verifies entity counts.
    ///
    /// # Errors
    /// Returns an error string when capture, atomic write, CRC reload, or restore fails.
    fn test_save_slot_roundtrip(
        &mut self,
        slot_index: u16,
        label: &str,
    ) -> Result<McpSaveSlotReport, String>;

    /// Switches execution mode cleanly between `"Edit"` and `"Play"`.
    ///
    /// # Errors
    /// Returns an error string for unrecognized modes.
    fn set_engine_mode(&mut self, mode: &str) -> Result<String, String>;

    /// Applies synthetic gameplay key transitions and relative mouse/scroll deltas onto `InputManager`.
    ///
    /// # Errors
    /// Returns an error string when input state is inconsistent.
    fn inject_game_input(&mut self, cmd: &McpGameInputCommand) -> Result<Value, String>;

    /// Runs the standalone project export pipeline synchronously from `spec`.
    ///
    /// # Errors
    /// Returns an error string when preflight, cooking, compilation, or bundling fails.
    fn run_project_export(&mut self, spec: &McpExportRequestSpec) -> Result<Value, String>;

    /// Returns the active viewport camera state snapshot.
    fn camera_state(&self) -> McpCameraState;

    /// Applies explicit position/orientation/projection updates onto the active viewport camera.
    ///
    /// # Errors
    /// Returns an error string when numeric bounds or camera mode inputs are invalid.
    fn set_camera_state(&mut self, spec: &McpCameraUpdate) -> Result<McpCameraState, String>;

    /// Frames the viewport camera onto a target entity (`id_bits`/`name`) or world `point`.
    ///
    /// # Errors
    /// Returns an error string when no valid target entity or position resolves.
    fn focus_camera(
        &mut self,
        id_bits: Option<u64>,
        name: Option<&str>,
        point: Option<[f32; 3]>,
        distance: f32,
    ) -> Result<McpCameraState, String>;

    /// Reparents or unparents a child entity while preserving its world transform.
    ///
    /// # Errors
    /// Returns an error string when entity resolution fails or would form a cycle.
    fn reparent_entity(
        &mut self,
        child_bits: Option<u64>,
        child_name: Option<&str>,
        parent_bits: Option<u64>,
        parent_name: Option<&str>,
        clear_parent: bool,
    ) -> Result<Value, String>;

    /// Configures active Edit-mode gizmo tool/space and viewport debug overlay toggles.
    ///
    /// # Errors
    /// Returns an error string when gizmo mode or space names are unrecognized.
    fn configure_viewport(&mut self, spec: &McpGizmoSpec) -> Result<Value, String>;

    /// Lists indexed project assets cleanly filtered by optional category or folder substring.
    ///
    /// # Errors
    /// Returns an error string when scanning fails.
    fn list_project_assets(
        &self,
        kind_filter: Option<&str>,
        folder: Option<&str>,
    ) -> Result<Value, String>;

    /// Loads and spawns a disk asset (model, texture sprite, or `.aeprefab`) at `position`.
    ///
    /// # Errors
    /// Returns an error string when the asset path is missing, unsupported, or fails loading.
    fn spawn_asset_at(
        &mut self,
        path: &str,
        position: [f32; 3],
        name: Option<&str>,
    ) -> Result<McpSpawnResult, String>;
}