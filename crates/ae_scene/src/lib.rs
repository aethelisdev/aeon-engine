// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified scene lifecycle crate owning binary world serialization, async & VFS world
//! loading, runtime chunk streaming, hierarchical prefabs, entity spawning, hierarchy
//! transform reparenting, and background Edit-mode autosave.

pub mod asset_spawning;
pub mod autosave;
pub mod baked_line;
pub mod builtin_components;
pub mod components;
pub mod defaults;
pub mod loader;
pub mod prefab;
pub mod registry;
pub mod scene_scope;
pub mod serialization;
pub mod spawning;
pub mod streaming;
pub mod ui_migration;
pub mod upload_budget;

pub use asset_spawning::{spawn_model_from_path, spawn_parsed_model_at, spawn_sprite_from_path};
pub use autosave::{
    AUTOSAVE_ROTATING_SLOTS, AutosavePollContext, DEFAULT_AUTOSAVE_INTERVAL_SECS,
    EditorAutosaveState, resolve_autosave_target, write_autosave_if_changed,
};
pub use baked_line::{
    BAKED_LINES_DIR, BakeLineModelRequest, bake_line_to_collider_2d_component,
    bake_line_to_model_persistent, baked_line_relative_path, baked_line_to_cooked_mesh,
    baked_line_to_cooked_mesh_with_mode, line_cooked_alpha_mode, replace_entity_model_refcounted,
    save_baked_line_to_disk, write_cooked_line_to_disk,
};
pub use builtin_components::{
    BUILTIN_COMPONENTS, BuiltinComponentCategory, BuiltinComponentSpec, ComponentDimensionScope,
    find_builtin_component, is_component_visible_in_2d,
};
pub use defaults::{spawn_default_2d_scene, spawn_default_3d_scene};
pub use loader::{
    AppliedWorldLoad, PrefixedWorldVfs, apply_loaded_scene_data, begin_async_scene_load,
    decode_world_document_from_vfs, prepare_world_load_request, spawn_world_records,
};
pub use prefab::{PREFAB_FORMAT_VERSION, PREFAB_MAGIC, Prefab};
pub use registry::scene_component_registry;
pub use scene_scope::{
    MAX_SCENE_HIERARCHY_DEPTH, SceneDespawnTarget, SceneSpawnReport,
    collect_persistent_subtree_entities, despawn_scene_entities, move_entity_subtree_to_scene,
    remap_scene_entity_guids, set_persist_across_scenes_subtree, spawn_scene_records_scoped,
    spawn_scene_records_scoped_with_binder,
};
pub use serialization::{
    DEFAULT_WORLD_CELL_SIZE, SavedWorldOutcome, WorldSaveRequest, capture_world_document,
    ensure_world_entity_guids, save_partitioned_world,
};
pub use spawning::{
    ModelSpawnDesc, SpriteSpawnDesc, collect_used_asset_handles, collect_used_shader_handles,
    garbage_collect_unused_assets, garbage_collect_unused_shaders, resolve_asset_display_name,
    resolve_unique_entity_name, spawn_default_sprite_entity, spawn_empty_2d_entity,
    spawn_model_entity, spawn_phase1_sandbox, spawn_player_sprite_entity, spawn_shape_entity,
    spawn_sprite_entity, spawn_stress_test_cubes,
};
pub use streaming::{
    RuntimeStreamingManager, StreamingStepReport, bind_entity_assets_from_binding,
    bind_subtree_assets, release_entity_assets, retain_world_entities,
};
pub use ui_migration::{UiAssetMigrationError, UiAssetMigrator};
pub use upload_budget::{
    DEFAULT_BUFFER_TEXTURE_BUDGET_MS, DEFAULT_MAX_PIPELINES_PER_FRAME, StagedGpuUploadQueue,
    StagingAssetPins, UPLOAD_PROGRESS_END, UPLOAD_PROGRESS_START, UploadStepReport,
};
