// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Project scene manifest (`aeon_project.json::scenes[]` and `transition_scene`) and
//! traversal-safe scene target resolution shared across editor, runtime, and exporter.

use crate::error::{WorldIoError, WorldResult};
use crate::project_layout::ProjectWorkspaceLayout;
use crate::vfs::{has_windows_drive_prefix, sanitize_virtual_path};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;

fn default_entry_scene() -> String {
    ProjectWorkspaceLayout::DEFAULT_ENTRY_WORLD_REL.to_string()
}

fn validate_aeworld_extension(path: &str) -> WorldResult<()> {
    let has_ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("aeworld"));
    if has_ext {
        Ok(())
    } else {
        Err(WorldIoError::InvalidLayout(format!(
            "Scene path '{path}' must end with '.aeworld'"
        )))
    }
}

/// Validates and normalizes a virtual scene path to forward-slash form, rejecting empty inputs,
/// `.`-only paths, control/NUL characters, absolute roots (even after repeated `./` prefixes),
/// Windows drive prefixes, parent traversal (`..`), and non-`.aeworld` extensions.
///
/// # Errors
/// Returns [`WorldIoError::InvalidLayout`] when `raw` fails any path safety or extension check.
pub fn sanitize_scene_virtual_path(raw: &str) -> WorldResult<String> {
    if raw.chars().any(char::is_control) {
        return Err(WorldIoError::InvalidLayout(format!(
            "Illegal control character in scene virtual path '{raw}'"
        )));
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WorldIoError::InvalidLayout(
            "Scene virtual path must not be empty".to_string(),
        ));
    }
    let slash_norm = trimmed.replace('\\', "/");
    let mut stripped = slash_norm.as_str();
    while let Some(rest) = stripped.strip_prefix("./") {
        stripped = rest;
    }
    if stripped.is_empty() || stripped == "." {
        return Err(WorldIoError::InvalidLayout(format!(
            "Scene virtual path '{raw}' must not be empty"
        )));
    }
    if stripped.starts_with('/') {
        return Err(WorldIoError::InvalidLayout(format!(
            "Absolute path is not allowed for scene virtual path '{raw}'"
        )));
    }
    if has_windows_drive_prefix(stripped) {
        return Err(WorldIoError::InvalidLayout(format!(
            "Drive prefix is not allowed for scene virtual path '{raw}'"
        )));
    }
    let clean = sanitize_virtual_path(stripped)?;
    let out = clean.to_string_lossy().replace('\\', "/");
    validate_aeworld_extension(&out)?;
    Ok(out)
}

/// Derives a clean default scene alias name from a normalized virtual `.aeworld` path.
///
/// Uses the parent directory name when the archive filename is the generic manifest name
/// (`world.aeworld`), matching partitioned workspace conventions.
#[must_use]
pub fn derive_scene_name_from_path(normalized_path: &str) -> String {
    let p = Path::new(normalized_path);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty());
    match stem {
        Some(s) if s.eq_ignore_ascii_case("world") => p
            .parent()
            .and_then(|parent| parent.file_name())
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or(s)
            .to_string(),
        Some(s) => s.to_string(),
        None => normalized_path.to_string(),
    }
}

/// Single named scene entry registered inside `aeon_project.json::scenes[]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SceneManifestEntry {
    /// Human-readable unique scene alias (case-insensitive uniqueness enforced by validation).
    pub name: String,
    /// Project-relative virtual `.aeworld` path inside disk VFS or `.aepak`.
    pub path: String,
    /// Unique deterministic build index for index-based transitions and export ordering.
    pub build_index: u32,
    /// Optional logical preload group tag for batched level preloading.
    #[serde(default)]
    pub preload_group: Option<String>,
    /// Optional authoring hint indicating whether the target world runs in 2D mode.
    #[serde(default)]
    pub is_2d_hint: Option<bool>,
}

/// Query descriptor addressing a scene by alias name, virtual path, or build index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SceneTarget {
    /// Matches [`SceneManifestEntry::name`] case-insensitively (trimmed).
    ByName(String),
    /// Direct project-relative virtual `.aeworld` path validated via [`sanitize_scene_virtual_path`].
    ByPath(String),
    /// Matches [`SceneManifestEntry::build_index`].
    ByBuildIndex(u32),
}

/// Validated scene resolution output ready for preload or immediate world activation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSceneTarget {
    /// Display alias (from manifest entry when matched, otherwise derived from `path`).
    pub name: String,
    /// Sanitized forward-slash virtual `.aeworld` path.
    pub path: String,
    /// Registered build index if present in [`ProjectSceneManifest::scenes`].
    pub build_index: Option<u32>,
    /// Optional preload group metadata if registered.
    pub preload_group: Option<String>,
    /// Optional authoring dimension hint if registered.
    pub is_2d_hint: Option<bool>,
}

impl ResolvedSceneTarget {
    fn from_entry(entry: &SceneManifestEntry, sanitized_path: String) -> Self {
        Self {
            name: entry.name.trim().to_string(),
            path: sanitized_path,
            build_index: Some(entry.build_index),
            preload_group: entry.preload_group.clone(),
            is_2d_hint: entry.is_2d_hint,
        }
    }
}

/// Project-wide scene registry subset decoded from `aeon_project.json`.
///
/// All new fields default cleanly via `#[serde(default)]` so legacy manifests containing only
/// `entry_scene` load without migration breakage.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSceneManifest {
    /// Startup entry `.aeworld` virtual path.
    #[serde(default = "default_entry_scene")]
    pub entry_scene: String,
    /// Optional lightweight intermediate scene activated between heavy `Single` transitions.
    #[serde(default)]
    pub transition_scene: Option<String>,
    /// Ordered list of registered project scenes packed by `ae_export` and resolved at runtime.
    #[serde(default)]
    pub scenes: Vec<SceneManifestEntry>,
}

impl Default for ProjectSceneManifest {
    fn default() -> Self {
        Self {
            entry_scene: default_entry_scene(),
            transition_scene: None,
            scenes: Vec::new(),
        }
    }
}

impl ProjectSceneManifest {
    /// Decodes a [`ProjectSceneManifest`] from `aeon_project.json` bytes and validates all paths
    /// and uniqueness constraints. Extra unrelated manifest fields are ignored cleanly.
    ///
    /// # Errors
    /// Returns [`WorldIoError::Serialization`] on invalid JSON or [`WorldIoError::InvalidLayout`]
    /// when any path or scene uniqueness invariant is violated.
    pub fn from_json_bytes(bytes: &[u8]) -> WorldResult<Self> {
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|e| WorldIoError::Serialization(format!("Invalid scene manifest: {e}")))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Validates `entry_scene`, optional `transition_scene`, and every registered scene entry
    /// (non-empty trimmed aliases, unique case-insensitive names, unique `build_index` values,
    /// traversal-safe paths, and unique normalized paths).
    ///
    /// # Errors
    /// Returns [`WorldIoError::InvalidLayout`] describing the first violated constraint.
    pub fn validate(&self) -> WorldResult<()> {
        let _ = sanitize_scene_virtual_path(&self.entry_scene)?;
        if let Some(ref transition) = self.transition_scene {
            let _ = sanitize_scene_virtual_path(transition)?;
        }

        let mut seen_names = HashSet::with_capacity(self.scenes.len());
        let mut seen_indices = HashSet::with_capacity(self.scenes.len());
        let mut seen_paths = HashSet::with_capacity(self.scenes.len());

        for entry in &self.scenes {
            let trimmed_name = entry.name.trim();
            if trimmed_name.is_empty() {
                return Err(WorldIoError::InvalidLayout(
                    "Scene manifest entry name must not be empty".to_string(),
                ));
            }
            let name_key = trimmed_name.to_lowercase();
            if !seen_names.insert(name_key) {
                return Err(WorldIoError::InvalidLayout(format!(
                    "Duplicate scene manifest name '{trimmed_name}'"
                )));
            }
            if let Some(ref group) = entry.preload_group
                && group.trim().is_empty()
            {
                return Err(WorldIoError::InvalidLayout(format!(
                    "Scene '{trimmed_name}' has an empty preload_group"
                )));
            }
            if !seen_indices.insert(entry.build_index) {
                return Err(WorldIoError::InvalidLayout(format!(
                    "Duplicate scene manifest build_index {}",
                    entry.build_index
                )));
            }
            let norm_path = sanitize_scene_virtual_path(&entry.path)?;
            if !seen_paths.insert(norm_path.clone()) {
                return Err(WorldIoError::InvalidLayout(format!(
                    "Duplicate scene manifest path '{norm_path}'"
                )));
            }
        }
        Ok(())
    }

    /// Resolves `query` against this manifest, strictly validating virtual paths against traversal.
    ///
    /// For [`SceneTarget::ByPath`], metadata is enriched when the normalized path matches an entry
    /// in [`Self::scenes`]; unregistered valid VFS paths are still permitted so tools/scripts can
    /// open ad-hoc scenes safely inside the sandbox.
    ///
    /// # Errors
    /// Returns [`WorldIoError::InvalidLayout`] for empty names or illegal path segments, and
    /// [`WorldIoError::EntryNotFound`] when a named or indexed scene is not registered.
    pub fn resolve_target(&self, query: &SceneTarget) -> WorldResult<ResolvedSceneTarget> {
        match query {
            SceneTarget::ByBuildIndex(index) => self
                .scenes
                .iter()
                .find(|entry| entry.build_index == *index)
                .ok_or_else(|| {
                    WorldIoError::EntryNotFound(format!("Scene build_index {index} not registered"))
                })
                .and_then(|entry| {
                    let clean_path = sanitize_scene_virtual_path(&entry.path)?;
                    Ok(ResolvedSceneTarget::from_entry(entry, clean_path))
                }),
            SceneTarget::ByName(raw_name) => {
                let target_name = raw_name.trim();
                if target_name.is_empty() {
                    return Err(WorldIoError::InvalidLayout(
                        "Scene name target must not be empty".to_string(),
                    ));
                }
                let entry = self
                    .scenes
                    .iter()
                    .find(|e| e.name.trim().eq_ignore_ascii_case(target_name))
                    .ok_or_else(|| {
                        WorldIoError::EntryNotFound(format!(
                            "Scene alias '{target_name}' not registered"
                        ))
                    })?;
                let clean_path = sanitize_scene_virtual_path(&entry.path)?;
                Ok(ResolvedSceneTarget::from_entry(entry, clean_path))
            }
            SceneTarget::ByPath(raw_path) => {
                let clean_path = sanitize_scene_virtual_path(raw_path)?;
                if let Some(entry) = self.scenes.iter().find(|e| {
                    e.path == clean_path
                        || sanitize_scene_virtual_path(&e.path).ok().as_deref() == Some(&clean_path)
                }) {
                    return Ok(ResolvedSceneTarget::from_entry(entry, clean_path));
                }
                Ok(ResolvedSceneTarget {
                    name: derive_scene_name_from_path(&clean_path),
                    path: clean_path,
                    build_index: None,
                    preload_group: None,
                    is_2d_hint: None,
                })
            }
        }
    }

    /// Returns the sanitized virtual path of [`Self::transition_scene`], if configured and valid.
    ///
    /// # Errors
    /// Returns [`WorldIoError::InvalidLayout`] if [`Self::transition_scene`] is `Some` and fails
    /// [`sanitize_scene_virtual_path`].
    pub fn sanitized_transition_scene(&self) -> WorldResult<Option<String>> {
        self.transition_scene
            .as_deref()
            .map(sanitize_scene_virtual_path)
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> ProjectSceneManifest {
        ProjectSceneManifest {
            entry_scene: "Worlds/MainMenu/world.aeworld".to_string(),
            transition_scene: Some("Worlds/Loading/world.aeworld".to_string()),
            scenes: vec![
                SceneManifestEntry {
                    name: "MainMenu".to_string(),
                    path: "Worlds/MainMenu/world.aeworld".to_string(),
                    build_index: 0,
                    preload_group: Some("ui".to_string()),
                    is_2d_hint: Some(true),
                },
                SceneManifestEntry {
                    name: "Episode1".to_string(),
                    path: "Worlds/Episode1.aeworld".to_string(),
                    build_index: 1,
                    preload_group: None,
                    is_2d_hint: Some(true),
                },
            ],
        }
    }

    #[test]
    fn test_manifest_resolves_by_name_index_and_path_and_parses_legacy_json() {
        let legacy =
            br#"{"name":"LegacyProj","entry_scene":"Worlds/Main/world.aeworld","is_2d":true}"#;
        let parsed = ProjectSceneManifest::from_json_bytes(legacy).expect("legacy json must load");
        assert_eq!(parsed.entry_scene, "Worlds/Main/world.aeworld");
        assert_eq!(parsed.transition_scene, None);
        assert!(parsed.scenes.is_empty());

        let m = sample_manifest();
        m.validate().expect("sample manifest valid");

        let by_name = m
            .resolve_target(&SceneTarget::ByName("  episode1 ".to_string()))
            .expect("resolve case-insensitive name");
        assert_eq!(by_name.name, "Episode1");
        assert_eq!(by_name.path, "Worlds/Episode1.aeworld");
        assert_eq!(by_name.build_index, Some(1));
        assert_eq!(by_name.is_2d_hint, Some(true));

        let by_idx = m
            .resolve_target(&SceneTarget::ByBuildIndex(0))
            .expect("resolve build index");
        assert_eq!(by_idx.name, "MainMenu");
        assert_eq!(by_idx.preload_group.as_deref(), Some("ui"));

        let by_known_path = m
            .resolve_target(&SceneTarget::ByPath(
                "./Worlds\\MainMenu/world.aeworld".to_string(),
            ))
            .expect("resolve normalized registered path");
        assert_eq!(by_known_path.build_index, Some(0));

        assert_eq!(
            m.sanitized_transition_scene()
                .expect("valid transition scene")
                .as_deref(),
            Some("Worlds/Loading/world.aeworld")
        );
        assert_eq!(
            derive_scene_name_from_path("Worlds/Main/world.aeworld"),
            "Main"
        );
        assert_eq!(
            derive_scene_name_from_path("Worlds/Episode2.aeworld"),
            "Episode2"
        );

        let by_adhoc_path = m
            .resolve_target(&SceneTarget::ByPath(
                "Worlds/Sandbox/world.aeworld".to_string(),
            ))
            .expect("resolve ad-hoc sandbox path");
        assert_eq!(by_adhoc_path.name, "Sandbox");
        assert_eq!(by_adhoc_path.build_index, None);
    }

    #[test]
    fn test_manifest_rejects_duplicates_missing_targets_and_path_traversal() {
        let m = sample_manifest();
        for bad_path in [
            "",
            "   ",
            ".",
            "./.",
            ".///.",
            "../escape.aeworld",
            "Worlds/../../secret.aeworld",
            "/etc/passwd",
            ".//etc/passwd",
            "./\\windows\\system32\\a.aeworld",
            "\\windows\\system32\\a.aeworld",
            "C:/Worlds/secret.aeworld",
            "./C:/Worlds/secret.aeworld",
            "./C:secret.aeworld",
            "Worlds/a\0b.aeworld",
            "Worlds/a\nb.aeworld",
            "aeon_project.json",
        ] {
            assert!(
                m.resolve_target(&SceneTarget::ByPath(bad_path.to_string()))
                    .is_err(),
                "path '{bad_path}' must be rejected"
            );
        }
        assert!(
            m.resolve_target(&SceneTarget::ByName("   ".to_string()))
                .is_err()
        );
        assert!(matches!(
            m.resolve_target(&SceneTarget::ByName("Missing".to_string())),
            Err(WorldIoError::EntryNotFound(_))
        ));
        assert!(matches!(
            m.resolve_target(&SceneTarget::ByBuildIndex(99)),
            Err(WorldIoError::EntryNotFound(_))
        ));

        let mut dup_name = sample_manifest();
        dup_name.scenes[1].name = "mainmenu".to_string();
        assert!(dup_name.validate().is_err());

        let mut dup_index = sample_manifest();
        dup_index.scenes[1].build_index = 0;
        assert!(dup_index.validate().is_err());

        let mut dup_path = sample_manifest();
        dup_path.scenes[1].path = "Worlds/MainMenu/world.aeworld".to_string();
        assert!(dup_path.validate().is_err());

        let mut dup_unicode = sample_manifest();
        dup_unicode.scenes[0].name = "Ölüm".to_string();
        dup_unicode.scenes[1].name = "ölüm".to_string();
        assert!(dup_unicode.validate().is_err());

        let mut empty_group = sample_manifest();
        empty_group.scenes[0].preload_group = Some("   ".to_string());
        assert!(empty_group.validate().is_err());

        let mut bad_transition = sample_manifest();
        bad_transition.transition_scene = Some("../bad.aeworld".to_string());
        assert!(bad_transition.validate().is_err());
        assert!(bad_transition.sanitized_transition_scene().is_err());
    }
}
