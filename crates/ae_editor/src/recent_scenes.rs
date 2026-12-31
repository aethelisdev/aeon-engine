// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Most-recently-used (MRU) scene list persisted per project under `Saved/recent_scenes.json`.
//!
//! Pre-formats menu labels (`"{name} (from {folder})"` or `"Missing or broken path ({path})"`)
//! at mutation/load time so the top menubar renders with zero per-frame string formatting.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Maximum number of recent scenes retained in MRU order.
pub const MAX_RECENT_SCENES: usize = 12;

/// Relative path under a project root where recent scene history is persisted.
pub const RECENT_SCENES_REL_PATH: &str = "Saved/recent_scenes.json";

/// Single entry displayed inside the `File -> Open Recent Scene` submenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentSceneEntry {
    /// Clean scene display name (alias or derived from path).
    pub name: String,
    /// Parent folder label displayed in parentheses (e.g. `Worlds`, `Scenes`).
    pub folder_label: String,
    /// Target `.aeworld` path passed to `LoadSceneFromPath`.
    pub path: PathBuf,
    /// Whether the target `.aeworld` file currently exists on disk.
    pub exists: bool,
    /// Pre-formatted menubar label (`"{name} (from {folder})"` or `"Missing or broken path (...)"`).
    pub menu_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedRecentScene {
    #[serde(default)]
    name: String,
    path: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PersistedRecentScenes {
    #[serde(default)]
    entries: Vec<PersistedRecentScene>,
}

fn derive_scene_name(path: &Path) -> String {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty());
    match stem {
        Some(s) if s.eq_ignore_ascii_case("world") => path
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(s)
            .to_owned(),
        Some(s) => s.to_owned(),
        None => path.to_string_lossy().into_owned(),
    }
}

fn derive_folder_label(path: &Path) -> String {
    let stem_is_world = path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("world"));
    let folder_path = if stem_is_world {
        path.parent().and_then(Path::parent)
    } else {
        path.parent()
    };
    folder_path
        .and_then(Path::file_name)
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("Project")
        .to_owned()
}

fn build_entry(name_override: Option<&str>, path: PathBuf) -> RecentSceneEntry {
    let exists = path.is_file();
    let name = name_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| derive_scene_name(&path), str::to_owned);
    let folder_label = derive_folder_label(&path);
    let menu_label = if exists {
        format!("{name} (from {folder_label})")
    } else {
        format!("Missing or broken path ({})", path.to_string_lossy())
    };
    RecentSceneEntry {
        name,
        folder_label,
        path,
        exists,
        menu_label,
    }
}

fn normalize_key(path: &Path) -> String {
    let norm = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    norm.to_string_lossy().replace('\\', "/").to_lowercase()
}

/// Authoritative editor MRU recent-scenes registry owned by `EditorState`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecentScenesState {
    entries: Vec<RecentSceneEntry>,
}

impl RecentScenesState {
    /// Returns the ordered list of recent scenes (most recent first).
    #[inline]
    #[must_use]
    pub fn entries(&self) -> &[RecentSceneEntry] {
        &self.entries
    }

    /// Returns `true` when no recent scene entries are recorded.
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Records `path` as the most-recently-used scene, deduplicating by canonical path and
    /// enforcing [`MAX_RECENT_SCENES`].
    pub fn record_path(&mut self, path: &Path, name_override: Option<&str>) {
        if path.as_os_str().is_empty() {
            return;
        }
        let stored = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let key = normalize_key(&stored);
        self.entries.retain(|e| normalize_key(&e.path) != key);
        self.entries.insert(0, build_entry(name_override, stored));
        self.entries.truncate(MAX_RECENT_SCENES);
    }

    /// Removes all recorded recent scene entries.
    pub fn clear(&mut self) {
        self.entries.clear();
    }

    /// Refreshes disk existence flags and pre-formatted menu labels for every entry.
    pub fn refresh_status(&mut self) {
        for entry in &mut self.entries {
            *entry = build_entry(Some(&entry.name), entry.path.clone());
        }
    }

    /// Loads `Saved/recent_scenes.json` from `project_root` (ignoring missing or malformed JSON)
    /// and appends any registered `manifest_scenes` (`(name, relative_path)`) not already present.
    pub fn load_for_project(&mut self, project_root: &Path, manifest_scenes: &[(&str, &str)]) {
        self.entries.clear();
        let file_path = project_root.join(RECENT_SCENES_REL_PATH);
        if let Ok(bytes) = std::fs::read(&file_path)
            && let Ok(parsed) = serde_json::from_slice::<PersistedRecentScenes>(&bytes)
        {
            for item in parsed.entries {
                if self.entries.len() >= MAX_RECENT_SCENES {
                    break;
                }
                let trimmed = item.path.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let candidate = PathBuf::from(trimmed);
                let resolved = if candidate.is_absolute() {
                    candidate
                } else {
                    project_root.join(candidate)
                };
                let key = normalize_key(&resolved);
                if self.entries.iter().any(|e| normalize_key(&e.path) == key) {
                    continue;
                }
                let name_opt = (!item.name.trim().is_empty()).then_some(item.name.as_str());
                self.entries.push(build_entry(name_opt, resolved));
            }
        }
        for &(name, rel_path) in manifest_scenes {
            if self.entries.len() >= MAX_RECENT_SCENES {
                break;
            }
            let trimmed = rel_path.trim();
            if trimmed.is_empty() {
                continue;
            }
            let full = project_root.join(trimmed);
            let stored = std::fs::canonicalize(&full).unwrap_or(full);
            let key = normalize_key(&stored);
            if self.entries.iter().any(|e| normalize_key(&e.path) == key) {
                continue;
            }
            self.entries.push(build_entry(Some(name), stored));
        }
    }

    /// Atomically writes recent scene history to `project_root/Saved/recent_scenes.json`.
    ///
    /// # Errors
    /// Returns an error string when directory creation, serialization, or atomic rename fails.
    pub fn save_for_project(&self, project_root: &Path) -> Result<(), String> {
        let target = project_root.join(RECENT_SCENES_REL_PATH);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let payload = PersistedRecentScenes {
            entries: self
                .entries
                .iter()
                .map(|e| PersistedRecentScene {
                    name: e.name.clone(),
                    path: e.path.to_string_lossy().into_owned(),
                })
                .collect(),
        };
        let bytes = serde_json::to_vec_pretty(&payload).map_err(|e| e.to_string())?;
        let tmp = target.with_extension("json.tmp");
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &target).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ae_recent_scenes_{label}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("mkdir temp");
        dir
    }

    #[test]
    fn test_recent_scenes_mru_dedup_cap_and_missing_label() {
        let root = unique_temp_dir("mru");
        let ep1_dir = root.join("Worlds/Episode1");
        let ep3_dir = root.join("Scenes/Episode3");
        std::fs::create_dir_all(&ep1_dir).expect("mkdir ep1");
        std::fs::create_dir_all(&ep3_dir).expect("mkdir ep3");
        let ep1 = ep1_dir.join("world.aeworld");
        let ep3 = ep3_dir.join("world.aeworld");
        std::fs::write(&ep1, b"w").expect("write ep1");
        std::fs::write(&ep3, b"w").expect("write ep3");

        let mut state = RecentScenesState::default();
        state.record_path(&ep1, None);
        state.record_path(&ep3, None);
        state.record_path(&ep1, None);

        assert_eq!(state.entries().len(), 2);
        assert_eq!(state.entries()[0].menu_label, "Episode1 (from Worlds)");
        assert_eq!(state.entries()[1].menu_label, "Episode3 (from Scenes)");
        assert!(state.entries()[0].exists);

        // Missing path renders broken label and exists == false.
        let missing = root.join("Worlds/Deleted.aeworld");
        state.record_path(&missing, None);
        assert!(!state.entries()[0].exists);
        assert!(
            state.entries()[0]
                .menu_label
                .starts_with("Missing or broken path (")
        );

        // Empty path ignored; cap enforced at MAX_RECENT_SCENES.
        state.record_path(Path::new(""), None);
        for i in 0..(MAX_RECENT_SCENES + 5) {
            state.record_path(&root.join(format!("Worlds/S{i}.aeworld")), None);
        }
        assert_eq!(state.entries().len(), MAX_RECENT_SCENES);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_recent_scenes_roundtrip_manifest_seed_and_corrupt_json() {
        let root = unique_temp_dir("persist");
        let w1 = root.join("Worlds/MainMenu/world.aeworld");
        let w2 = root.join("Worlds/Level2.aeworld");
        std::fs::create_dir_all(w1.parent().expect("parent")).expect("mkdir");
        std::fs::write(&w1, b"w").expect("write w1");
        std::fs::write(&w2, b"w").expect("write w2");

        let mut state = RecentScenesState::default();
        state.record_path(&w1, Some("MainMenu"));
        state.save_for_project(&root).expect("save recent");

        let mut reloaded = RecentScenesState::default();
        reloaded.load_for_project(
            &root,
            &[
                ("MainMenu", "Worlds/MainMenu/world.aeworld"),
                ("Level2", "Worlds/Level2.aeworld"),
            ],
        );
        assert_eq!(reloaded.entries().len(), 2);
        assert_eq!(reloaded.entries()[0].name, "MainMenu");
        assert_eq!(reloaded.entries()[1].menu_label, "Level2 (from Worlds)");

        // Corrupt JSON must be ignored gracefully while still seeding manifest entries.
        std::fs::write(root.join(RECENT_SCENES_REL_PATH), b"{corrupt").expect("write bad");
        let mut recovered = RecentScenesState::default();
        recovered.load_for_project(&root, &[("Level2", "Worlds/Level2.aeworld")]);
        assert_eq!(recovered.entries().len(), 1);
        assert_eq!(recovered.entries()[0].name, "Level2");

        let _ = std::fs::remove_dir_all(&root);
    }
}
