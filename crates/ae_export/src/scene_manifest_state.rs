// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure state model and atomic `aeon_project.json` persistence for the `Scenes & Build Order`
//! tab in the Export / Project Settings window.

use ae_world::{ProjectSceneManifest, SceneManifestEntry, sanitize_scene_virtual_path};
use std::path::Path;

/// Editable row representing one registered scene inside `aeon_project.json::scenes[]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SceneManifestEntryDraft {
    /// Human-readable scene alias (case-insensitive uniqueness enforced on save).
    pub name: String,
    /// Project-relative virtual `.aeworld` path.
    pub path: String,
    /// Optional preload group tag (blank maps to `None`).
    pub preload_group: String,
    /// Optional authoring dimension hint preserved across round-trips.
    pub is_2d_hint: Option<bool>,
    /// Cached disk existence check updated on load, refresh, and save.
    pub exists_on_disk: bool,
}

/// Editable project scene manifest state synchronized atomically with `aeon_project.json`.
#[derive(Debug, Clone, Default)]
pub struct ProjectSceneManifestState {
    /// Startup entry `.aeworld` path.
    pub entry_scene: String,
    /// Optional intermediate transition `.aeworld` path (blank maps to `None`).
    pub transition_scene: String,
    /// Ordered build list (`build_index` corresponds directly to vector position).
    pub scenes: Vec<SceneManifestEntryDraft>,
    /// Tracks whether `aeon_project.json` has been loaded at least once for this window session.
    pub loaded: bool,
    /// Human-readable validation, reload, or save feedback message.
    pub status_message: String,
}

impl ProjectSceneManifestState {
    /// Loads `aeon_project.json` from `project_root` into editable draft state, checking each
    /// scene path on disk for missing-file warnings.
    pub fn load_from_project_root(&mut self, project_root: &Path) {
        let proj_path = project_root.join("aeon_project.json");
        self.loaded = true;
        self.status_message.clear();
        let Ok(raw) = std::fs::read(&proj_path) else {
            self.entry_scene = String::new();
            self.transition_scene = String::new();
            self.scenes.clear();
            self.status_message =
                "No aeon_project.json found; add scenes and save to create it.".to_owned();
            return;
        };
        let manifest = match ProjectSceneManifest::from_json_bytes(&raw) {
            Ok(m) => m,
            Err(err) => {
                // Fall back to permissive serde read so broken paths can still be repaired in UI.
                let Ok(loose) = serde_json::from_slice::<ProjectSceneManifest>(&raw) else {
                    self.status_message = format!("Failed to parse aeon_project.json: {err}");
                    return;
                };
                self.status_message = format!("Validation warning: {err}");
                loose
            }
        };
        self.entry_scene = manifest.entry_scene;
        self.transition_scene = manifest.transition_scene.unwrap_or_default();
        self.scenes = manifest
            .scenes
            .into_iter()
            .map(|entry| {
                let exists = project_root.join(&entry.path).is_file();
                SceneManifestEntryDraft {
                    name: entry.name,
                    path: entry.path,
                    preload_group: entry.preload_group.unwrap_or_default(),
                    is_2d_hint: entry.is_2d_hint,
                    exists_on_disk: exists,
                }
            })
            .collect();
        if self.status_message.is_empty() {
            self.status_message = format!(
                "Loaded {} scene(s) from aeon_project.json.",
                self.scenes.len()
            );
        }
    }

    /// Re-checks `exists_on_disk` for every row against `project_root`.
    pub fn refresh_disk_checks(&mut self, project_root: &Path) {
        for entry in &mut self.scenes {
            let trimmed = entry.path.trim();
            entry.exists_on_disk = !trimmed.is_empty() && project_root.join(trimmed).is_file();
        }
    }

    /// Adds a discovered `.aeworld` path if not already present in [`Self::scenes`].
    pub fn add_discovered_path(&mut self, project_root: &Path, rel_path: &str) -> bool {
        let Ok(clean) = sanitize_scene_virtual_path(rel_path) else {
            return false;
        };
        if self
            .scenes
            .iter()
            .any(|s| s.path.eq_ignore_ascii_case(&clean))
        {
            return false;
        }
        let alias = ae_world::derive_scene_name_from_path(&clean);
        let exists = project_root.join(&clean).is_file();
        if self.entry_scene.trim().is_empty() {
            self.entry_scene = clean.clone();
        }
        self.scenes.push(SceneManifestEntryDraft {
            name: alias,
            path: clean,
            preload_group: String::new(),
            is_2d_hint: None,
            exists_on_disk: exists,
        });
        true
    }

    /// Swaps row `idx` up one build index position when `idx > 0`.
    pub fn move_scene_up(&mut self, idx: usize) {
        if idx > 0 && idx < self.scenes.len() {
            self.scenes.swap(idx - 1, idx);
        }
    }

    /// Swaps row `idx` down one build index position when `idx + 1 < self.scenes.len()`.
    pub fn move_scene_down(&mut self, idx: usize) {
        if idx + 1 < self.scenes.len() {
            self.scenes.swap(idx, idx + 1);
        }
    }

    /// Removes row `idx` and keeps `entry_scene`/`transition_scene` valid when possible.
    pub fn remove_scene(&mut self, idx: usize) {
        if idx >= self.scenes.len() {
            return;
        }
        let removed = self.scenes.remove(idx);
        if self.transition_scene.eq_ignore_ascii_case(&removed.path) {
            self.transition_scene.clear();
        }
        if self.entry_scene.eq_ignore_ascii_case(&removed.path) {
            self.entry_scene = self
                .scenes
                .first()
                .map(|s| s.path.clone())
                .unwrap_or_default();
        }
    }

    /// Promotes row `idx` as the startup [`Self::entry_scene`].
    pub fn set_entry_scene(&mut self, idx: usize) {
        if let Some(entry) = self.scenes.get(idx) {
            self.entry_scene = entry.path.clone();
        }
    }

    /// Borrows row `idx` mutably alongside its `(total_rows, is_entry)` metadata, keeps
    /// `exists_on_disk` and `entry_scene`/`transition_scene` in sync when `entry.path` changes,
    /// and applies any returned structural operation after the row borrow ends.
    ///
    /// Keeps row rendering and list mutation cleanly separated without temporary locals in views.
    pub fn edit_row_and_apply<Op>(
        &mut self,
        idx: usize,
        project_root: &Path,
        edit: impl FnOnce(usize, bool, &mut SceneManifestEntryDraft, &mut Option<Op>),
        apply: impl FnOnce(&mut Self, Op),
    ) {
        let total = self.scenes.len();
        let is_entry = self
            .scenes
            .get(idx)
            .is_some_and(|s| self.entry_scene.eq_ignore_ascii_case(&s.path));
        let mut op = None;
        let Some((prev_path, new_path)) = self.scenes.get_mut(idx).map(|entry| {
            let prev = entry.path.clone();
            edit(total, is_entry, entry, &mut op);
            (prev, entry.path.clone())
        }) else {
            return;
        };
        if new_path != prev_path {
            let trimmed = new_path.trim();
            if let Some(entry) = self.scenes.get_mut(idx) {
                entry.exists_on_disk = !trimmed.is_empty() && project_root.join(trimmed).is_file();
            }
            if self.entry_scene.eq_ignore_ascii_case(&prev_path) {
                self.entry_scene = new_path.clone();
            }
            if self.transition_scene.eq_ignore_ascii_case(&prev_path) {
                self.transition_scene = new_path;
            }
        }
        if let Some(op) = op {
            apply(self, op);
        }
    }

    /// Converts current draft rows into a validated [`ProjectSceneManifest`].
    ///
    /// # Errors
    /// Returns a human-readable validation error when paths, aliases, or uniqueness fail.
    pub fn to_validated_manifest(&self) -> Result<ProjectSceneManifest, String> {
        let entry_scene = sanitize_scene_virtual_path(&self.entry_scene)
            .map_err(|e| format!("Invalid entry scene: {e}"))?;
        let transition_scene = if self.transition_scene.trim().is_empty() {
            None
        } else {
            Some(
                sanitize_scene_virtual_path(&self.transition_scene)
                    .map_err(|e| format!("Invalid transition scene: {e}"))?,
            )
        };
        let mut scenes = Vec::with_capacity(self.scenes.len());
        for (idx, draft) in self.scenes.iter().enumerate() {
            let clean_path = sanitize_scene_virtual_path(&draft.path)
                .map_err(|e| format!("Scene [{idx}] path error: {e}"))?;
            let build_index =
                u32::try_from(idx).map_err(|_| "Too many scenes for u32 build_index".to_owned())?;
            let preload_group = if draft.preload_group.trim().is_empty() {
                None
            } else {
                Some(draft.preload_group.trim().to_owned())
            };
            scenes.push(SceneManifestEntry {
                name: draft.name.trim().to_owned(),
                path: clean_path,
                build_index,
                preload_group,
                is_2d_hint: draft.is_2d_hint,
            });
        }
        let manifest = ProjectSceneManifest {
            entry_scene,
            transition_scene,
            scenes,
        };
        manifest
            .validate()
            .map_err(|e| format!("Scene manifest validation failed: {e}"))?;
        Ok(manifest)
    }

    /// Atomically persists validated scene fields into `project_root/aeon_project.json`,
    /// preserving any unrelated JSON keys (`name`, `is_2d`, etc.).
    ///
    /// Writes to a sibling `.tmp` file and atomically renames it over `aeon_project.json`.
    ///
    /// # Errors
    /// Returns a diagnostic message on validation or filesystem failure.
    pub fn save_atomic(&mut self, project_root: &Path) -> Result<(), String> {
        let manifest = self.to_validated_manifest()?;
        let proj_path = project_root.join("aeon_project.json");
        let mut root_obj = match std::fs::read(&proj_path) {
            Ok(bytes) => serde_json::from_slice::<serde_json::Value>(&bytes)
                .map_err(|e| format!("Existing aeon_project.json is invalid JSON: {e}"))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
            Err(err) => return Err(format!("Failed to read aeon_project.json: {err}")),
        };
        let Some(map) = root_obj.as_object_mut() else {
            return Err("aeon_project.json root must be a JSON object".to_owned());
        };
        map.insert(
            "entry_scene".to_owned(),
            serde_json::Value::String(manifest.entry_scene.clone()),
        );
        match manifest.transition_scene {
            Some(ref tr) => {
                map.insert(
                    "transition_scene".to_owned(),
                    serde_json::Value::String(tr.clone()),
                );
            }
            None => {
                map.remove("transition_scene");
            }
        }
        map.insert(
            "scenes".to_owned(),
            serde_json::to_value(&manifest.scenes)
                .map_err(|e| format!("Failed to serialize scenes[]: {e}"))?,
        );
        let bytes = serde_json::to_vec_pretty(&root_obj)
            .map_err(|e| format!("Failed to encode aeon_project.json: {e}"))?;
        let tmp_path = project_root.join("aeon_project.json.tmp");
        std::fs::write(&tmp_path, bytes)
            .map_err(|e| format!("Failed to write temporary manifest: {e}"))?;
        std::fs::rename(&tmp_path, &proj_path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_path);
            format!("Failed to replace aeon_project.json atomically: {e}")
        })?;
        self.entry_scene = manifest.entry_scene;
        self.transition_scene = manifest.transition_scene.unwrap_or_default();
        self.refresh_disk_checks(project_root);
        self.status_message = format!(
            "Saved {} scene(s) atomically to aeon_project.json.",
            self.scenes.len()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scene_manifest_state_reorders_validates_and_saves_atomically() {
        static TEST_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let seq = TEST_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let pid = std::process::id();
        let root = std::env::temp_dir().join(format!("ae_manifest_ui_{pid}_{seq}"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Worlds")).expect("mkdir worlds");
        std::fs::write(root.join("Worlds/ep1.aeworld"), b"ep1").expect("ep1");
        std::fs::write(root.join("Worlds/ep2.aeworld"), b"ep2").expect("ep2");
        std::fs::write(
            root.join("aeon_project.json"),
            br#"{"name":"PreserveMe","is_2d":true,"entry_scene":"Worlds/ep1.aeworld"}"#,
        )
        .expect("write initial manifest");

        let mut st = ProjectSceneManifestState::default();
        st.load_from_project_root(&root);
        assert_eq!(st.entry_scene, "Worlds/ep1.aeworld");
        assert!(st.add_discovered_path(&root, "Worlds/ep1.aeworld"));
        assert!(!st.add_discovered_path(&root, "Worlds/ep1.aeworld"));
        assert!(st.add_discovered_path(&root, "Worlds/ep2.aeworld"));
        assert!(!st.add_discovered_path(&root, "../../escape.aeworld"));

        st.move_scene_up(1);
        st.set_entry_scene(0);
        st.transition_scene = "Worlds/ep2.aeworld".to_owned();
        st.save_atomic(&root).expect("atomic save");
        assert!(!root.join("aeon_project.json.tmp").exists());

        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(root.join("aeon_project.json")).expect("read"))
                .expect("json");
        assert_eq!(saved["name"], "PreserveMe");
        assert_eq!(saved["is_2d"], true);
        assert_eq!(saved["entry_scene"], "Worlds/ep2.aeworld");
        assert_eq!(saved["transition_scene"], "Worlds/ep2.aeworld");
        assert_eq!(saved["scenes"][0]["build_index"], 0);
        assert_eq!(saved["scenes"][0]["path"], "Worlds/ep2.aeworld");
        assert_eq!(saved["scenes"][1]["build_index"], 1);
        assert_eq!(saved["scenes"][1]["path"], "Worlds/ep1.aeworld");

        // Negative validation: traversal path rejected cleanly without touching disk.
        st.transition_scene = "../bad.aeworld".to_owned();
        assert!(st.save_atomic(&root).is_err());

        // Reload must clear stale validation/save status message.
        st.status_message = "stale error".to_owned();
        st.load_from_project_root(&root);
        assert!(
            st.status_message.starts_with("Loaded "),
            "unexpected status after reload: {}",
            st.status_message
        );

        // Path edit must refresh disk status and keep entry_scene / transition_scene synced.
        st.entry_scene = "Worlds/ep2.aeworld".to_owned();
        st.transition_scene = "Worlds/ep2.aeworld".to_owned();
        let idx = st
            .scenes
            .iter()
            .position(|s| s.path == "Worlds/ep2.aeworld")
            .expect("ep2 row");
        st.edit_row_and_apply(
            idx,
            &root,
            |_total, is_entry, entry, _op| {
                assert!(is_entry);
                entry.path = "Worlds/missing_renamed.aeworld".to_owned();
            },
            |_m, ()| {},
        );
        assert!(!st.scenes[idx].exists_on_disk);
        assert_eq!(st.entry_scene, "Worlds/missing_renamed.aeworld");
        assert_eq!(st.transition_scene, "Worlds/missing_renamed.aeworld");

        let _ = std::fs::remove_dir_all(&root);
    }
}
