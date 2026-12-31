// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side handlers for the `Export Project` window: world discovery, toolchain preflight
//! checks, async folder picking, output directory reveal, and export pipeline launch.

use crate::actions::dialogs::spawn_file_dialog;
use crate::session::EditorSession;
use ae_editor_ui::ui::iris_bridge::export_modal::{
    ExportToolchainSnapshot, ExportUiAction, ExportWorldOption,
};
use ae_export::{ExportProjectManifest, ExportRequest, ExportTarget, preflight_check};
use std::path::{Path, PathBuf};

/// Dispatches an [`ExportUiAction`] emitted by the Export Project window.
pub fn dispatch_export_action(engine: &mut EditorSession, action: ExportUiAction) {
    match action {
        ExportUiAction::Start { req, run_after } => start_project_export(engine, *req, run_after),
        ExportUiAction::Cancel => cancel_project_export(engine),
        ExportUiAction::CleanCache => clean_export_cache(engine),
        ExportUiAction::SavePreset => save_export_preset(engine),
        ExportUiAction::LoadPreset => load_export_preset(engine),
        ExportUiAction::PickOutputDir => pick_export_output_dir(engine),
        ExportUiAction::PickIconPath => pick_export_icon_path(engine),
        ExportUiAction::PickKeystorePath => pick_export_keystore_path(engine),
        ExportUiAction::GenerateKeystore => generate_android_keystore_action(engine),
        ExportUiAction::OpenOutputDir => open_export_output_dir(engine),
        ExportUiAction::RefreshEnvironment => refresh_export_environment(engine),
        ExportUiAction::SaveSceneManifest => {
            let root = engine.ui.export_modal_mut().project_root.clone();
            match engine
                .ui
                .export_modal_mut()
                .scene_manifest
                .save_atomic(&root)
            {
                Ok(()) => {
                    let modal = engine.ui.export_modal_mut();
                    modal.needs_env_refresh = true;
                    modal.needs_window_redraw = true;
                }
                Err(err) => {
                    let modal = engine.ui.export_modal_mut();
                    modal.scene_manifest.status_message = err;
                    modal.needs_window_redraw = true;
                }
            }
        }
        ExportUiAction::ReloadSceneManifest => {
            let root = engine.ui.export_modal_mut().project_root.clone();
            let modal = engine.ui.export_modal_mut();
            modal.scene_manifest.load_from_project_root(&root);
            modal.needs_window_redraw = true;
        }
    }
}

/// Discovers `.aeworld` files under `project_root` (up to 3 directory levels deep) and flags
/// the `aeon_project.json` entry world so the user can toggle bundled worlds cleanly.
#[must_use]
pub fn discover_project_worlds(project_root: &Path) -> Vec<ExportWorldOption> {
    let entry_norm = std::fs::read(project_root.join("aeon_project.json"))
        .ok()
        .and_then(|raw| serde_json::from_slice::<ExportProjectManifest>(&raw).ok())
        .map(|m| {
            m.entry_scene
                .replace('\\', "/")
                .trim_start_matches('/')
                .to_owned()
        });

    let mut found = Vec::new();
    let search_roots = [
        project_root.join("Worlds"),
        project_root.join("Scenes"),
        project_root.join("Content"),
    ];
    for root in search_roots {
        collect_aeworld_files(project_root, &root, 0, &mut found);
    }
    found.sort();
    found.dedup();

    found
        .into_iter()
        .map(|rel| {
            let norm = rel.to_string_lossy().replace('\\', "/");
            let is_entry = entry_norm
                .as_deref()
                .is_some_and(|e| e.eq_ignore_ascii_case(&norm));
            let label = if is_entry {
                format!("{norm} (Entry)")
            } else {
                norm
            };
            ExportWorldOption {
                path: rel,
                label,
                selected: is_entry,
                is_entry,
            }
        })
        .collect()
}

fn collect_aeworld_files(base: &Path, dir: &Path, depth: u8, out: &mut Vec<PathBuf>) {
    if depth > 3 || !dir.is_dir() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_aeworld_files(base, &path, depth + 1, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("aeworld"))
            && let Ok(rel) = path.strip_prefix(base)
        {
            out.push(rel.to_path_buf());
        }
    }
}

/// Refreshes cached preflight/toolchain status and discovered `.aeworld` list on demand.
pub fn refresh_export_environment(engine: &mut EditorSession) {
    let target = engine.ui.export_modal_mut().target;
    let project_root = engine.ui.export_modal_mut().project_root.clone();
    let preflight = preflight_check(target);
    let (sdk, ndk, java, gradle) = if target == ExportTarget::AndroidArm64 {
        let tc = ae_export::targets::android_toolchain::detect_android_toolchain();
        (
            tc.sdk_root.is_some(),
            tc.has_ndk_linker(),
            tc.java_home.is_some(),
            tc.gradle_bin.is_some(),
        )
    } else {
        (false, false, false, false)
    };
    let worlds = discover_project_worlds(&project_root);
    let modal = engine.ui.export_modal_mut();
    modal.toolchain = Some(ExportToolchainSnapshot {
        preflight,
        android_sdk_ready: sdk,
        android_ndk_ready: ndk,
        android_java_ready: java,
        android_gradle_ready: gradle,
    });
    modal.set_discovered_worlds(worlds);
    if !modal.scene_manifest.loaded {
        modal.scene_manifest.load_from_project_root(&project_root);
    } else {
        modal.scene_manifest.refresh_disk_checks(&project_root);
    }
    if !modal.preset_autoloaded {
        modal.preset_autoloaded = true;
        if let Ok(Some(preset)) = ae_export::load_export_preset(&project_root) {
            modal.apply_preset(&preset);
            modal.status_message = "Loaded settings from export_presets.json.".to_string();
        }
    }
}

/// Edge size in pixels for the cached `Export Project` app icon GPU preview texture.
pub const EXPORT_ICON_PREVIEW_SIZE: u32 = 64;

/// Cache key identifying the source image backing the Export window app icon thumbnail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportIconPreviewKey {
    /// Project root scanned for default `icon.png` candidates.
    pub project_root: PathBuf,
    /// Optional explicit PNG icon path override entered or picked by the user.
    pub explicit_icon: Option<PathBuf>,
}

/// Cached GPU texture view preventing per-frame PNG decoding or GPU uploads in the Export window.
#[derive(Default)]
pub struct ExportIconPreviewCache {
    key: Option<ExportIconPreviewKey>,
    view: Option<wgpu::TextureView>,
}

impl ExportIconPreviewCache {
    /// Releases the cached GPU texture view and invalidates the source key.
    pub fn clear(&mut self) {
        self.key = None;
        self.view = None;
    }

    /// Returns `true` without allocating when the cached preview matches the current inputs.
    #[must_use]
    pub fn is_cached(&self, project_root: &Path, explicit_icon_raw: &str) -> bool {
        let trimmed = explicit_icon_raw.trim();
        let explicit = (!trimmed.is_empty()).then(|| Path::new(trimmed));
        self.key.as_ref().is_some_and(|k| {
            k.project_root == project_root && k.explicit_icon.as_deref() == explicit
        })
    }
}

/// Resolves and resizes the app icon (or procedural fallback emblem) to [`EXPORT_ICON_PREVIEW_SIZE`].
pub fn decode_export_icon_preview_rgba(
    project_root: &Path,
    explicit_icon_raw: &str,
) -> Result<image::RgbaImage, String> {
    let trimmed = explicit_icon_raw.trim();
    let explicit = (!trimmed.is_empty()).then(|| Path::new(trimmed));
    let rgba = ae_export::targets::icon::resolve_app_icon_image(project_root, explicit)
        .map_err(|err| err.to_string())?;
    Ok(ae_export::targets::icon::resize_icon_square(
        &rgba,
        EXPORT_ICON_PREVIEW_SIZE,
    ))
}

/// Synchronizes the cached GPU preview texture for `App Icon (PNG)` on key changes only.
pub fn sync_export_icon_preview<'a>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    cache: &'a mut ExportIconPreviewCache,
    modal: &mut ae_editor_ui::ui::iris_bridge::export_modal::ExportDialogState,
) -> Option<&'a wgpu::TextureView> {
    if cache.is_cached(&modal.project_root, &modal.icon_path) {
        modal.has_icon_preview = cache.view.is_some();
        return cache.view.as_ref();
    }
    let trimmed = modal.icon_path.trim();
    cache.key = Some(ExportIconPreviewKey {
        project_root: modal.project_root.clone(),
        explicit_icon: (!trimmed.is_empty()).then(|| PathBuf::from(trimmed)),
    });
    match decode_export_icon_preview_rgba(&modal.project_root, &modal.icon_path) {
        Ok(img) => {
            let extent = wgpu::Extent3d {
                width: img.width(),
                height: img.height(),
                depth_or_array_layers: 1,
            };
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("ExportIconPreview"),
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                img.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * img.width()),
                    rows_per_image: Some(img.height()),
                },
                extent,
            );
            cache.view = Some(tex.create_view(&wgpu::TextureViewDescriptor::default()));
        }
        Err(err) => {
            log::warn!("Export app icon preview decode failed: {err}");
            cache.view = None;
        }
    }
    modal.has_icon_preview = cache.view.is_some();
    cache.view.as_ref()
}

/// Identifies which Export window path field receives an async OS file/folder picker result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportPickerKind {
    /// Destination directory containing `game.aepak` and staged runtime artifacts.
    OutputDir,
    /// Optional PNG application icon override path.
    IconPng,
    /// Android release signing keystore (`.jks` / `.keystore`).
    Keystore,
}

/// Spawns a non-blocking native OS folder picker to choose the export destination directory.
pub fn pick_export_output_dir(engine: &mut EditorSession) {
    spawn_file_dialog(&mut engine.host_io.export_folder_rx, || {
        #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
        {
            rfd::FileDialog::new()
                .set_title("Select Export Output Directory")
                .pick_folder()
                .map(|p| (ExportPickerKind::OutputDir, p))
        }
        #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
        {
            None
        }
    });
}

/// Spawns a non-blocking native OS file picker to choose a PNG app icon override.
pub fn pick_export_icon_path(engine: &mut EditorSession) {
    spawn_file_dialog(&mut engine.host_io.export_folder_rx, || {
        #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
        {
            rfd::FileDialog::new()
                .set_title("Select Application Icon (PNG)")
                .add_filter("PNG Image", &["png"])
                .pick_file()
                .map(|p| (ExportPickerKind::IconPng, p))
        }
        #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
        {
            None
        }
    });
}

/// Spawns a non-blocking native OS file picker to select an Android release keystore.
pub fn pick_export_keystore_path(engine: &mut EditorSession) {
    spawn_file_dialog(&mut engine.host_io.export_folder_rx, || {
        #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
        {
            rfd::FileDialog::new()
                .set_title("Select Android Signing Keystore")
                .add_filter("Keystore", &["jks", "keystore", "p12"])
                .pick_file()
                .map(|p| (ExportPickerKind::Keystore, p))
        }
        #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
        {
            None
        }
    });
}

/// Invokes JDK `keytool` to create a PKCS12 RSA-2048 keystore from the current Export form fields.
pub fn generate_android_keystore_action(engine: &mut EditorSession) {
    let modal = engine.ui.export_modal_mut();
    let ks_path = if modal.android_keystore_path.trim().is_empty() {
        modal.project_root.join("signing").join("release.jks")
    } else {
        PathBuf::from(modal.android_keystore_path.trim())
    };
    let alias = if modal.android_key_alias.trim().is_empty() {
        "release".to_string()
    } else {
        modal.android_key_alias.trim().to_string()
    };
    let common_name = if modal.app_name.trim().is_empty() {
        "Aeon Game".to_string()
    } else {
        modal.app_name.trim().to_string()
    };
    let password = modal.android_store_password.clone();
    match ae_export::generate_android_keystore(&ae_export::KeystoreGenRequest {
        output_path: &ks_path,
        alias: &alias,
        password: &password,
        common_name: &common_name,
        validity_days: 10_000,
    }) {
        Ok(()) => {
            modal.android_keystore_path = ks_path.to_string_lossy().into_owned();
            modal.android_key_alias = alias;
            modal.android_signing_enabled = true;
            modal.status_message = format!("Generated Android keystore at {}", ks_path.display());
            modal.needs_window_redraw = true;
        }
        Err(err) => modal.finish_error(&err.to_string()),
    }
}

/// Drains completed export file/folder picker dialogs and updates the matching form field.
pub fn poll_export_folder_dialogs(engine: &mut EditorSession) {
    let mut picked = None;
    engine
        .host_io
        .export_folder_rx
        .retain(|rx| match rx.try_recv() {
            Ok(item) => {
                picked = Some(item);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => false,
        });
    if let Some((kind, path)) = picked {
        let modal = engine.ui.export_modal_mut();
        let text = path.to_string_lossy().into_owned();
        match kind {
            ExportPickerKind::OutputDir => modal.output_dir = text,
            ExportPickerKind::IconPng => modal.icon_path = text,
            ExportPickerKind::Keystore => modal.android_keystore_path = text,
        }
        modal.needs_window_redraw = true;
    }
}

/// Opens the configured export output directory in the OS file explorer if it exists.
pub fn open_export_output_dir(engine: &mut EditorSession) {
    let raw = engine.ui.export_modal_mut().output_dir.trim().to_owned();
    if raw.is_empty() {
        engine
            .ui
            .export_modal_mut()
            .finish_error("Output directory is empty.");
        return;
    }
    let path = PathBuf::from(&raw);
    if !path.exists() {
        engine.ui.export_modal_mut().finish_error(&format!(
            "Output directory does not exist yet: {}",
            path.display()
        ));
        return;
    }
    if let Err(err) = ae_assets::file_ops::open_in_file_explorer(&path) {
        engine
            .ui
            .export_modal_mut()
            .finish_error(&format!("Failed to open {}: {err}", path.display()));
    }
}

/// Launches the background `ae_export` pipeline using user-selected worlds (falling back to the
/// currently open world when none are checked), supporting cancellation and optional auto-run.
pub fn start_project_export(engine: &mut EditorSession, req: ExportRequest, run_after: bool) {
    if engine.host_io.export_rx.is_some() {
        return;
    }
    let manifest_err = {
        let modal = engine.ui.export_modal_mut();
        if modal.scene_manifest.loaded
            && (!modal.scene_manifest.scenes.is_empty()
                || !modal.scene_manifest.entry_scene.trim().is_empty())
        {
            modal.scene_manifest.to_validated_manifest().err()
        } else {
            None
        }
    };
    if let Some(err) = manifest_err {
        let modal = engine.ui.export_modal_mut();
        modal.scene_manifest.status_message = err.clone();
        modal.finish_error(&err);
        modal.needs_window_redraw = true;
        return;
    }
    let mut resolved_req = req;
    resolved_req.selected_worlds =
        crate::actions::dispatcher::resolve_export_worlds(engine, resolved_req.selected_worlds);
    let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    engine.ui.export_modal_mut().begin(&resolved_req.output_dir);
    engine.host_io.export_cancel = Some(std::sync::Arc::clone(&cancel));
    engine.host_io.export_run_after = run_after;
    engine.host_io.export_rx = Some(ae_export::spawn_export_pipeline_cancellable(
        resolved_req,
        cancel,
    ));
}

/// Signals cooperative cancellation to the running export worker thread.
pub fn cancel_project_export(engine: &mut EditorSession) {
    if let Some(ref cancel) = engine.host_io.export_cancel {
        cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        let modal = engine.ui.export_modal_mut();
        modal.set_progress(modal.progress, "Cancelling export...");
    }
}

/// Deletes the target-specific `Intermediate/<target>` cook cache directory and reports status.
pub fn clean_export_cache(engine: &mut EditorSession) {
    let target = engine.ui.export_modal_mut().target;
    let project_root = engine.ui.export_modal_mut().project_root.clone();
    match ae_export::clean_intermediate_cache(&project_root, target) {
        Ok(true) => {
            engine.ui.export_modal_mut().status_message = format!(
                "Cleaned cook cache for {} (next export cooks fresh).",
                target.display_name()
            );
            engine.ui.export_modal_mut().needs_window_redraw = true;
        }
        Ok(false) => {
            engine.ui.export_modal_mut().status_message =
                "Cook cache is already empty.".to_string();
            engine.ui.export_modal_mut().needs_window_redraw = true;
        }
        Err(err) => engine
            .ui
            .export_modal_mut()
            .finish_error(&format!("Failed to clean cook cache: {err}")),
    }
}

/// Persists current Export window settings to `<project_root>/export_presets.json`.
pub fn save_export_preset(engine: &mut EditorSession) {
    let project_root = engine.ui.export_modal_mut().project_root.clone();
    let preset = match engine.ui.export_modal_mut().to_preset() {
        Ok(p) => p,
        Err(err) => {
            engine.ui.export_modal_mut().finish_error(&err);
            return;
        }
    };
    match ae_export::save_export_preset(&project_root, &preset) {
        Ok(path) => {
            engine.ui.export_modal_mut().status_message =
                format!("Saved preset to {}", path.display());
            engine.ui.export_modal_mut().needs_window_redraw = true;
        }
        Err(err) => engine
            .ui
            .export_modal_mut()
            .finish_error(&format!("Failed to save preset: {err}")),
    }
}

/// Reloads Export window settings from `<project_root>/export_presets.json`.
pub fn load_export_preset(engine: &mut EditorSession) {
    let project_root = engine.ui.export_modal_mut().project_root.clone();
    match ae_export::load_export_preset(&project_root) {
        Ok(Some(preset)) => {
            engine.ui.export_modal_mut().apply_preset(&preset);
            engine.ui.export_modal_mut().status_message =
                "Loaded settings from export_presets.json.".to_string();
        }
        Ok(None) => {
            engine.ui.export_modal_mut().status_message =
                "No export_presets.json found in project root.".to_string();
            engine.ui.export_modal_mut().needs_window_redraw = true;
        }
        Err(err) => engine
            .ui
            .export_modal_mut()
            .finish_error(&format!("Failed to load preset: {err}")),
    }
}

/// Spawns a freshly exported desktop executable detached in its output directory.
pub fn launch_exported_binary(outcome: &ae_export::ExportOutcome) -> Result<(), String> {
    let Some(ref exe) = outcome.executable_path else {
        return Err("No executable was built (enable Compile Standalone Binary).".to_string());
    };
    if exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("apk"))
    {
        return Err("Automatic launch is supported for desktop builds only.".to_string());
    }
    std::process::Command::new(exe)
        .current_dir(&outcome.output_dir)
        .args(["--pak", "game.aepak"])
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("Failed to launch {}: {err}", exe.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_discover_project_worlds_marks_entry_and_handles_missing_root() {
        let missing = Path::new("/tmp/aeon_nonexistent_export_root_987654");
        assert!(discover_project_worlds(missing).is_empty());

        let base = std::env::temp_dir().join("aeon_export_world_discovery_test");
        let _ = std::fs::remove_dir_all(&base);
        let worlds_dir = base.join("Worlds");
        std::fs::create_dir_all(&worlds_dir).expect("mkdir");
        std::fs::write(
            base.join("aeon_project.json"),
            r#"{"name":"Demo","entry_scene":"Worlds/main.aeworld","is_2d":false}"#,
        )
        .expect("manifest");
        std::fs::write(worlds_dir.join("main.aeworld"), b"").expect("main");
        std::fs::write(worlds_dir.join("bonus.aeworld"), b"").expect("bonus");
        std::fs::write(worlds_dir.join("notes.txt"), b"ignore").expect("ignore");

        let found = discover_project_worlds(&base);
        let _ = std::fs::remove_dir_all(&base);

        assert_eq!(found.len(), 2);
        let main = found
            .iter()
            .find(|w| w.path == Path::new("Worlds/main.aeworld"))
            .expect("main entry");
        assert!(main.is_entry && main.selected);
        let bonus = found
            .iter()
            .find(|w| w.path == Path::new("Worlds/bonus.aeworld"))
            .expect("bonus entry");
        assert!(!bonus.is_entry && !bonus.selected);
    }

    #[test]
    fn test_decode_export_icon_preview_fallback_custom_and_corrupt_png() {
        let base = std::env::temp_dir().join("aeon_export_icon_preview_test");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("mkdir");

        // Fallback emblem when no project icon or explicit path is provided.
        let fallback = decode_export_icon_preview_rgba(&base, "").expect("fallback icon");
        assert_eq!(
            fallback.dimensions(),
            (EXPORT_ICON_PREVIEW_SIZE, EXPORT_ICON_PREVIEW_SIZE)
        );

        // Explicit valid PNG overrides fallback emblem colors.
        let valid_png = base.join("custom.png");
        let solid = image::RgbaImage::from_pixel(16, 16, [255, 0, 128, 255].into());
        solid.save(&valid_png).expect("save custom png");
        let decoded = decode_export_icon_preview_rgba(&base, "custom.png").expect("custom icon");
        assert_eq!(
            decoded.dimensions(),
            (EXPORT_ICON_PREVIEW_SIZE, EXPORT_ICON_PREVIEW_SIZE)
        );
        assert_eq!(decoded.get_pixel(32, 32).0, [255, 0, 128, 255]);

        // Corrupt PNG must fail cleanly instead of panicking.
        let bad_png = base.join("corrupt.png");
        std::fs::write(&bad_png, b"not a valid png").expect("write corrupt png");
        assert!(decode_export_icon_preview_rgba(&base, "corrupt.png").is_err());

        // Cache key matcher handles whitespace trimming and invalidation.
        let cache = ExportIconPreviewCache {
            key: Some(ExportIconPreviewKey {
                project_root: base.clone(),
                explicit_icon: Some(PathBuf::from("custom.png")),
            }),
            view: None,
        };
        assert!(cache.is_cached(&base, "  custom.png  "));
        assert!(!cache.is_cached(&base, "other.png"));
        assert!(!cache.is_cached(&base, ""));

        let _ = std::fs::remove_dir_all(&base);
    }
}
