// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Project `Scripts/` Cargo workspace, unified IDE configuration (`rust-project.json` &
//! `compile_commands.json`), and starter script template generator (`Rust`, `C`, `C++`, `Zig`).

pub mod ide_configs;
pub mod paths;
pub mod templates;

#[cfg(test)]
mod tests;

pub use ide_configs::{generate_workspace_manifests, regenerate_ide_configs};
pub use paths::{
    ScriptWorkspacePaths, WorkspaceGenError, normalize_rel_posix_path, validate_script_ident,
};
pub use templates::{GeneratedScriptFiles, create_script_from_template};