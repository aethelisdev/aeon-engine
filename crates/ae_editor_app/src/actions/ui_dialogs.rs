// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared native file-dialog helpers for UI Designer, importer, and localization actions.

use std::path::PathBuf;

/// Opens a native file picker filtered to `(filter_label, extensions)`.
///
/// Returns `None` when cancelled or built without desktop dialog support.
pub(super) fn pick_ui_file(filter_label: &str, extensions: &[&str]) -> Option<PathBuf> {
    #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
    {
        rfd::FileDialog::new()
            .add_filter(filter_label, extensions)
            .pick_file()
    }
    #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
    {
        let _ = (filter_label, extensions);
        None
    }
}

/// Opens a native save dialog filtered to `(filter_label, extensions)` with a default filename.
///
/// Returns `None` when cancelled or built without desktop dialog support.
pub(super) fn save_ui_file(
    filter_label: &str,
    extensions: &[&str],
    default_name: &str,
) -> Option<PathBuf> {
    #[cfg(all(feature = "editor-dialogs", not(target_os = "android")))]
    {
        rfd::FileDialog::new()
            .add_filter(filter_label, extensions)
            .set_file_name(default_name)
            .save_file()
    }
    #[cfg(not(all(feature = "editor-dialogs", not(target_os = "android"))))]
    {
        let _ = (filter_label, extensions, default_name);
        None
    }
}
