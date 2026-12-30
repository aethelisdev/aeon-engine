// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Target platform definitions, toolchain preflight checks, and standalone runtime bundlers
//! for Linux (`x86_64-unknown-linux-gnu`), Windows (`x86_64-pc-windows-gnu` / `msvc`), and Android
//! (`aarch64-linux-android` + `GameActivity`).

pub mod android;
pub mod android_signing;
pub mod android_toolchain;
pub mod icon;
pub mod linux;
pub mod pe_resources;
pub mod windows;

use crate::error::{ExportError, ExportResult};
use ae_world::TargetTextureProfile;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Supported standalone desktop and mobile export targets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum ExportTarget {
    /// Native Linux ELF64 executable (`x86_64-unknown-linux-gnu`).
    #[default]
    LinuxX86_64,
    /// Windows PE64 executable cross-compiled with MinGW (`x86_64-pc-windows-gnu`).
    WindowsX86_64Gnu,
    /// Windows PE64 executable compiled with MSVC (`x86_64-pc-windows-msvc`).
    WindowsX86_64Msvc,
    /// Android ARM64 `GameActivity` dynamic library + Gradle APK project (`aarch64-linux-android`).
    AndroidArm64,
}

impl ExportTarget {
    /// Returns the Rust/Cargo target triple string.
    #[must_use]
    pub const fn cargo_triple(self) -> &'static str {
        match self {
            Self::LinuxX86_64 => "x86_64-unknown-linux-gnu",
            Self::WindowsX86_64Gnu => "x86_64-pc-windows-gnu",
            Self::WindowsX86_64Msvc => "x86_64-pc-windows-msvc",
            Self::AndroidArm64 => "aarch64-linux-android",
        }
    }

    /// Returns the output runtime binary filename for this target.
    #[must_use]
    pub const fn binary_filename(self) -> &'static str {
        match self {
            Self::LinuxX86_64 => "ae_runtime",
            Self::WindowsX86_64Gnu | Self::WindowsX86_64Msvc => "ae_runtime.exe",
            Self::AndroidArm64 => "libae_runtime_android.so",
        }
    }

    /// Returns a human-readable platform label for CLI and Editor UI displays.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::LinuxX86_64 => "Linux (x86_64)",
            Self::WindowsX86_64Gnu => "Windows (x86_64 MinGW)",
            Self::WindowsX86_64Msvc => "Windows (x86_64 MSVC)",
            Self::AndroidArm64 => "Android (ARM64 APK)",
        }
    }

    /// Returns `true` when this export target matches the current host OS and CPU architecture.
    #[must_use]
    pub const fn matches_host_platform(self) -> bool {
        match self {
            Self::LinuxX86_64 => cfg!(all(target_os = "linux", target_arch = "x86_64")),
            Self::WindowsX86_64Gnu | Self::WindowsX86_64Msvc => {
                cfg!(all(target_os = "windows", target_arch = "x86_64"))
            }
            Self::AndroidArm64 => false,
        }
    }

    /// Returns the GPU texture compression profile matched to this target platform.
    #[must_use]
    pub const fn texture_profile(self) -> TargetTextureProfile {
        match self {
            Self::LinuxX86_64 | Self::WindowsX86_64Gnu | Self::WindowsX86_64Msvc => {
                TargetTextureProfile::Desktop
            }
            Self::AndroidArm64 => TargetTextureProfile::MobileAndroid,
        }
    }
}

/// Result of verifying whether Rust target stdlib and system linker tools are installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreflightReport {
    /// Target triple evaluated.
    pub target: ExportTarget,
    /// `true` when `rustup target list --installed` includes `target.cargo_triple()`.
    pub rustup_target_installed: bool,
    /// `true` when a compatible C/system linker binary is reachable in `PATH`.
    pub linker_available: bool,
    /// Actionable install commands or diagnostics when checks fail.
    pub missing_hints: Vec<String>,
}

impl PreflightReport {
    /// Returns `true` when all toolchain prerequisites are satisfied.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.rustup_target_installed && self.linker_available
    }
}

/// Checks `rustup` target installation and linker availability for `target`.
#[must_use]
pub fn preflight_check(target: ExportTarget) -> PreflightReport {
    let triple = target.cargo_triple();
    let rustup_target_installed = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .ok()
        .filter(|out| out.status.success())
        .is_some_and(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|line| line.trim() == triple)
        });

    let linker_available = match target {
        ExportTarget::LinuxX86_64 => command_succeeds("cc", &["--version"]),
        ExportTarget::WindowsX86_64Gnu => {
            command_succeeds("x86_64-w64-mingw32-gcc", &["--version"])
        }
        ExportTarget::WindowsX86_64Msvc => {
            cfg!(target_os = "windows")
                || command_succeeds("lld-link", &["--version"])
                || command_succeeds("cargo-xwin", &["--version"])
        }
        ExportTarget::AndroidArm64 => {
            android_toolchain::detect_android_toolchain().has_ndk_linker()
        }
    };

    let mut missing_hints = Vec::new();
    if !rustup_target_installed {
        missing_hints.push(format!("Install target stdlib: rustup target add {triple}"));
    }
    if !linker_available {
        let hint = match target {
            ExportTarget::LinuxX86_64 => "Install system C linker (e.g. gcc/clang)".to_string(),
            ExportTarget::WindowsX86_64Gnu => {
                "Install MinGW cross-linker (e.g. x86_64-w64-mingw32-gcc / mingw-w64)".to_string()
            }
            ExportTarget::WindowsX86_64Msvc => {
                "Windows MSVC target requires Windows host link.exe or lld-link / cargo-xwin"
                    .to_string()
            }
            ExportTarget::AndroidArm64 => {
                "Install Android NDK (set ANDROID_HOME or ANDROID_NDK_HOME so aarch64-linux-android clang/ar are detected)".to_string()
            }
        };
        missing_hints.push(hint);
    }

    PreflightReport {
        target,
        rustup_target_installed,
        linker_available,
        missing_hints,
    }
}

fn command_succeeds(program: &str, args: &[&str]) -> bool {
    Command::new(program)
        .args(args)
        .output()
        .is_ok_and(|out| out.status.success())
}

/// Returns the exact `cargo build` argument list for building `target`'s runtime binary.
///
/// Enforces Android ARM64 builds strictly against `ae_runtime_android` (`backend-wasmi`-only
/// runtime profile without Cranelift/Wasmtime or live file watcher dependencies).
#[must_use]
pub fn runtime_cargo_build_args(
    target: ExportTarget,
    triple: &str,
    profile: crate::preset::ExportBuildProfile,
) -> Vec<&str> {
    let package_name = if target == ExportTarget::AndroidArm64 {
        "ae_runtime_android"
    } else {
        "ae_runtime"
    };
    let mut args = vec!["build"];
    if matches!(profile, crate::preset::ExportBuildProfile::Release) {
        args.push("--release");
    }
    args.extend(["-p", package_name, "--target", triple, "--locked"]);
    args
}

/// Returns ordered candidate paths for a prebuilt runtime binary matching `target`.
///
/// Only includes `exe_dir/<binary_filename>` when `target` matches the current host OS/arch
/// so a native binary is never mistaken for a cross-target executable.
fn prebuilt_runtime_candidates(
    exe_dir: Option<&Path>,
    workspace_root: &Path,
    target: ExportTarget,
) -> Vec<PathBuf> {
    let triple = target.cargo_triple();
    let filename = target.binary_filename();
    let mut candidates = Vec::with_capacity(4);
    if let Some(dir) = exe_dir {
        candidates.push(dir.join("export_templates").join(triple).join(filename));
        candidates.push(dir.join("templates").join(triple).join(filename));
    }
    candidates.push(
        workspace_root
            .join("export_templates")
            .join(triple)
            .join(filename),
    );
    if target.matches_host_platform()
        && let Some(dir) = exe_dir
    {
        candidates.push(dir.join(filename));
    }
    candidates
}

/// Locates a prebuilt runtime binary for `target` in export template directories or beside the
/// running editor executable (when `target` matches the host platform).
#[must_use]
pub fn find_prebuilt_runtime(workspace_root: &Path, target: ExportTarget) -> Option<PathBuf> {
    let exe_path = std::env::current_exe().ok();
    let exe_dir = exe_path.as_deref().and_then(Path::parent);
    prebuilt_runtime_candidates(exe_dir, workspace_root, target)
        .into_iter()
        .find(|p| p.is_file())
}

/// Returns `true` when `workspace_root` contains the engine runtime crate source manifest.
#[must_use]
pub fn has_runtime_workspace(workspace_root: &Path) -> bool {
    workspace_root
        .join("crates/ae_runtime/Cargo.toml")
        .is_file()
}

/// Resolves a runtime binary for desktop targets by compiling from source inside an engine
/// workspace, or reusing a prebuilt binary in standalone release deployments without Cargo.
///
/// Returns `(binary_path, used_prebuilt)`.
pub(crate) fn resolve_or_build_runtime_binary(
    workspace_root: &Path,
    target: ExportTarget,
    profile: crate::preset::ExportBuildProfile,
) -> ExportResult<(PathBuf, bool)> {
    if has_runtime_workspace(workspace_root) {
        let built = build_runtime_binary(workspace_root, target, profile)?;
        return Ok((built, false));
    }
    if let Some(prebuilt) = find_prebuilt_runtime(workspace_root, target) {
        return Ok((prebuilt, true));
    }
    Err(ExportError::ToolchainMissing(format!(
        "No engine source workspace or prebuilt {} found for {} (place {} beside the editor or under export_templates/{}/)",
        target.binary_filename(),
        target.display_name(),
        target.binary_filename(),
        target.cargo_triple(),
    )))
}

/// Invokes `cargo build` for `<runtime_pkg>` inside `workspace_root` (injecting NDK toolchain
/// variables for Android) and returns the built binary path.
pub(crate) fn build_runtime_binary(
    workspace_root: &Path,
    target: ExportTarget,
    profile: crate::preset::ExportBuildProfile,
) -> ExportResult<PathBuf> {
    let report = preflight_check(target);
    if !report.is_ready() {
        return Err(ExportError::ToolchainMissing(
            report.missing_hints.join("; "),
        ));
    }

    let triple = target.cargo_triple();
    let args = runtime_cargo_build_args(target, triple, profile);
    let package_name = if target == ExportTarget::AndroidArm64 {
        "ae_runtime_android"
    } else {
        "ae_runtime"
    };

    let mut cmd = Command::new("cargo");
    cmd.current_dir(workspace_root).args(&args);

    if target == ExportTarget::AndroidArm64 {
        let android_tools = android_toolchain::detect_android_toolchain();
        if let Some(ref cc) = android_tools.cc_clang {
            cmd.env("CC_aarch64_linux_android", cc);
            cmd.env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", cc);
        }
        if let Some(ref cxx) = android_tools.cxx_clangxx {
            cmd.env("CXX_aarch64_linux_android", cxx);
        }
        if let Some(ref ar) = android_tools.llvm_ar {
            cmd.env("AR_aarch64_linux_android", ar);
        }
    }

    let status = cmd.status()?;

    if !status.success() {
        return Err(ExportError::CargoBuildFailed(format!(
            "cargo build ({}) -p {package_name} --target {triple} exited with {status}",
            profile.display_name()
        )));
    }

    let built_bin = workspace_root
        .join("target")
        .join(triple)
        .join(profile.target_subdir())
        .join(target.binary_filename());
    if !built_bin.is_file() {
        return Err(ExportError::CargoBuildFailed(format!(
            "Expected runtime binary not found at {}",
            built_bin.display()
        )));
    }

    Ok(built_bin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_android_target_uses_wasmi_only_runtime_package_without_wasmtime_flags() {
        let args = runtime_cargo_build_args(
            ExportTarget::AndroidArm64,
            ExportTarget::AndroidArm64.cargo_triple(),
            crate::preset::ExportBuildProfile::Release,
        );
        assert!(args.contains(&"ae_runtime_android"));
        assert!(args.contains(&"--release"));
        assert!(!args.iter().any(|a| a.contains("wasmtime")));

        let linux_dbg = runtime_cargo_build_args(
            ExportTarget::LinuxX86_64,
            ExportTarget::LinuxX86_64.cargo_triple(),
            crate::preset::ExportBuildProfile::Debug,
        );
        assert!(linux_dbg.contains(&"ae_runtime"));
        assert!(!linux_dbg.contains(&"--release"));
    }

    #[test]
    fn test_prebuilt_runtime_candidates_respect_template_priority_and_host_guard() {
        let exe_dir = Path::new("/opt/aeon");
        let ws_root = Path::new("/tmp/project");

        let linux = prebuilt_runtime_candidates(Some(exe_dir), ws_root, ExportTarget::LinuxX86_64);
        assert_eq!(
            linux[0],
            PathBuf::from("/opt/aeon/export_templates/x86_64-unknown-linux-gnu/ae_runtime")
        );
        assert_eq!(
            linux[1],
            PathBuf::from("/opt/aeon/templates/x86_64-unknown-linux-gnu/ae_runtime")
        );
        assert_eq!(
            linux[2],
            PathBuf::from("/tmp/project/export_templates/x86_64-unknown-linux-gnu/ae_runtime")
        );

        let android =
            prebuilt_runtime_candidates(Some(exe_dir), ws_root, ExportTarget::AndroidArm64);
        assert!(
            !android
                .iter()
                .any(|p| p == Path::new("/opt/aeon/libae_runtime_android.so"))
        );
    }

    #[test]
    fn test_resolve_or_build_runtime_uses_prebuilt_and_errors_when_missing() {
        let unique = format!(
            "ae_export_prebuilt_test_{}_{}",
            std::process::id(),
            ExportTarget::WindowsX86_64Msvc.cargo_triple()
        );
        let root = std::env::temp_dir().join(unique);
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("mkdir");

        // Negative: neither source workspace nor prebuilt binary exists.
        let missing = resolve_or_build_runtime_binary(
            &root,
            ExportTarget::WindowsX86_64Msvc,
            crate::preset::ExportBuildProfile::Release,
        );
        assert!(matches!(missing, Err(ExportError::ToolchainMissing(_))));

        // Positive: standalone workspace resolves template without invoking cargo.
        let tpl_dir = root
            .join("export_templates")
            .join(ExportTarget::WindowsX86_64Msvc.cargo_triple());
        std::fs::create_dir_all(&tpl_dir).expect("mkdir tpl");
        let tpl_bin = tpl_dir.join(ExportTarget::WindowsX86_64Msvc.binary_filename());
        std::fs::write(&tpl_bin, b"stub-exe").expect("write stub");

        let resolved = resolve_or_build_runtime_binary(
            &root,
            ExportTarget::WindowsX86_64Msvc,
            crate::preset::ExportBuildProfile::Release,
        )
        .expect("should resolve prebuilt template");
        assert_eq!(resolved, (tpl_bin, true));

        let _ = std::fs::remove_dir_all(&root);
    }
}
