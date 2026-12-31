// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Aeon Engine Asset Subsystem — headless content discovery, disk operations,
//! external asset ingestion, CPU thumbnail rasterization, and background parsing pipelines.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used))]
#![deny(clippy::allow_attributes)]

pub mod clip_import;
pub mod file_ops;
pub mod ingestion;
pub mod pipeline;
pub mod scanner;
pub mod scene_assets;
pub mod scene_preload;
pub mod sprite_outline;
pub mod thumbnails;
pub mod types;
pub mod ui_assets;
pub mod vfs_world;

pub use clip_import::{
    GltfClipImportOptions, ImportedClipResult, ImportedGltfAnimationBundle,
    import_gltf_clips_from_bytes, import_gltf_clips_from_file, process_parsed_gltf_clips,
    spawn_gltf_clip_import, write_imported_aeanim_clips,
};
pub use ingestion::{import_asset_path, import_dropped_paths};
pub use pipeline::{
    AsyncImportResult, ImportAssetKind, resolve_fbx2gltf_tool_path, spawn_fbx_import,
    spawn_gltf_import, validate_asset_drop_for_dimension,
};
pub use scene_assets::{
    ParsedTextureEntry, ParsedTextureItem, PendingSceneData, SceneAssetParseRequest,
    SceneAssetPathSet, collect_scene_asset_path_set, collect_scene_asset_paths,
    spawn_scene_asset_parse,
};
pub use scene_preload::{
    DecodedModelPayload, DecodedScenePayload, DecodedTexturePayload, DecodedVfsModel,
    DecodedVfsShader, DecodedVfsTexture, MAX_PRELOAD_SHADER_BYTES, PreloadPhase, PreloadProgress,
    ScenePreloadHandle, VfsScenePreloadRequest, extract_scene_environment_from_records,
    spawn_vfs_scene_preload,
};
pub use sprite_outline::{
    SpriteOutlineConfig, build_sprite_outline_shape, extract_sprite_alpha_outlines,
    extract_sprite_alpha_outlines_from_file, simplify_closed_ring_dp,
};
pub use types::{
    AssetBrowserState, AssetCategory, AssetDragPayload, AssetItem, AssetSource, AssetViewMode,
    RenamingState,
};
pub use ui_assets::{
    DesignAutoLayout, DesignComponentSet, DesignComponentVariant, DesignConstraintAxis,
    DesignConstraints, DesignDocument, DesignFrameNode, DesignLayoutDirection, DesignVariable,
    DesignVariableValue, FontSubsetSpec, ImportedPsdTree, ImportedSvgCanvas,
    ImportedUiDesignBundle, LocaleAssetOverride, LocaleAssetOverrideTable, LocaleExchangeFormat,
    MAX_DESIGN_NODE_DEPTH, MAX_SVG_IMPORT_SHAPES, PackedUiAtlas, PsdBlendRanges, PsdLayerMeta,
    PsdLayerPixels, PsdMaskBitmap, PsdMaskData, UiAssetMigrationError, UiAssetMigrator,
    UiAssetUsageGraph, UiAtlasInput, UiAtlasManifest, UiAtlasRegion, UiTreeAsset,
    VectorKeyframeDocument, VectorKeyframeJson, VectorTrackJson, bake_alpha_hit_mask_bytes,
    collect_font_subset_from_locales, collect_font_subset_from_texts, decode_packbits_rle,
    discover_ui_assets, encode_vector_state_machine_bytes, export_locale_csv, export_locale_po,
    export_locale_xliff, import_locale_csv, import_locale_po, import_locale_xliff,
    import_psd_bytes, import_psd_file, import_svg_file, import_svg_to_vector_canvas,
    import_vector_design_document, import_vector_design_file, import_vector_design_json,
    import_vector_keyframes_json, import_vector_state_machine_bytes, load_ui_locale_table,
    load_ui_style_sheet, load_ui_template, load_ui_theme, load_ui_tree, pack_static_ui_atlas,
    save_ui_locale_table, save_ui_style_sheet, save_ui_template, save_ui_theme, save_ui_tree,
    scan_ui_asset_usage_graph, stable_design_id, write_imported_design_bundle,
};
pub use vfs_world::{
    MAX_SCENE_ENTITIES, MAX_SCENE_FILE_SIZE, decode_world_document_from_vfs,
    decode_world_document_from_vfs_cancellable,
};
