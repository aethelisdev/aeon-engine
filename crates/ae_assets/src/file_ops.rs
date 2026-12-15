// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe File & Directory Operations Module.
//!
//! Provides directory creation, asset renaming, secure deletion, and path migration
//! with cross-platform desktop integration and error isolation.

use std::path::{Path, PathBuf};

/// Creates a new subfolder under the specified parent directory.
pub fn create_subfolder(parent: &Path, name: &str) -> std::io::Result<PathBuf> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Folder name cannot be empty",
        ));
    }

    let target_dir = parent.join(clean_name);
    std::fs::create_dir_all(&target_dir)?;
    log::info!("📁 Created folder: {}", target_dir.display());
    Ok(target_dir)
}

/// Renames a file or directory on disk to a new name.
///
/// Preserves the original file extension if renaming a file and the extension is omitted.
pub fn rename_asset_or_folder(target: &Path, new_name: &str) -> std::io::Result<PathBuf> {
    let clean_name = new_name.trim();
    if clean_name.is_empty() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Target name cannot be empty",
        ));
    }

    let parent = target.parent().unwrap_or_else(|| Path::new("assets"));
    let final_name = if target.is_file() && !clean_name.contains('.') {
        if let Some(ext) = target.extension().and_then(|e| e.to_str()) {
            format!("{}.{}", clean_name, ext)
        } else {
            clean_name.to_string()
        }
    } else {
        clean_name.to_string()
    };

    let new_path = parent.join(final_name);
    std::fs::rename(target, &new_path)?;
    log::info!(
        "🔄 Renamed '{}' -> '{}'",
        target.display(),
        new_path.display()
    );
    Ok(new_path)
}

/// Deletes a file or directory from the file system.
///
/// Directories are removed recursively.
pub fn delete_asset_or_folder(target: &Path) -> std::io::Result<()> {
    if target.is_dir() {
        std::fs::remove_dir_all(target)?;
        log::info!("🗑️ Removed directory: {}", target.display());
    } else if target.is_file() {
        std::fs::remove_file(target)?;
        log::info!("🗑️ Removed file: {}", target.display());
    }
    Ok(())
}

/// Moves a file or directory into a destination directory.
pub fn move_asset(source: &Path, destination_dir: &Path) -> std::io::Result<PathBuf> {
    let file_name = source.file_name().ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid source path")
    })?;
    let target_path = destination_dir.join(file_name);
    std::fs::rename(source, &target_path)?;
    log::info!(
        "📦 Moved '{}' -> '{}'",
        source.display(),
        target_path.display()
    );
    Ok(target_path)
}

/// Opens the specified file or folder in the operating system's native file explorer.
pub fn open_in_file_explorer(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(path.to_string_lossy().as_ref())
            .spawn()?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path.to_string_lossy().as_ref())
            .spawn()?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(path.to_string_lossy().as_ref())
            .spawn()?;
    }
    let _ = path;
    Ok(())
}

/// Sanitizes an asset stem by stripping an optional matching `ext_dot` suffix and rejecting
/// empty names, slashes, path traversal (`..`), and non-ASCII-safe characters.
fn normalize_asset_stem(raw_name: &str, ext_dot: &str) -> Result<String, String> {
    let trimmed = raw_name.trim();
    let stripped = trimmed.strip_suffix(ext_dot).unwrap_or(trimmed).trim();
    if stripped.is_empty()
        || stripped.contains('/')
        || stripped.contains('\\')
        || stripped.contains("..")
        || !stripped
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.')
    {
        return Err(format!(
            "Invalid asset name '{raw_name}': use alphanumeric ASCII characters, '_', or '-'"
        ));
    }
    Ok(stripped.to_owned())
}

/// Creates a starter shared [`ae_plugin_api::ScriptDataAsset`] JSON file (`<name>.aedata`)
/// inside `folder`, validating the target name and refusing to overwrite an existing file.
///
/// # Errors
/// Returns an error description when `raw_name` is invalid, `target` escapes via `..`,
/// the `.aedata` file already exists, or disk I/O fails.
pub fn create_script_data_asset(folder: &Path, raw_name: &str) -> Result<PathBuf, String> {
    if folder
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!(
            "Refusing path traversal in target directory '{}'",
            folder.display()
        ));
    }
    let stem = normalize_asset_stem(raw_name, ".aedata")?;
    std::fs::create_dir_all(folder)
        .map_err(|err| format!("Failed creating '{}': {err}", folder.display()))?;
    let target = folder.join(format!("{stem}.aedata"));
    if target.exists() {
        return Err(format!(
            "Script data asset already exists: {}",
            target.display()
        ));
    }
    let starter = ae_plugin_api::ScriptDataAsset::new(&stem);
    let encoded = ae_world::encode_script_data_json_pretty(&starter)
        .map_err(|err| format!("Failed serializing .aedata asset: {err}"))?;
    std::fs::write(&target, encoded)
        .map_err(|err| format!("Failed writing '{}': {err}", target.display()))?;
    log::info!("Created script data asset: {}", target.display());
    Ok(target)
}

/// Validates and persists an edited [`ae_plugin_api::ScriptDataAsset`] back to `target` in
/// pretty-printed JSON format, refusing parent-directory path traversal.
///
/// # Errors
/// Returns a descriptive error string when path validation, asset schema validation (such as
/// empty `schema_name`/keys or `NaN` floats), serialization, or disk writing fails.
pub fn save_script_data_asset(
    target: &Path,
    asset: &ae_plugin_api::ScriptDataAsset,
) -> Result<(), String> {
    if target
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(format!(
            "Refusing path traversal in target path '{}'",
            target.display()
        ));
    }
    asset
        .validate()
        .map_err(|err| format!("Invalid .aedata schema: {err}"))?;
    let encoded = ae_world::encode_script_data_json_pretty(asset)
        .map_err(|err| format!("Failed serializing .aedata asset: {err}"))?;
    std::fs::write(target, encoded)
        .map_err(|err| format!("Failed writing '{}': {err}", target.display()))?;
    log::info!("Saved script data asset: {}", target.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_rename_move_delete_cycle() {
        let root = std::env::temp_dir().join(format!("ae_assets_fileops_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let sub = create_subfolder(&root, "models").expect("create subfolder");
        assert!(sub.is_dir());

        let file = sub.join("hero.glb");
        std::fs::write(&file, b"glb").expect("write dummy asset");

        let renamed = rename_asset_or_folder(&file, "knight").expect("rename preserving extension");
        assert_eq!(
            renamed.file_name().and_then(|n| n.to_str()),
            Some("knight.glb")
        );
        assert!(renamed.is_file());

        let dst = create_subfolder(&root, "archive").expect("create archive subfolder");
        let moved = move_asset(&renamed, &dst).expect("move asset");
        assert!(moved.is_file());
        assert!(!renamed.exists());

        delete_asset_or_folder(&root).expect("delete root directory");
        assert!(!root.exists());
    }

    #[test]
    fn test_create_script_data_asset_validates_writes_and_prevents_overwrite() {
        let root = std::env::temp_dir().join(format!("ae_assets_aedata_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);

        // Negative cases: empty, invalid chars, and path traversal rejected.
        assert!(create_script_data_asset(&root, "").is_err());
        assert!(create_script_data_asset(&root, "../evil").is_err());
        assert!(create_script_data_asset(Path::new("../outside"), "hero").is_err());

        let created =
            create_script_data_asset(&root, "enemy_stats.aedata").expect("create valid .aedata");
        assert_eq!(
            created.file_name().and_then(|n| n.to_str()),
            Some("enemy_stats.aedata")
        );
        let raw = std::fs::read(&created).expect("read written .aedata");
        let parsed = ae_world::decode_script_data_auto(&raw).expect("valid .aedata JSON");
        assert_eq!(parsed.schema_name, "enemy_stats");

        // Second creation with same name must not silently overwrite existing data.
        assert!(create_script_data_asset(&root, "enemy_stats").is_err());

        // Saving edited .aedata preserves schema & rejects invalid NaN / traversal paths.
        let mut updated = parsed;
        updated
            .fields
            .insert("damage".to_owned(), ae_plugin_api::ScriptDataValue::Int(45));
        save_script_data_asset(&created, &updated).expect("save valid .aedata");
        let reloaded = ae_world::decode_script_data_auto(
            &std::fs::read(&created).expect("re-read saved .aedata"),
        )
        .expect("decode saved .aedata");
        assert_eq!(
            reloaded.fields.get("damage"),
            Some(&ae_plugin_api::ScriptDataValue::Int(45))
        );

        let mut invalid = updated.clone();
        invalid.fields.insert(
            "broken".to_owned(),
            ae_plugin_api::ScriptDataValue::Float(f32::NAN),
        );
        assert!(save_script_data_asset(&created, &invalid).is_err());
        assert!(save_script_data_asset(Path::new("../evil.aedata"), &updated).is_err());

        let _ = delete_asset_or_folder(&root);
    }
}
