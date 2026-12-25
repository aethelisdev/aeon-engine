// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Android SDK/NDK/JDK toolchain discovery, smart prebuilt `libae_runtime_android.so`
//! freshness validation, and SHA-256 verified one-time Gradle bootstrapper.

use crate::error::{ExportError, ExportResult};
use crate::targets::{ExportTarget, build_runtime_binary};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

/// Gradle binary distribution version compatible with JDK 17 through JDK 25 and AGP 9.0.x.
pub const GRADLE_VERSION: &str = "9.3.1";
/// Official HTTPS distribution archive URL for [`GRADLE_VERSION`].
pub const GRADLE_DIST_URL: &str = "https://services.gradle.org/distributions/gradle-9.3.1-bin.zip";
/// Verified official SHA-256 checksum for `gradle-9.3.1-bin.zip`.
pub const GRADLE_DIST_SHA256: &str =
    "b266d5ff6b90eada6dc3b20cb090e3731302e553a27c5d3e4df1f0d76beaff06";
/// Android Gradle Plugin version matching [`GRADLE_VERSION`] and Build-Tools `36.0.0`.
pub const ANDROID_GRADLE_PLUGIN_VERSION: &str = "9.0.1";

/// Discovered host Android SDK, NDK LLVM compilers, JDK home, and cached Gradle CLI paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidToolchain {
    /// Root Android SDK directory (from `ANDROID_HOME`, `ANDROID_SDK_ROOT`, or standard default).
    pub sdk_root: Option<PathBuf>,
    /// Root Android NDK directory (from `ANDROID_NDK_HOME`, `ANDROID_NDK_ROOT`, or `<sdk>/ndk/*`).
    pub ndk_root: Option<PathBuf>,
    /// `aarch64-linux-android*-clang` C compiler used for NDK builds and Cargo linking.
    pub cc_clang: Option<PathBuf>,
    /// `aarch64-linux-android*-clang++` C++ compiler (required by `oboe` / `cc-rs`).
    pub cxx_clangxx: Option<PathBuf>,
    /// NDK `llvm-ar` archiver.
    pub llvm_ar: Option<PathBuf>,
    /// Detected `JAVA_HOME` supporting Gradle `9.3.1`.
    pub java_home: Option<PathBuf>,
    /// Optional `gradle` executable found on `PATH` or inside `~/.aeon/tools/gradle/`.
    pub gradle_bin: Option<PathBuf>,
}

impl AndroidToolchain {
    /// Returns `true` when an NDK clang compiler and archiver for `aarch64-linux-android` exist.
    #[must_use]
    pub fn has_ndk_linker(&self) -> bool {
        self.cc_clang.is_some() && self.cxx_clangxx.is_some() && self.llvm_ar.is_some()
    }
}

/// Discovers installed Android SDK, NDK LLVM toolchain, JDK home, and local/cached Gradle CLI
/// without hardcoded machine paths.
#[must_use]
pub fn detect_android_toolchain() -> AndroidToolchain {
    let sdk_root = detect_sdk_root();
    let ndk_root = detect_ndk_root(sdk_root.as_deref());
    let (cc_clang, cxx_clangxx, llvm_ar) = ndk_root
        .as_deref()
        .map(find_ndk_llvm_tools)
        .unwrap_or((None, None, None));
    let java_home = detect_java_home();
    let gradle_bin = find_cached_or_system_gradle();

    AndroidToolchain {
        sdk_root,
        ndk_root,
        cc_clang,
        cxx_clangxx,
        llvm_ar,
        java_home,
        gradle_bin,
    }
}

/// Selects the highest stable integer Android SDK platform installed under `<sdk>/platforms/`
/// (such as `android-36` -> `36`), defaulting to `36` when none is enumerated.
#[must_use]
pub fn detect_compile_sdk_version(sdk_root: Option<&Path>) -> u32 {
    let Some(root) = sdk_root else {
        return 36;
    };
    let platforms_dir = root.join("platforms");
    let Ok(entries) = std::fs::read_dir(platforms_dir) else {
        return 36;
    };
    let mut best: Option<u32> = None;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(raw) = name.to_str() else {
            continue;
        };
        if let Some(rest) = raw.strip_prefix("android-")
            && let Ok(api) = rest.parse::<u32>()
        {
            best = Some(best.map_or(api, |prev| prev.max(api)));
        }
    }
    best.unwrap_or(36)
}

/// Returns a usable `libae_runtime_android.so` path for `arm64-v8a` packaging, skipping
/// `cargo build` whenever an up-to-date release `.so` or prebuilt template already exists.
///
/// # Errors
/// Returns [`ExportError`] if Cargo/NDK compilation is needed and fails or produces no `.so`.
pub fn resolve_or_build_android_so(
    workspace_root: &Path,
    profile: crate::preset::ExportBuildProfile,
) -> ExportResult<(PathBuf, bool)> {
    let target_so = workspace_root
        .join("target")
        .join(ExportTarget::AndroidArm64.cargo_triple())
        .join(profile.target_subdir())
        .join(ExportTarget::AndroidArm64.binary_filename());

    if workspace_root.join("Cargo.toml").is_file() {
        if is_android_so_up_to_date(workspace_root, &target_so) {
            log::info!(
                "Reusing up-to-date Android runtime library without recompiling: {}",
                target_so.display()
            );
            mirror_prebuilt_template(&target_so);
            return Ok((target_so, true));
        }

        let compiled = build_runtime_binary(workspace_root, ExportTarget::AndroidArm64, profile)?;
        mirror_prebuilt_template(&compiled);
        return Ok((compiled, false));
    }

    for prebuilt in prebuilt_template_candidates(workspace_root) {
        if prebuilt.is_file() {
            log::info!(
                "Using prebuilt Android runtime template: {}",
                prebuilt.display()
            );
            return Ok((prebuilt, true));
        }
    }

    Err(ExportError::ToolchainMissing(
        "No workspace Cargo.toml or prebuilt arm64-v8a libae_runtime_android.so template found"
            .to_string(),
    ))
}

/// Returns `true` when `so_path` exists and its modification time is newer than or equal to
/// all Rust source files and manifests in `workspace_root`.
#[must_use]
pub fn is_android_so_up_to_date(workspace_root: &Path, so_path: &Path) -> bool {
    let Ok(so_meta) = std::fs::metadata(so_path) else {
        return false;
    };
    let Ok(so_mtime) = so_meta.modified() else {
        return false;
    };

    let Some(newest_src) = newest_workspace_source_mtime(workspace_root) else {
        return false;
    };
    newest_src <= so_mtime
}

/// Ensures a Gradle executable is available by checking `PATH`, then `~/.aeon/tools/gradle/`,
/// and otherwise downloading [`GRADLE_DIST_URL`], verifying [`GRADLE_DIST_SHA256`], and extracting
/// once into the Aeon tools cache.
///
/// # Errors
/// Returns a descriptive error message when downloading, checksum verification, or unzipping fails.
pub fn ensure_gradle_executable() -> Result<PathBuf, String> {
    if let Some(existing) = find_cached_or_system_gradle() {
        return Ok(existing);
    }
    let tools_root = aeon_tools_dir().ok_or_else(|| {
        "Unable to resolve HOME/LOCALAPPDATA directory for Gradle tool cache".to_string()
    })?;
    bootstrap_gradle_into(&tools_root)
}

/// Returns the root Aeon tool cache directory (`AEON_TOOLS_DIR` override or `~/.aeon/tools`).
#[must_use]
pub fn aeon_tools_dir() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("AEON_TOOLS_DIR") {
        let path = PathBuf::from(explicit);
        if !path.as_os_str().is_empty() {
            return Some(path);
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        return Some(PathBuf::from(home).join(".aeon").join("tools"));
    }
    std::env::var_os("LOCALAPPDATA").map(|local| PathBuf::from(local).join("Aeon").join("tools"))
}

fn find_cached_or_system_gradle() -> Option<PathBuf> {
    let bin_name = gradle_binary_name();
    if let Some(on_path) = find_on_path(bin_name) {
        return Some(on_path);
    }
    let cached = aeon_tools_dir()?
        .join("gradle")
        .join(format!("gradle-{GRADLE_VERSION}"))
        .join("bin")
        .join(bin_name);
    cached.is_file().then_some(cached)
}

fn bootstrap_gradle_into(tools_root: &Path) -> Result<PathBuf, String> {
    let gradle_cache = tools_root.join("gradle");
    let final_dir = gradle_cache.join(format!("gradle-{GRADLE_VERSION}"));
    let bin_name = gradle_binary_name();
    let final_bin = final_dir.join("bin").join(bin_name);
    if final_bin.is_file() {
        return Ok(final_bin);
    }

    std::fs::create_dir_all(&gradle_cache)
        .map_err(|e| format!("Failed to create Gradle cache dir: {e}"))?;

    let zip_part = gradle_cache.join(format!("gradle-{GRADLE_VERSION}-bin.zip.part"));
    let stage_dir = gradle_cache.join(format!("stage_{}", std::process::id()));
    let _ = std::fs::remove_file(&zip_part);
    let _ = std::fs::remove_dir_all(&stage_dir);

    log::info!(
        "Bootstrapping Gradle {GRADLE_VERSION} into {}",
        final_dir.display()
    );
    let download_res = download_url_to_file(GRADLE_DIST_URL, &zip_part);
    if let Err(err) = download_res {
        let _ = std::fs::remove_file(&zip_part);
        return Err(err);
    }

    if let Err(err) = verify_sha256(&zip_part, GRADLE_DIST_SHA256) {
        let _ = std::fs::remove_file(&zip_part);
        return Err(err);
    }

    if let Err(err) = extract_zip_archive(&zip_part, &stage_dir) {
        let _ = std::fs::remove_file(&zip_part);
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(err);
    }
    let _ = std::fs::remove_file(&zip_part);

    let extracted_root = stage_dir.join(format!("gradle-{GRADLE_VERSION}"));
    if !extracted_root.is_dir() {
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(format!(
            "Extracted Gradle archive did not contain gradle-{GRADLE_VERSION}/ directory"
        ));
    }

    if final_dir.exists() {
        let _ = std::fs::remove_dir_all(&final_dir);
    }
    std::fs::rename(&extracted_root, &final_dir)
        .map_err(|e| format!("Failed to stage Gradle distribution: {e}"))?;
    let _ = std::fs::remove_dir_all(&stage_dir);

    if !final_bin.is_file() {
        return Err(format!(
            "Gradle binary missing after extraction at {}",
            final_bin.display()
        ));
    }
    Ok(final_bin)
}

fn download_url_to_file(url: &str, dest: &Path) -> Result<(), String> {
    let status = if cfg!(windows) {
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Invoke-WebRequest -Uri '{}' -OutFile '{}'",
                    url,
                    dest.display()
                ),
            ])
            .status()
    } else {
        Command::new("curl")
            .args(["-fL", "--retry", "2", "--connect-timeout", "15", "-o"])
            .arg(dest)
            .arg(url)
            .status()
    }
    .map_err(|e| format!("Failed to invoke downloader for Gradle: {e}"))?;

    if !status.success() {
        return Err(format!("Gradle download exited with status {status}"));
    }
    Ok(())
}

fn verify_sha256(file_path: &Path, expected_hex: &str) -> Result<(), String> {
    let output = if cfg!(target_os = "macos") {
        Command::new("shasum")
            .args(["-a", "256"])
            .arg(file_path)
            .output()
    } else if cfg!(windows) {
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "(Get-FileHash -Algorithm SHA256 '{}').Hash",
                    file_path.display()
                ),
            ])
            .output()
    } else {
        Command::new("sha256sum").arg(file_path).output()
    }
    .map_err(|e| format!("Failed to run SHA-256 verification tool: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "SHA-256 check exited with status {}",
            output.status
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let actual = parse_sha256_hex(&stdout)
        .ok_or_else(|| "Unable to parse SHA-256 checksum output".to_string())?;
    if !actual.eq_ignore_ascii_case(expected_hex) {
        return Err(format!(
            "Gradle archive SHA-256 mismatch: expected {expected_hex}, got {actual}"
        ));
    }
    Ok(())
}

/// Extracts the leading 64-character hexadecimal SHA-256 token emitted by `sha256sum`, `shasum`,
/// or `Get-FileHash`.
#[must_use]
pub fn parse_sha256_hex(output: &str) -> Option<String> {
    let token = output.split_whitespace().next()?.trim();
    if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(token.to_ascii_lowercase())
    } else {
        None
    }
}

fn extract_zip_archive(zip_path: &Path, dest_dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create Gradle extract directory: {e}"))?;
    let status = if cfg!(windows) {
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
                    zip_path.display(),
                    dest_dir.display()
                ),
            ])
            .status()
    } else {
        Command::new("unzip")
            .args(["-q"])
            .arg(zip_path)
            .arg("-d")
            .arg(dest_dir)
            .status()
    }
    .map_err(|e| format!("Failed to execute archive extractor for Gradle: {e}"))?;

    if !status.success() {
        return Err(format!("Gradle archive extraction exited with {status}"));
    }
    Ok(())
}

fn mirror_prebuilt_template(so_path: &Path) {
    let Some(tools_dir) = aeon_tools_dir() else {
        return;
    };
    let dst_dir = tools_dir
        .join("templates")
        .join("android")
        .join("arm64-v8a");
    if std::fs::create_dir_all(&dst_dir).is_ok() {
        let _ = std::fs::copy(so_path, dst_dir.join("libae_runtime_android.so"));
    }
}

fn prebuilt_template_candidates(workspace_root: &Path) -> Vec<PathBuf> {
    let mut out = vec![
        workspace_root
            .join("tools")
            .join("android")
            .join("arm64-v8a")
            .join("libae_runtime_android.so"),
    ];
    if let Some(tools_dir) = aeon_tools_dir() {
        out.push(
            tools_dir
                .join("templates")
                .join("android")
                .join("arm64-v8a")
                .join("libae_runtime_android.so"),
        );
    }
    out
}

fn newest_workspace_source_mtime(workspace_root: &Path) -> Option<SystemTime> {
    let mut newest: Option<SystemTime> = None;
    for manifest in ["Cargo.toml", "Cargo.lock"] {
        if let Ok(meta) = std::fs::metadata(workspace_root.join(manifest))
            && let Ok(t) = meta.modified()
        {
            newest = Some(newest.map_or(t, |prev| prev.max(t)));
        }
    }

    let crates_dir = workspace_root.join("crates");
    let Ok(entries) = std::fs::read_dir(crates_dir) else {
        return newest;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let is_editor_or_tooling = name == "ae_editor"
            || name == "ae_editor_ui"
            || name == "ae_editor_app"
            || name == "ae_export"
            || name == "ae_launcher"
            || name == "ae_mcp"
            || name == "ae_uidesign";
        if path.is_dir() && !is_editor_or_tooling {
            collect_crate_newest_mtime(&path, &mut newest);
        }
    }
    newest
}

fn collect_crate_newest_mtime(dir: &Path, newest: &mut Option<SystemTime>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if path.is_dir() {
            let skip = name == "target" || name == ".git" || name == "dist_export";
            if !skip {
                collect_crate_newest_mtime(&path, newest);
            }
            continue;
        }
        let is_watched = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext == "rs" || ext == "toml" || ext == "wgsl");
        if is_watched
            && let Ok(meta) = entry.metadata()
            && let Ok(t) = meta.modified()
        {
            *newest = Some(newest.map_or(t, |prev| prev.max(t)));
        }
    }
}

fn detect_sdk_root() -> Option<PathBuf> {
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(val) = std::env::var_os(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let candidate = PathBuf::from(home).join("Android").join("Sdk");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let candidate = PathBuf::from(local).join("Android").join("Sdk");
        if candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

fn detect_ndk_root(sdk_root: Option<&Path>) -> Option<PathBuf> {
    for var in ["ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"] {
        if let Some(val) = std::env::var_os(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return Some(p);
            }
        }
    }
    let ndk_parent = sdk_root?.join("ndk");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(ndk_parent)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    versions.sort();
    versions.pop()
}

fn find_ndk_llvm_tools(ndk_root: &Path) -> (Option<PathBuf>, Option<PathBuf>, Option<PathBuf>) {
    let prebuilt_dir = ndk_root.join("toolchains").join("llvm").join("prebuilt");
    let host_tag = if cfg!(target_os = "windows") {
        "windows-x86_64"
    } else if cfg!(target_os = "macos") {
        "darwin-x86_64"
    } else {
        "linux-x86_64"
    };
    let bin_dir = prebuilt_dir.join(host_tag).join("bin");
    if !bin_dir.is_dir() {
        return (None, None, None);
    }

    let ar_name = if cfg!(windows) {
        "llvm-ar.exe"
    } else {
        "llvm-ar"
    };
    let llvm_ar = bin_dir
        .join(ar_name)
        .is_file()
        .then(|| bin_dir.join(ar_name));

    let ext = if cfg!(windows) { ".cmd" } else { "" };
    for api in [24u32, 26, 28, 30, 31, 33, 34, 35, 36, 21] {
        let cc = bin_dir.join(format!("aarch64-linux-android{api}-clang{ext}"));
        let cxx = bin_dir.join(format!("aarch64-linux-android{api}-clang++{ext}"));
        if cc.is_file() && cxx.is_file() {
            return (Some(cc), Some(cxx), llvm_ar);
        }
    }
    (None, None, llvm_ar)
}

fn detect_java_home() -> Option<PathBuf> {
    let java_bin_name = if cfg!(windows) { "java.exe" } else { "java" };
    if let Some(val) = std::env::var_os("JAVA_HOME") {
        let path = PathBuf::from(val);
        if path.join("bin").join(java_bin_name).is_file() {
            return Some(path);
        }
    }
    for candidate in [
        "/usr/lib/jvm/java-21-openjdk",
        "/usr/lib/jvm/java-25-openjdk",
        "/usr/lib/jvm/java-17-openjdk",
        "/usr/lib/jvm/default",
    ] {
        let path = PathBuf::from(candidate);
        if path.join("bin").join(java_bin_name).is_file() {
            return Some(path);
        }
    }
    None
}

const fn gradle_binary_name() -> &'static str {
    if cfg!(windows) {
        "gradle.bat"
    } else {
        "gradle"
    }
}

fn find_on_path(binary_name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        let full = dir.join(binary_name);
        if full.is_file() {
            return Some(full);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_sha256_hex_validates_format_and_rejects_malformed() {
        let sample =
            "b266d5ff6b90eada6dc3b20cb090e3731302e553a27c5d3e4df1f0d76beaff06  gradle.zip\n";
        assert_eq!(
            parse_sha256_hex(sample).as_deref(),
            Some("b266d5ff6b90eada6dc3b20cb090e3731302e553a27c5d3e4df1f0d76beaff06")
        );
        assert!(parse_sha256_hex("short_hash  gradle.zip").is_none());
        assert!(
            parse_sha256_hex("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz")
                .is_none()
        );
    }

    #[test]
    fn test_detect_compile_sdk_version_picks_highest_integer_platform() {
        let root = std::env::temp_dir().join("ae_android_sdk_detect_test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("platforms/android-34")).expect("mkdir 34");
        std::fs::create_dir_all(root.join("platforms/android-36")).expect("mkdir 36");
        std::fs::create_dir_all(root.join("platforms/android-37.0")).expect("mkdir preview");

        assert_eq!(detect_compile_sdk_version(Some(&root)), 36);
        assert_eq!(detect_compile_sdk_version(None), 36);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn test_is_android_so_up_to_date_tracks_source_and_manifest_mtime() {
        let root = std::env::temp_dir().join("ae_android_so_mtime_test");
        let _ = std::fs::remove_dir_all(&root);
        let src_dir = root.join("crates/demo/src");
        let so_dir = root.join("target/aarch64-linux-android/release");
        std::fs::create_dir_all(&src_dir).expect("mkdir src");
        std::fs::create_dir_all(&so_dir).expect("mkdir so");

        let rs_file = src_dir.join("lib.rs");
        let cargo_toml = root.join("Cargo.toml");
        std::fs::write(&cargo_toml, "[workspace]\n").expect("write toml");
        std::fs::write(&rs_file, "pub fn x() {}\n").expect("write rs");

        std::thread::sleep(std::time::Duration::from_millis(25));
        let so_path = so_dir.join("libae_runtime_android.so");
        std::fs::write(&so_path, b"ELF_SO").expect("write so");
        assert!(is_android_so_up_to_date(&root, &so_path));

        // Touching source file newer than .so invalidates cached binary cleanly
        std::thread::sleep(std::time::Duration::from_millis(25));
        std::fs::write(&rs_file, "pub fn x() -> u32 { 1 }\n").expect("update rs");
        assert!(!is_android_so_up_to_date(&root, &so_path));

        assert!(!is_android_so_up_to_date(&root, &root.join("missing.so")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
