// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular application lifecycle, phase schedules, plugin registry/groups, and feature-gated
//! render and simulation hosts for Aeon Engine applications.

#[cfg(feature = "gameplay")]
pub mod animator_pipeline;
pub mod app;
#[cfg(feature = "gameplay")]
pub mod behavior_runner;
pub mod core_world;
#[cfg(all(feature = "gameplay", feature = "2d"))]
pub mod physics_2d;
#[cfg(feature = "ui")]
pub mod platform_display;
pub mod plugin;
pub mod plugin_group;
pub mod plugins;
#[cfg(feature = "rendering")]
pub mod render_host;
pub mod schedule;
#[cfg(feature = "gameplay")]
pub mod scripting_host;
#[cfg(feature = "gameplay")]
pub mod simulation;
#[cfg(feature = "gameplay")]
pub mod simulation_host;
#[cfg(feature = "ui")]
pub mod ui_a11y;
#[cfg(feature = "ui")]
pub mod ui_cursor;
#[cfg(feature = "ui")]
pub mod ui_hit_masks;
#[cfg(feature = "ui")]
pub mod ui_platform;
#[cfg(feature = "ui")]
pub mod ui_subtitles;
#[cfg(feature = "ui")]
pub mod ui_vfs_assets;

#[cfg(feature = "scripting")]
pub use ae_scripting::{
    EntityScriptAttachmentSnapshot, ScriptBudgetSnapshot, ScriptLogEntry, ScriptLogLevel,
    ScriptPerFileTelemetry, ScriptPropertyDescriptor, ScriptPropertyKind, ScriptRuntimeStatus,
};
#[cfg(feature = "ui")]
pub use ae_ui_core::UiImeEvent;
#[cfg(all(feature = "gameplay", feature = "ui"))]
pub use animator_pipeline::{AnimationDirLoadReport, load_animations_from_dir};
#[cfg(feature = "gameplay")]
pub use animator_pipeline::{
    AnimatorAssetStore, AnimatorPipeline, AnimatorStepMetrics, CachedGroundHit, EntityIkState,
    EntityWarpTargets, IkPassConfig, IkPassMetrics, PendingRootMotion, RegisteredController,
    RootMotionAccumulator, RootMotionClipMotion, TransformSnapshot, WarpTargetPose,
};
pub use app::AeApp;
#[cfg(feature = "gameplay")]
pub use behavior_runner::{
    BehaviorRunnerParams, update_gameplay_behaviors, update_gameplay_behaviors_with_config,
};
pub use core_world::{CoreWorld, NonSendResources};
#[cfg(all(feature = "gameplay", feature = "2d"))]
pub use physics_2d::Physics2DRuntimeState;
#[cfg(feature = "ui")]
pub use platform_display::{
    DEFAULT_CONSOLE_SAFE_ZONE_RATIO, DEFAULT_TV_UI_SCALE, FoldableHingeRegion, MAX_DPI_SCALE,
    MIN_DPI_SCALE, MultiWindowHudSurface, PlatformContentRect, PlatformDisplayState,
    PlatformUiProfile, UiMultiWindowSurfaceRegistry, sanitize_dpi_scale,
};
pub use plugin::{AppPlugin, PluginRegistry};
pub use plugin_group::{PluginGroup, PluginGroupBuilder};
pub use plugins::DefaultCorePlugins;
#[cfg(all(feature = "rendering", feature = "2d"))]
pub use render_host::{Prepare2DOverlayOptions, prepare_2d_overlay, prepare_2d_overlays_with_grid};
#[cfg(feature = "rendering")]
pub use render_host::{PrepareSceneParams, PreparedRenderScene, RenderHost, empty_render_scene};
pub use schedule::{AppPhase, AppSchedule, AppSystemFn};
#[cfg(feature = "script-live-compiler")]
pub use scripting_host::{
    CompileBatchResult, CompileDiagnosticSeverity, CompiledWasmArtifact, LiveCompileEvent,
    LiveCompilerConfig, LiveScriptCompiler, ScriptCompileDiagnostic,
};
#[cfg(feature = "script-wasmi")]
pub use scripting_host::{
    CompiledScriptLanguage, ScriptWorkspacePaths, WasmVmPreference, configure_script_backends,
    create_script_from_template,
};
#[cfg(feature = "gameplay")]
pub use scripting_host::{
    create_rhai_script_asset, is_wasmtime_compiled, open_script_in_external_editor,
    resolve_external_editor_invocation, resolve_script_disk_path,
};
#[cfg(feature = "gameplay")]
pub use simulation::{
    PlayerMovementParams, SaveLoadDispatchContext, apply_runtime_save_snapshot,
    capture_runtime_save_snapshot, process_save_load_requests, save_slot_path,
    step_play_state_and_pause, step_player_movement, update_skeletal_animations,
};
#[cfg(feature = "gameplay")]
pub use simulation_host::{
    FixedStepTimings, PauseTransition, PlayFrameParams, SimulationHost, SpriteScriptBridge,
    sync_world_transforms_and_physics,
};
#[cfg(feature = "ui")]
pub use ui_a11y::{
    HIGH_CONTRAST_THEME_ID, UiAccessibilityHost, apply_a11y_action_event,
    apply_a11y_action_requests, resolve_theme_for_accessibility,
};
#[cfg(all(feature = "ui", feature = "rendering"))]
pub use ui_cursor::{register_custom_cursors_from_vfs, to_stylus_input_state};
#[cfg(feature = "ui")]
pub use ui_hit_masks::{
    HitMaskLoadReport, LOCALE_OVERRIDES_VIRTUAL_PATH, STATIC_UI_ATLAS_MANIFEST_PATH,
    load_hit_masks_from_vfs, load_locale_asset_overrides_from_vfs,
    load_runtime_wasm_widgets_from_vfs, load_single_hit_mask_from_vfs,
    load_static_ui_atlas_manifest_from_vfs,
};
#[cfg(all(feature = "ui", feature = "rendering"))]
pub use ui_hit_masks::{
    resolve_localized_sprite_id, resolve_sprite_texture_size, resolve_sprite_texture_view_and_size,
    sync_ui_textures_and_sprite_guids,
};
#[cfg(feature = "ui")]
pub use ui_platform::{
    HostUiClipboard, UiHapticRecord, UiHostFeedbackDispatcher, UiPlatformServices,
};
#[cfg(feature = "ui")]
pub use ui_subtitles::{SUBTITLE_CANVAS_SORTING_ORDER, SubtitleOverlayHost};
#[cfg(all(feature = "ui", feature = "audio"))]
pub use ui_vfs_assets::load_vfs_subtitles_into_audio;
#[cfg(feature = "ui")]
pub use ui_vfs_assets::{
    BAKED_FONT_SUBSET_VFS_PATH, RuntimeUiAssetMeta, STATIC_UI_ATLAS_ASTC_VFS_PATH,
    STATIC_UI_ATLAS_BC7_VFS_PATH, STATIC_UI_ATLAS_PNG_VFS_PATH, StaticUiAtlasFormat,
    UiVfsLoadReport, load_runtime_ui_vfs_bundle, register_vfs_atlas_on_pass,
};
