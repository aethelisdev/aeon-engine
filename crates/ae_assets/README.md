# Aeon Assets

Headless asset directory scanning, safe file operations, external asset ingestion, UI text asset loading, CPU thumbnail rasterization, and background `rayon` parsing pipelines.

## Scope
- **In scope**: Workspace content discovery (`scanner`), `import_asset_path` / `import_dropped_paths`, glTF/`FBX2glTF` background tasks, first-class glTF → `.aeanim` clip import (`clip_import`), `.aeworld` scene loading, and `.aeuistyle`/`.aeuitheme`/`.aeuiloc`/`.aeuitemplate` disk I/O (`ui_assets`).
- **Out of scope**: `irisui` UI panels, `winit` windowing, `rfd` dialogs, and editor undo history.
