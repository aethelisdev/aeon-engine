// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Canonical manifest filename stored at the root of every Aeon Engine project.
pub const PROJECT_MANIFEST_FILENAME: &str = "aeon_project.json";

/// Project configuration file stored in the root of every Aeon Engine project as `aeon_project.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectConfig {
    /// Human-readable project display name.
    pub name: String,

    /// Absolute filesystem path to the project root directory.
    pub path: String,

    /// Active dimension mode: `"2D"` or `"3D"`.
    pub dimension_mode: String,

    /// Engine version compatibility identifier (e.g., `"0.10.0"`).
    pub engine_version: String,

    /// Initial world manifest path relative to the project root (e.g., `"Worlds/MainWorld/world.aeworld"`).
    pub entry_scene: String,

    /// UNIX timestamp of the most recent access in seconds.
    pub last_opened: u64,
}

impl ProjectConfig {
    /// Returns whether the project manifest (`aeon_project.json`) currently exists on disk.
    #[must_use]
    pub fn exists_on_disk(&self) -> bool {
        !self.path.trim().is_empty()
            && Path::new(&self.path)
                .join(PROJECT_MANIFEST_FILENAME)
                .is_file()
    }
}

impl Default for ProjectConfig {
    fn default() -> Self {
        Self {
            name: "New Aeon Project".to_string(),
            path: String::new(),
            dimension_mode: "3D".to_string(),
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            entry_scene: ae_world::ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL.to_string(),
            last_opened: current_unix_secs(),
        }
    }
}

/// Returns the current UNIX timestamp in seconds, falling back to `0` if the system clock precedes epoch.
#[must_use]
pub fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formats a UNIX timestamp into a concise relative age label (e.g., `"Just now"`, `"5m ago"`, `"3d ago"`).
///
/// Pure and deterministic for straightforward unit testing.
#[must_use]
pub fn format_relative_age(last_opened: u64, now: u64) -> String {
    if last_opened == 0 {
        return "Unknown".to_string();
    }
    let elapsed = now.saturating_sub(last_opened);
    if elapsed < 60 {
        "Just now".to_string()
    } else if elapsed < 3_600 {
        format!("{}m ago", elapsed / 60)
    } else if elapsed < 86_400 {
        format!("{}h ago", elapsed / 3_600)
    } else if elapsed < 604_800 {
        format!("{}d ago", elapsed / 86_400)
    } else if elapsed < 2_592_000 {
        format!("{}w ago", elapsed / 604_800)
    } else if elapsed < 31_536_000 {
        format!("{}mo ago", elapsed / 2_592_000)
    } else {
        format!("{}y ago", elapsed / 31_536_000)
    }
}

/// Validates a new project name and parent directory before creating files on disk.
///
/// Rejects empty names, path traversal or separator characters, missing parent directories,
/// and targets that already contain an `aeon_project.json` manifest or collide with a file.
pub fn validate_new_project_form(name: &str, parent_dir: &Path) -> Result<PathBuf, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Project name cannot be empty.".to_string());
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('\0')
    {
        return Err("Project name contains invalid path characters.".to_string());
    }
    if parent_dir.as_os_str().is_empty() {
        return Err("Project location cannot be empty.".to_string());
    }
    if !parent_dir.is_dir() {
        return Err(format!(
            "Location does not exist or is not a folder: {}",
            parent_dir.display()
        ));
    }
    let target = parent_dir.join(trimmed);
    if target.is_file() {
        return Err("A file with that name already exists at this location.".to_string());
    }
    if target.join(PROJECT_MANIFEST_FILENAME).exists() {
        return Err("An Aeon project already exists at this location.".to_string());
    }
    Ok(target)
}

/// Loads and validates an existing `aeon_project.json` manifest from the given project directory.
///
/// Ensures the returned [`ProjectConfig::path`] points to `dir` so relocated projects remain launchable.
pub fn load_project_config(dir: &Path) -> Result<ProjectConfig, String> {
    let manifest_path = dir.join(PROJECT_MANIFEST_FILENAME);
    if !manifest_path.is_file() {
        return Err(format!(
            "Selected folder is not an Aeon project (missing {PROJECT_MANIFEST_FILENAME})."
        ));
    }
    let content = fs::read_to_string(&manifest_path)
        .map_err(|e| format!("Failed to read {PROJECT_MANIFEST_FILENAME}: {e}"))?;
    let mut config: ProjectConfig = serde_json::from_str(&content)
        .map_err(|e| format!("Invalid {PROJECT_MANIFEST_FILENAME}: {e}"))?;
    if config.name.trim().is_empty() {
        config.name = dir.file_name().map_or_else(
            || "Project".to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
    }
    config.path = dir.to_string_lossy().into_owned();
    if !config.dimension_mode.eq_ignore_ascii_case("2D")
        && !config.dimension_mode.eq_ignore_ascii_case("3D")
    {
        config.dimension_mode = "3D".to_string();
    }
    Ok(config)
}

/// Opens the specified directory in the host operating system's default file manager.
pub fn open_in_file_manager(path: &Path) -> std::io::Result<()> {
    if !path.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Folder does not exist: {}", path.display()),
        ));
    }

    #[cfg(target_os = "windows")]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");

    cmd.arg(path).spawn().map(|_| ())
}

/// Registry managing recent projects and disk persistence.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProjectRegistry {
    /// List of known recent projects, sorted by most recently opened.
    pub recent_projects: Vec<ProjectConfig>,
}

impl ProjectRegistry {
    /// Canonical storage path for recent projects registry: `~/.config/aeon_engine/recent_projects.json`.
    pub fn config_path() -> PathBuf {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(home)
            .join(".config")
            .join("aeon_engine")
            .join("recent_projects.json")
    }

    /// Loads the project registry from an explicit file path, returning an empty default if absent or malformed.
    pub fn load_from_path(path: &Path) -> Self {
        if let Ok(content) = fs::read_to_string(path)
            && let Ok(registry) = serde_json::from_str::<Self>(&content)
        {
            return registry;
        }
        Self::default()
    }

    /// Persists the project registry to an explicit file path, creating parent directories if needed.
    pub fn save_to_path(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    /// Loads the project registry from the canonical user config path or returns an empty default.
    pub fn load_from_disk() -> Self {
        Self::load_from_path(&Self::config_path())
    }

    /// Persists the project registry to the canonical user config path.
    pub fn save_to_disk(&self) {
        self.save_to_path(&Self::config_path());
    }

    /// Adds a project or moves it to the top with a refreshed timestamp without touching the filesystem.
    pub fn add_or_touch_in_memory(&mut self, mut config: ProjectConfig, now: u64) {
        config.last_opened = now;
        self.recent_projects.retain(|p| p.path != config.path);
        self.recent_projects.insert(0, config);
    }

    /// Removes a project entry from memory by path without touching the filesystem.
    pub fn remove_in_memory(&mut self, path: &str) {
        self.recent_projects.retain(|p| p.path != path);
    }

    /// Adds a project or updates its last opened timestamp, keeping the list sorted and persisting to disk.
    pub fn add_or_touch(&mut self, config: ProjectConfig) {
        self.add_or_touch_in_memory(config, current_unix_secs());
        self.save_to_disk();
    }

    /// Removes a project from the recent projects list by path and persists the update to disk.
    pub fn remove(&mut self, path: &str) {
        self.remove_in_memory(path);
        self.save_to_disk();
    }

    /// Initializes a modular project directory tree on disk with `aeon_project.json`.
    ///
    /// Creates `Config/`, `Content/`, `Worlds/MainWorld/{world.aeworld, cells/}`,
    /// `Intermediate/`, and `Saved/{Autosaves, Logs, SaveGames}/`.
    pub fn create_project(
        name: &str,
        parent_dir: &Path,
        dimension_mode: &str,
    ) -> std::io::Result<ProjectConfig> {
        let project_dir =
            validate_new_project_form(name, parent_dir).map_err(std::io::Error::other)?;
        let sanitized_name = name.trim();
        let layout = ae_world::ProjectWorkspaceLayout::new(&project_dir);
        layout.ensure_directories().map_err(std::io::Error::other)?;

        let is_2d = dimension_mode.trim().eq_ignore_ascii_case("2D");
        let entry_scene = ae_world::ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL.to_string();
        let main_world_dir = layout.world_dir("MainWorld");
        let manifest_path = main_world_dir.join(ae_world::WORLD_MANIFEST_FILENAME);
        if !manifest_path.exists() {
            let mut guid_gen = ae_world::GuidGenerator::new();
            let world_doc = ae_world::WorldDocument::new(guid_gen.next_entity_guid(), is_2d, 128.0);
            world_doc
                .save_partitioned_dir(&main_world_dir, None)
                .map_err(std::io::Error::other)?;
        }

        let config = ProjectConfig {
            name: sanitized_name.to_string(),
            path: project_dir.to_string_lossy().to_string(),
            dimension_mode: if is_2d {
                "2D".to_string()
            } else {
                "3D".to_string()
            },
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            entry_scene,
            last_opened: current_unix_secs(),
        };

        let config_json = serde_json::to_string_pretty(&config)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;

        fs::write(project_dir.join(PROJECT_MANIFEST_FILENAME), config_json)?;

        Ok(config)
    }
}
