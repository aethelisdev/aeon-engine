// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned text UI asset I/O (`.aeuitree`, `.aeuistyle`, `.aeuitheme`, `.aeuiloc`,
//! `.aeuitemplate`), external vector design/PSD/SVG/animation importers, and cross-asset
//! usage dependency scanning.

pub mod bake;
pub mod design_import;
pub mod io;
pub mod loc_pipeline;
pub mod locale_override;
pub mod migration;
pub mod psd_import;
pub mod svg_import;
mod svg_transform;
pub mod vector_anim_import;

pub use bake::{
    FontSubsetSpec, PackedUiAtlas, UiAtlasInput, UiAtlasManifest, UiAtlasRegion,
    bake_alpha_hit_mask_bytes, collect_font_subset_from_locales, collect_font_subset_from_texts,
    pack_static_ui_atlas,
};
pub use design_import::{
    DesignAutoLayout, DesignComponentSet, DesignComponentVariant, DesignConstraintAxis,
    DesignConstraints, DesignDocument, DesignFrameNode, DesignLayoutDirection, DesignVariable,
    DesignVariableValue, ImportedUiDesignBundle, MAX_DESIGN_NODE_DEPTH,
    import_vector_design_document, import_vector_design_file, import_vector_design_json,
    stable_design_id, write_imported_design_bundle,
};
pub use io::{
    UiTreeAsset, discover_ui_assets, load_ui_bindings, load_ui_locale_table, load_ui_style_sheet,
    load_ui_template, load_ui_theme, load_ui_tree, save_ui_bindings, save_ui_locale_table,
    save_ui_style_sheet, save_ui_template, save_ui_theme, save_ui_tree,
};
pub use loc_pipeline::{
    LocaleExchangeFormat, export_locale_csv, export_locale_po, export_locale_xliff,
    import_locale_csv, import_locale_po, import_locale_xliff,
};
pub use locale_override::{LocaleAssetOverride, LocaleAssetOverrideTable};
pub use migration::{UiAssetMigrationError, UiAssetMigrator};
pub use psd_import::{
    ImportedPsdTree, PsdBlendRanges, PsdLayerMeta, PsdLayerPixels, PsdMaskBitmap, PsdMaskData,
    decode_packbits_rle, import_psd_bytes, import_psd_file,
};
pub use svg_import::{
    ImportedSvgCanvas, MAX_SVG_IMPORT_SHAPES, import_svg_file, import_svg_to_vector_canvas,
};
pub use vector_anim_import::{
    UiAssetUsageGraph, VectorKeyframeDocument, VectorKeyframeJson, VectorTrackJson,
    encode_vector_state_machine_bytes, import_vector_keyframes_json,
    import_vector_state_machine_bytes, scan_ui_asset_usage_graph,
};
