// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Locates a precompiled `ae_editor_app` binary placed directly beside the current executable.
pub fn find_sibling_engine_binary() -> Option<PathBuf> {
    let current_exe = std::env::current_exe().ok()?;
    let parent = current_exe.parent()?;
    [
        parent.join("ae_editor_app"),
        parent.join("ae_editor_app.exe"),
    ]
    .into_iter()
    .find(|cand| cand.is_file())
}

fn is_cargo_target_binary(binary: &Path) -> bool {
    let Some(profile_dir) = binary.parent() else {
        return false;
    };
    let Some(target_dir) = profile_dir.parent() else {
        return false;
    };
    let is_profile = profile_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "debug" || n == "release");
    let is_target = target_dir
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n == "target");
    is_profile && is_target
}

fn should_launch_sibling_directly(sibling_binary: &Path, dev_ws_root: Option<&Path>) -> bool {
    dev_ws_root.is_none() || !is_cargo_target_binary(sibling_binary)
}

fn spawn_binary_and_exit(
    binary: &Path,
    project_path: &Path,
    dimension_mode: &str,
) -> std::io::Result<()> {
    let mut command = Command::new(binary);
    command.arg("--project").arg(project_path);
    command.arg("--mode").arg(dimension_mode);
    let status = match command.status() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[AE_LAUNCHER ERROR] Failed to execute Aeon Engine binary: {e}");
            return Err(e);
        }
    };
    log::info!("Aeon Engine process terminated with status: {status:?}. Exiting launcher.");
    std::process::exit(status.code().unwrap_or(0));
}

/// Locates the `ae_editor_app` binary in the filesystem.
///
/// Searches relative to the current executable directory, then checks `target/release` and `target/debug`.
pub fn find_engine_binary() -> Option<PathBuf> {
    if let Some(sibling) = find_sibling_engine_binary() {
        return Some(sibling);
    }
    if let Ok(current_exe) = std::env::current_exe()
        && let Some(grandparent) = current_exe.parent().and_then(|p| p.parent())
    {
        for cand in [
            grandparent.join("ae_editor_app"),
            grandparent.join("ae_editor_app.exe"),
        ] {
            if cand.is_file() {
                return Some(cand);
            }
        }
    }

    // Check workspace target directories — select the most recently built binary
    let mut candidates = vec![
        PathBuf::from("target/release/ae_editor_app"),
        PathBuf::from("target/release/ae_editor_app.exe"),
        PathBuf::from("target/debug/ae_editor_app"),
        PathBuf::from("target/debug/ae_editor_app.exe"),
    ];

    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        let manifest_path = PathBuf::from(manifest);
        if let Some(ws_root) = manifest_path.parent().and_then(|p| p.parent()) {
            candidates.push(ws_root.join("target/release/ae_editor_app"));
            candidates.push(ws_root.join("target/release/ae_editor_app.exe"));
            candidates.push(ws_root.join("target/debug/ae_editor_app"));
            candidates.push(ws_root.join("target/debug/ae_editor_app.exe"));
        }
    }

    let mut newest_candidate: Option<(PathBuf, std::time::SystemTime)> = None;

    for candidate in &candidates {
        if candidate.is_file()
            && let Ok(meta) = candidate.metadata()
            && let Ok(modified) = meta.modified()
        {
            if let Some((_, best_time)) = &newest_candidate {
                if modified > *best_time {
                    newest_candidate = Some((candidate.clone(), modified));
                }
            } else {
                newest_candidate = Some((candidate.clone(), modified));
            }
        }
    }

    if let Some((best_path, _)) = newest_candidate {
        return Some(best_path);
    }

    None
}

/// Detects whether the launcher is executing within a Cargo workspace development tree.
///
/// Returns `Some(workspace_root)` if a valid Cargo workspace containing `Cargo.toml` is found,
/// or `None` if running as a standalone deployed binary outside the repository.
pub fn detect_dev_workspace_root() -> Option<PathBuf> {
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        let path = PathBuf::from(manifest);
        if let Some(ws_root) = path.parent().and_then(|p| p.parent())
            && ws_root.join("Cargo.toml").is_file()
        {
            return Some(ws_root.to_path_buf());
        }
    }

    let cwd = PathBuf::from(".");
    if cwd.join("Cargo.toml").is_file() {
        return Some(cwd);
    }

    let parent = PathBuf::from("..");
    if parent.join("Cargo.toml").is_file() {
        return Some(parent);
    }

    if let Ok(current_exe) = std::env::current_exe() {
        let mut cur = current_exe.parent();
        for _ in 0..4 {
            if let Some(dir) = cur {
                if dir.join("Cargo.toml").is_file() {
                    return Some(dir.to_path_buf());
                }
                cur = dir.parent();
            }
        }
    }

    None
}

/// Spawns the Aeon Studio Editor process for a project and terminates the launcher process immediately.
///
/// In development environments (when running within a Cargo workspace), it automatically invokes
/// `cargo run` targeting `ae_editor_app` with matching build profile (`--release` or debug) to guarantee
/// that any modified editor/app code is incrementally recompiled before launching.
///
/// In standalone production deployments, it directly executes the precompiled `ae_editor_app` binary
/// with zero cargo overhead.
pub fn launch_engine_and_exit(project_path: &Path, dimension_mode: &str) -> std::io::Result<()> {
    log::info!(
        "Launching Aeon Studio Editor for project: {:?} in {} mode",
        project_path,
        dimension_mode
    );

    let dev_ws_root = detect_dev_workspace_root();

    // Deployed bundles ship `ae_editor_app` directly beside `ae_launcher`. Always launch it
    // directly (even if extracted inside a directory tree containing an unrelated `Cargo.toml`),
    // while keeping incremental `cargo run` active for local `target/{debug,release}` dev builds.
    if let Some(sibling) = find_sibling_engine_binary()
        && should_launch_sibling_directly(&sibling, dev_ws_root.as_deref())
    {
        log::info!("Launching bundled Aeon Studio binary directly: {sibling:?}");
        return spawn_binary_and_exit(&sibling, project_path, dimension_mode);
    }

    // If running in a development workspace tree, force incremental build & launch via Cargo
    // to guarantee the editor binary is always 100% fresh and up to date.
    if let Some(ws_root) = dev_ws_root {
        let cargo_bin = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        let mut cmd = Command::new(cargo_bin);
        cmd.current_dir(ws_root);
        cmd.arg("run");
        if !cfg!(debug_assertions) {
            cmd.arg("--release");
        }
        cmd.arg("-p")
            .arg("ae_editor_app")
            .arg("--bin")
            .arg("ae_editor_app")
            .arg("--")
            .arg("--project")
            .arg(project_path)
            .arg("--mode")
            .arg(dimension_mode);

        log::info!("Executing Cargo build & run pipeline for ae_editor_app...");
        if let Ok(status) = cmd.status() {
            log::info!("Aeon Studio process terminated with status: {status:?}. Exiting launcher.");
            std::process::exit(status.code().unwrap_or(0));
        }
        log::warn!("Cargo invocation failed; falling back to direct binary resolution.");
    }

    if let Some(binary) = find_engine_binary() {
        return spawn_binary_and_exit(&binary, project_path, dimension_mode);
    }

    // Fallback: Run via cargo if binary not yet compiled directly in target
    let mut command = Command::new("cargo");
    command
        .arg("run")
        .arg("--bin")
        .arg("ae_editor_app")
        .arg("--")
        .arg("--project")
        .arg(project_path)
        .arg("--mode")
        .arg(dimension_mode);

    // Run child process synchronously and wait for it to complete so that
    // terminal input/output stays cleanly attached to the foreground process.
    let status = match command.status() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[AE_LAUNCHER ERROR] Failed to execute Aeon Engine binary: {e}");
            return Err(e);
        }
    };

    log::info!("Aeon Engine process terminated with status: {status:?}. Exiting launcher.");
    std::process::exit(status.code().unwrap_or(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies that `find_engine_binary` locates an existing engine binary in target directories.
    #[test]
    fn test_find_engine_binary_locates_target_executable() {
        if let Some(path) = find_engine_binary() {
            assert!(path.exists(), "Located binary path must exist on disk");
        } else {
            // In a clean environment where ae_editor_app binary has not yet been compiled,
            // find_engine_binary safely returns None, and the launcher relies on workspace detection.
            assert!(
                detect_dev_workspace_root().is_some(),
                "In absence of precompiled binary, workspace root must be detectable for cargo fallback"
            );
        }
    }

    /// Verifies that `detect_dev_workspace_root` locates the workspace root during testing.
    #[test]
    fn test_detect_dev_workspace_root_resolution() {
        let ws_root = detect_dev_workspace_root();
        assert!(
            ws_root.is_some(),
            "Workspace root must be resolvable in cargo test execution"
        );
        let root = ws_root.unwrap();
        assert!(
            root.join("Cargo.toml").exists(),
            "Resolved workspace root must contain Cargo.toml"
        );
    }

    #[test]
    fn test_should_launch_sibling_directly_prefers_bundled_binary_over_unrelated_cargo_toml() {
        let ws = Path::new("/home/user/my_rust_app");
        // Bundled release extracted inside another Rust project tree must launch directly.
        assert!(should_launch_sibling_directly(
            Path::new("/home/user/my_rust_app/aeon-engine/ae_editor_app"),
            Some(ws)
        ));
        assert!(should_launch_sibling_directly(
            Path::new("/home/user/Downloads/aeon-engine/ae_editor_app.exe"),
            None
        ));
        // Local dev builds inside `target/{debug,release}` keep incremental `cargo run`.
        assert!(!should_launch_sibling_directly(
            Path::new("/home/user/aeon/target/debug/ae_editor_app"),
            Some(ws)
        ));
        assert!(!should_launch_sibling_directly(
            Path::new("/home/user/aeon/target/release/ae_editor_app.exe"),
            Some(ws)
        ));
        // Without a detected workspace, even a `target/release` path launches directly.
        assert!(should_launch_sibling_directly(
            Path::new("/opt/target/release/ae_editor_app"),
            None
        ));
        // Boundary/degenerate paths never panic.
        assert!(!is_cargo_target_binary(Path::new("")));
        assert!(!is_cargo_target_binary(Path::new("/")));
        assert!(!is_cargo_target_binary(Path::new("ae_editor_app")));
    }
}
