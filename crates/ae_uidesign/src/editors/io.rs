// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared filesystem read/write helpers used by headless UI Designer asset editors.
//!
//! Ensures parent directories are created on save and converts I/O errors consistently without
//! duplicating filesystem boilerplate across timeline, action-graph, theme, and locale editors.

use std::fs;
use std::path::Path;

/// Creates missing parent directories and writes UTF-8 `content` to `path`.
pub(crate) fn write_text_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(path, content).map_err(|e| e.to_string())
}

/// Reads UTF-8 text content from `path`, returning a concise error string on failure.
pub(crate) fn read_text_file(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| e.to_string())
}
