# Aeon Assets

Headless asset directory scanning, safe file operations, external asset ingestion, UI text asset loading, CPU thumbnail rasterization, and background `rayon` parsing pipelines.

## Scope
- **In scope**: Workspace content discovery (`scanner`), `import_asset_path` / `import_dropped_paths`, glTF/`FBX2glTF` background tasks, first-class glTF → `.aeanim` clip import (`clip_import`), `.aeworld` scene loading, and `ui_assets/` (`.aeuitree`/`.aeuistyle`/`.aeuitheme`/`.aeuiloc`/`.aeuitemplate` disk I/O in `io`, external vector UI design JSON import in `design_import`, binary PSD import in `psd_import`, safe SVG → `UiVectorCanvas` import in `svg_import`, vector keyframe/state-machine importers and UI asset usage graph in `vector_anim_import`, CSV/PO/XLIFF 1.2 localization interchange in `loc_pipeline`, BCP-47 `LocaleAssetOverrideTable` resolution in `locale_override`, and offline static UI atlas packing, Unicode font subsetting specs, and `.hitmask` encoding in `bake`).
- **Out of scope**: `irisui` UI panels, `winit` windowing, `rfd` dialogs, and editor undo history.
