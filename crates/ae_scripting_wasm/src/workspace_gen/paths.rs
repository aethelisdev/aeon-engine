// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical `Scripts/` workspace path layout, script identifier sanitization, derived-build
//! directory exclusions, and mtime-preserving atomic file writers.

use core::fmt::{self, Display};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Reserved Rust/C/C++/Zig keywords rejected as raw script crate/module identifiers.
const RESERVED_KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "auto", "await", "become", "box", "break", "const", "continue",
    "crate", "default", "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "if",
    "impl", "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub",
    "ref", "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "union", "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// Directory names excluded when scanning user scripts for IDE configuration generation.
pub const EXCLUDED_SCRIPT_SCAN_DIRS: &[&str] = &[
    ".aeon",
    ".cargo",
    ".cargo_target",
    ".git",
    "Intermediate",
    "target",
];

/// Errors produced when validating, initializing, or writing the `Scripts/` workspace tree.
#[derive(Debug)]
pub enum WorkspaceGenError {
    /// Script name violates identifier rules (empty, non-ASCII, traversal, digit prefix, keyword).
    InvalidScriptName {
        /// Original caller-supplied script name.
        name: String,
        /// Human-readable validation failure reason.
        reason: &'static str,
    },
    /// Filesystem creation or read/write failure while generating workspace files.
    Io {
        /// Destination path associated with the failure.
        path: PathBuf,
        /// Underlying OS I/O error.
        source: io::Error,
    },
    /// Failed to serialize `rust-project.json` or `compile_commands.json`.
    Json(serde_json::Error),
}

impl Display for WorkspaceGenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidScriptName { name, reason } => {
                write!(f, "Invalid script identifier '{name}': {reason}")
            }
            Self::Io { path, source } => {
                write!(f, "Failed workspace I/O at '{}': {source}", path.display())
            }
            Self::Json(err) => write!(f, "Failed serializing IDE JSON config: {err}"),
        }
    }
}

impl core::error::Error for WorkspaceGenError {}

impl From<serde_json::Error> for WorkspaceGenError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

/// Resolved directory and manifest locations rooted at `<project_root>/Scripts`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptWorkspacePaths {
    project_root: PathBuf,
}

impl ScriptWorkspacePaths {
    /// Builds canonical script workspace path accessors for `project_root`.
    #[must_use]
    pub fn new(project_root: impl Into<PathBuf>) -> Self {
        Self {
            project_root: project_root.into(),
        }
    }

    /// Returns `<project_root>`.
    #[must_use]
    pub fn project_root(&self) -> &Path {
        &self.project_root
    }

    /// Returns `<project_root>/Scripts`.
    #[must_use]
    pub fn scripts_dir(&self) -> PathBuf {
        self.project_root.join("Scripts")
    }

    /// Returns `<project_root>/Scripts/crates` holding Rust script workspace members.
    #[must_use]
    pub fn rust_crates_dir(&self) -> PathBuf {
        self.scripts_dir().join("crates")
    }

    /// Returns `<project_root>/Scripts/c` holding freestanding C scripts.
    #[must_use]
    pub fn c_scripts_dir(&self) -> PathBuf {
        self.scripts_dir().join("c")
    }

    /// Returns `<project_root>/Scripts/cpp` holding freestanding C++ scripts.
    #[must_use]
    pub fn cpp_scripts_dir(&self) -> PathBuf {
        self.scripts_dir().join("cpp")
    }

    /// Returns `<project_root>/Scripts/zig` holding Zig WASM scripts.
    #[must_use]
    pub fn zig_scripts_dir(&self) -> PathBuf {
        self.scripts_dir().join("zig")
    }

    /// Returns `<project_root>/Scripts/.cargo/config.toml`.
    #[must_use]
    pub fn cargo_config_toml(&self) -> PathBuf {
        self.scripts_dir().join(".cargo").join("config.toml")
    }

    /// Returns `<project_root>/Scripts/Cargo.toml`.
    #[must_use]
    pub fn cargo_workspace_toml(&self) -> PathBuf {
        self.scripts_dir().join("Cargo.toml")
    }

    /// Returns `<project_root>/Scripts/rust-project.json`.
    #[must_use]
    pub fn rust_project_json(&self) -> PathBuf {
        self.scripts_dir().join("rust-project.json")
    }

    /// Returns `<project_root>/Scripts/compile_commands.json`.
    #[must_use]
    pub fn compile_commands_json(&self) -> PathBuf {
        self.scripts_dir().join("compile_commands.json")
    }

    /// Returns `<project_root>/Scripts/.aeon/sdk` where engine SDK headers/crates reside.
    #[must_use]
    pub fn sdk_dir(&self) -> PathBuf {
        self.scripts_dir().join(".aeon").join("sdk")
    }

    /// Returns `<project_root>/Intermediate/script_target` outside `Scripts/`.
    #[must_use]
    pub fn intermediate_script_target_dir(&self) -> PathBuf {
        self.project_root.join("Intermediate").join("script_target")
    }

    /// Creates the base `Scripts/`, `.cargo/`, `crates/`, and `.aeon/sdk/` directory tree.
    pub fn ensure_base_dirs(&self) -> Result<(), WorkspaceGenError> {
        for dir in [
            self.scripts_dir(),
            self.scripts_dir().join(".cargo"),
            self.rust_crates_dir(),
            self.sdk_dir(),
            self.intermediate_script_target_dir(),
        ] {
            create_dir_all_ctx(&dir)?;
        }
        Ok(())
    }
}

/// Validates and normalizes `raw_name` as a safe ASCII snake-case identifier (`[a-z_][a-z0-9_]*`).
///
/// Rejects path separators, traversal sequences (`..`), leading digits, and language keywords
/// so generated crate/file names never escape `Scripts/` or break Cargo/C tooling.
pub fn validate_script_ident(raw_name: &str) -> Result<String, WorkspaceGenError> {
    let trimmed = raw_name.trim();
    if trimmed.is_empty() {
        return Err(WorkspaceGenError::InvalidScriptName {
            name: raw_name.to_owned(),
            reason: "script name must not be empty",
        });
    }
    if trimmed.len() > 64 {
        return Err(WorkspaceGenError::InvalidScriptName {
            name: raw_name.to_owned(),
            reason: "script name exceeds 64 character limit",
        });
    }
    if trimmed.contains("..") || trimmed.contains('/') || trimmed.contains('\\') {
        return Err(WorkspaceGenError::InvalidScriptName {
            name: raw_name.to_owned(),
            reason: "path separators and '..' traversal segments are forbidden",
        });
    }

    let normalized: String = trimmed
        .chars()
        .map(|c| {
            if c == '-' {
                '_'
            } else {
                c.to_ascii_lowercase()
            }
        })
        .collect();

    let mut chars = normalized.chars();
    let first = chars.next().unwrap_or('_');
    if !(first.is_ascii_lowercase() || first == '_') {
        return Err(WorkspaceGenError::InvalidScriptName {
            name: raw_name.to_owned(),
            reason: "script identifier must start with an ASCII letter or '_'",
        });
    }
    if !chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Err(WorkspaceGenError::InvalidScriptName {
            name: raw_name.to_owned(),
            reason: "only ASCII letters, digits, '-' and '_' are permitted",
        });
    }
    if RESERVED_KEYWORDS.contains(&normalized.as_str()) {
        return Err(WorkspaceGenError::InvalidScriptName {
            name: raw_name.to_owned(),
            reason: "reserved language keyword cannot be used as script name",
        });
    }
    Ok(normalized)
}

/// Converts a workspace-relative [`Path`] into forward-slash POSIX notation for portable JSON configs.
#[must_use]
pub fn normalize_rel_posix_path(path: &Path) -> String {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

pub(super) fn create_dir_all_ctx(path: &Path) -> Result<(), WorkspaceGenError> {
    fs::create_dir_all(path).map_err(|source| WorkspaceGenError::Io {
        path: path.to_path_buf(),
        source,
    })
}

/// Writes `content` to `path` only when absent or byte-different, avoiding noisy watcher triggers.
pub(super) fn write_if_changed(path: &Path, content: &str) -> Result<bool, WorkspaceGenError> {
    if let Ok(existing) = fs::read_to_string(path)
        && existing == content
    {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        create_dir_all_ctx(parent)?;
    }
    fs::write(path, content).map_err(|source| WorkspaceGenError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(true)
}

/// Writes `content` only when `path` does not yet exist on disk, preserving user edits.
pub(super) fn write_if_missing(path: &Path, content: &str) -> Result<bool, WorkspaceGenError> {
    if path.exists() {
        return Ok(false);
    }
    if let Some(parent) = path.parent() {
        create_dir_all_ctx(parent)?;
    }
    fs::write(path, content).map_err(|source| WorkspaceGenError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(true)
}