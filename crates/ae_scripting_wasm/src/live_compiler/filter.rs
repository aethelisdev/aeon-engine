// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Strict filesystem event and source-path filtering preventing self-triggering compiler loops.
//!
//! Only editable script sources (`.rs`, `.toml`, `.c`, `.h`, `.cpp`, `.hpp`, `.zig`) pass through;
//! generated targets (`Intermediate/`, `.cargo_target/`, `target/`), build outputs (`.wasm`, `.d`,
//! `.rmeta`, `.o`), and read-only access events are unconditionally dropped.

use crate::workspace_gen::paths::EXCLUDED_SCRIPT_SCAN_DIRS;
use notify::EventKind;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Editable source and manifest extensions allowed to schedule script compilation.
pub const ALLOWED_SOURCE_EXTENSIONS: &[&str] = &[
    "rs", "toml", "c", "h", "cpp", "cc", "cxx", "hpp", "hh", "hxx", "zig",
];

/// Derived compilation artifact extensions that MUST NEVER re-trigger file watching.
pub const DENIED_ARTIFACT_EXTENSIONS: &[&str] = &[
    "wasm", "d", "rmeta", "o", "rlib", "pdb", "tmp", "bak", "swp", "lock",
];

/// Returns `true` only for filesystem mutations (creates, data/name modifies, removals, or generic
/// fallback events), ignoring metadata/read accesses that could spin during builds.
#[must_use]
pub const fn is_relevant_event_kind(kind: EventKind) -> bool {
    matches!(
        kind,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) | EventKind::Any
    )
}

/// Returns `true` if any component in `path` matches an excluded build/tool directory name.
#[must_use]
pub fn has_excluded_dir_component(path: &Path) -> bool {
    for component in path.components() {
        if let Component::Normal(seg) = component {
            let name = seg.to_string_lossy();
            if EXCLUDED_SCRIPT_SCAN_DIRS.contains(&name.as_ref()) {
                return true;
            }
        }
    }
    false
}

/// Returns `true` strictly when `path` represents a user-editable script or manifest outside all
/// derived build directories (`Intermediate/`, `.cargo_target/`, `target/`, `.aeon/`).
#[must_use]
pub fn is_watched_source_path(path: &Path) -> bool {
    if has_excluded_dir_component(path) {
        return false;
    }

    let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    if file_name.starts_with('.') || file_name.ends_with('~') || file_name.starts_with('#') {
        return false;
    }

    let Some(ext) = path
        .extension()
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
    else {
        return false;
    };
    if DENIED_ARTIFACT_EXTENSIONS.contains(&ext.as_str()) {
        return false;
    }
    ALLOWED_SOURCE_EXTENSIONS.contains(&ext.as_str())
}

/// Coalesced set of dirty script languages and source units accumulated between build cycles.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PendingChangeBatch {
    /// True when any `.rs` or `Cargo.toml` file changed, triggering a workspace Cargo WASM build.
    pub rebuild_rust: bool,
    /// True when any `.c` header (`.h`/`.hpp`/`.hh`/`.hxx`) changed, triggering all C/C++ scripts.
    pub rebuild_all_c_cpp: bool,
    /// Specific dirty C translation units touched since the last cycle.
    pub c_units: BTreeSet<PathBuf>,
    /// Specific dirty C++ translation units touched since the last cycle.
    pub cpp_units: BTreeSet<PathBuf>,
    /// Specific dirty Zig translation units touched since the last cycle.
    pub zig_units: BTreeSet<PathBuf>,
}

impl PendingChangeBatch {
    /// Returns `true` when no pending script compilation work has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.rebuild_rust
            && !self.rebuild_all_c_cpp
            && self.c_units.is_empty()
            && self.cpp_units.is_empty()
            && self.zig_units.is_empty()
    }

    /// Classifies `path` and marks the matching toolchain inputs dirty if `path` passes filtering.
    ///
    /// Returns `true` if the path was accepted as a valid script source change.
    pub fn record_path(&mut self, path: &Path) -> bool {
        if !is_watched_source_path(path) {
            return false;
        }
        let Some(ext) = path
            .extension()
            .and_then(|s| s.to_str())
            .map(str::to_ascii_lowercase)
        else {
            return false;
        };
        match ext.as_str() {
            "rs" | "toml" => {
                self.rebuild_rust = true;
                true
            }
            "h" | "hpp" | "hh" | "hxx" => {
                self.rebuild_all_c_cpp = true;
                true
            }
            "c" => {
                self.c_units.insert(path.to_path_buf());
                true
            }
            "cpp" | "cc" | "cxx" => {
                self.cpp_units.insert(path.to_path_buf());
                true
            }
            "zig" => {
                self.zig_units.insert(path.to_path_buf());
                true
            }
            _ => false,
        }
    }

    /// Marks every existing Rust, C, C++, and Zig script source under `scripts_dir` for compilation.
    pub fn mark_full_workspace(&mut self, scripts_dir: &Path) {
        if scripts_dir.join("Cargo.toml").is_file() {
            self.rebuild_rust = true;
        }
        self.scan_directory(scripts_dir);
    }

    /// Walks non-excluded subdirectories under `root_dir` recording any valid source files.
    ///
    /// Resolves `inotify` races when a new script folder and its initial file are created together.
    pub fn scan_directory(&mut self, root_dir: &Path) {
        if has_excluded_dir_component(root_dir) {
            return;
        }
        let mut stack = vec![root_dir.to_path_buf()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = fs::read_dir(&dir) else {
                continue;
            };
            let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            entries.sort();
            for p in entries {
                if p.is_dir() {
                    if !has_excluded_dir_component(&p) {
                        stack.push(p);
                    }
                } else {
                    let _ = self.record_path(&p);
                }
            }
        }
    }
}