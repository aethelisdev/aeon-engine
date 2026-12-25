// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Android release signing configuration validation, environment-driven Gradle block
//! generation, output format task mapping, and `keytool` keystore creation helper.

use crate::error::{ExportError, ExportResult};
use crate::preset::{
    AndroidOutputFormat, AndroidSigningConfig, AndroidSigningSecrets, ExportBuildProfile,
};
use std::path::Path;
use std::process::Command;

/// Environment variable passing the keystore path to Gradle without writing secrets to disk.
pub const ENV_KEYSTORE_PATH: &str = "AEON_ANDROID_KEYSTORE_PATH";
/// Environment variable passing the signing key alias to Gradle.
pub const ENV_KEY_ALIAS: &str = "AEON_ANDROID_KEY_ALIAS";
/// Environment variable passing the keystore password to Gradle.
pub const ENV_STORE_PASSWORD: &str = "AEON_ANDROID_STORE_PASSWORD";
/// Environment variable passing the key password to Gradle.
pub const ENV_KEY_PASSWORD: &str = "AEON_ANDROID_KEY_PASSWORD";

/// Resolves keystore and key passwords from transient in-memory secrets with environment fallback.
/// When `key_password` is blank, reuses `store_password` (standard PKCS12/JKS behavior).
#[must_use]
pub fn resolve_signing_passwords(secrets: &AndroidSigningSecrets) -> (String, String) {
    let store_pass = if !secrets.store_password.is_empty() {
        secrets.store_password.clone()
    } else {
        std::env::var(ENV_STORE_PASSWORD).unwrap_or_default()
    };
    let key_pass = if !secrets.key_password.is_empty() {
        secrets.key_password.clone()
    } else {
        std::env::var(ENV_KEY_PASSWORD)
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| store_pass.clone())
    };
    (store_pass, key_pass)
}

/// Validates release signing prerequisites before invoking Gradle and returns `(store_pass, key_pass)`.
pub fn validate_release_signing(
    config: &AndroidSigningConfig,
    secrets: &AndroidSigningSecrets,
) -> ExportResult<(String, String)> {
    if config.keystore_path.as_os_str().is_empty() || !config.keystore_path.is_file() {
        return Err(ExportError::ProjectNotFound(format!(
            "Android signing keystore not found: {}",
            config.keystore_path.display()
        )));
    }
    if config.key_alias.trim().is_empty() {
        return Err(ExportError::ProjectNotFound(
            "Android signing key alias cannot be empty.".to_string(),
        ));
    }
    let (store_pass, key_pass) = resolve_signing_passwords(secrets);
    if store_pass.is_empty() {
        return Err(ExportError::ProjectNotFound(format!(
            "Android keystore password missing (enter in Export window or set {ENV_STORE_PASSWORD})."
        )));
    }
    Ok((store_pass, key_pass))
}

/// Returns `(gradle_task, relative_output_artifact, output_filename_suffix)` for the given
/// Android build profile, signing flag, and output format (`APK` vs `AAB`).
#[must_use]
pub const fn gradle_task_and_output(
    profile: ExportBuildProfile,
    signing_enabled: bool,
    format: AndroidOutputFormat,
) -> (&'static str, &'static str, &'static str) {
    let is_release = matches!(profile, ExportBuildProfile::Release) || signing_enabled;
    match (format, is_release) {
        (AndroidOutputFormat::Apk, true) => (
            "assembleRelease",
            "outputs/apk/release/app-release.apk",
            "-release.apk",
        ),
        (AndroidOutputFormat::Apk, false) => (
            "assembleDebug",
            "outputs/apk/debug/app-debug.apk",
            "-debug.apk",
        ),
        (AndroidOutputFormat::Aab, true) => (
            "bundleRelease",
            "outputs/bundle/release/app-release.aab",
            "-release.aab",
        ),
        (AndroidOutputFormat::Aab, false) => (
            "bundleDebug",
            "outputs/bundle/debug/app-debug.aab",
            "-debug.aab",
        ),
    }
}

/// Generates a secret-free Kotlin DSL `signingConfigs` / `buildTypes` block reading credentials
/// strictly from environment variables at Gradle execution time.
#[must_use]
pub const fn render_release_signing_gradle_block() -> &'static str {
    "    signingConfigs {\n\
        create(\"release\") {\n\
            val ksPath = System.getenv(\"AEON_ANDROID_KEYSTORE_PATH\")\n\
            if (!ksPath.isNullOrBlank()) {\n\
                storeFile = file(ksPath)\n\
            }\n\
            storePassword = System.getenv(\"AEON_ANDROID_STORE_PASSWORD\") ?: \"\"\n\
            keyAlias = System.getenv(\"AEON_ANDROID_KEY_ALIAS\") ?: \"\"\n\
            keyPassword = System.getenv(\"AEON_ANDROID_KEY_PASSWORD\") ?: \"\"\n\
        }\n\
    }\n\n\
    buildTypes {\n\
        getByName(\"release\") {\n\
            isMinifyEnabled = false\n\
            signingConfig = signingConfigs.getByName(\"release\")\n\
        }\n\
    }\n\n"
}

/// Parameters for generating a PKCS12 Android release signing keystore via JDK `keytool`.
pub struct KeystoreGenRequest<'a> {
    /// Destination `.jks`/`.keystore` file path.
    pub output_path: &'a Path,
    /// Signing key alias stored inside the keystore.
    pub alias: &'a str,
    /// Store and key password (must be at least 6 characters for `keytool`).
    pub password: &'a str,
    /// Distinguished name common name (`CN=...`).
    pub common_name: &'a str,
    /// Validity window in days (e.g. `10000`).
    pub validity_days: u32,
}

/// Invokes JDK `keytool -genkeypair` to create a new RSA-2048 release keystore without persisting
/// credentials to disk outside the keystore itself.
pub fn generate_android_keystore(req: &KeystoreGenRequest<'_>) -> ExportResult<()> {
    if req.alias.trim().is_empty() {
        return Err(ExportError::ProjectNotFound(
            "Key alias cannot be empty.".to_string(),
        ));
    }
    if req.password.len() < 6 {
        return Err(ExportError::ProjectNotFound(
            "Keystore password must be at least 6 characters.".to_string(),
        ));
    }
    if let Some(parent) = req.output_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let keytool = resolve_keytool_path();
    let dname_cn = req.common_name.replace(',', " ");
    let status = Command::new(keytool)
        .args(["-genkeypair", "-v", "-storetype", "PKCS12", "-keystore"])
        .arg(req.output_path)
        .args([
            "-alias",
            req.alias.trim(),
            "-keyalg",
            "RSA",
            "-keysize",
            "2048",
            "-validity",
            &req.validity_days.max(365).to_string(),
            "-dname",
            &format!("CN={dname_cn}"),
            "-storepass",
            req.password,
            "-keypass",
            req.password,
        ])
        .status()?;
    if !status.success() {
        return Err(ExportError::CargoBuildFailed(format!(
            "keytool exited with {status}"
        )));
    }
    Ok(())
}

fn resolve_keytool_path() -> std::path::PathBuf {
    let bin_name = if cfg!(target_os = "windows") {
        "keytool.exe"
    } else {
        "keytool"
    };
    if let Some(java_home) = crate::targets::android_toolchain::detect_android_toolchain().java_home
    {
        let candidate = java_home.join("bin").join(bin_name);
        if candidate.is_file() {
            return candidate;
        }
    }
    std::path::PathBuf::from(bin_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn test_gradle_task_and_output_mappings() {
        assert_eq!(
            gradle_task_and_output(ExportBuildProfile::Debug, false, AndroidOutputFormat::Apk),
            (
                "assembleDebug",
                "outputs/apk/debug/app-debug.apk",
                "-debug.apk"
            )
        );
        assert_eq!(
            gradle_task_and_output(ExportBuildProfile::Release, true, AndroidOutputFormat::Apk),
            (
                "assembleRelease",
                "outputs/apk/release/app-release.apk",
                "-release.apk"
            )
        );
        assert_eq!(
            gradle_task_and_output(ExportBuildProfile::Release, true, AndroidOutputFormat::Aab),
            (
                "bundleRelease",
                "outputs/bundle/release/app-release.aab",
                "-release.aab"
            )
        );
        assert_eq!(
            gradle_task_and_output(ExportBuildProfile::Debug, false, AndroidOutputFormat::Aab),
            (
                "bundleDebug",
                "outputs/bundle/debug/app-debug.aab",
                "-debug.aab"
            )
        );
    }

    #[test]
    fn test_release_signing_validation_and_secret_free_gradle_block() {
        let block = render_release_signing_gradle_block();
        assert!(block.contains(ENV_KEYSTORE_PATH));
        assert!(block.contains(ENV_KEY_ALIAS));
        assert!(block.contains(ENV_STORE_PASSWORD));
        assert!(block.contains(ENV_KEY_PASSWORD));
        assert!(block.contains("System.getenv"));

        let missing = AndroidSigningConfig {
            enabled: true,
            keystore_path: PathBuf::from("/tmp/aeon_missing_keystore_99999.jks"),
            key_alias: "release".to_string(),
            output_format: AndroidOutputFormat::Apk,
        };
        let secrets = AndroidSigningSecrets {
            store_password: "secret".to_string(),
            key_password: String::new(),
        };
        assert!(validate_release_signing(&missing, &secrets).is_err());

        let tmp_ks = std::env::temp_dir().join("aeon_signing_test.jks");
        std::fs::write(&tmp_ks, b"dummy").expect("write dummy");
        let valid_cfg = AndroidSigningConfig {
            enabled: true,
            keystore_path: tmp_ks.clone(),
            key_alias: "release".to_string(),
            output_format: AndroidOutputFormat::Apk,
        };
        let (sp, kp) = validate_release_signing(&valid_cfg, &secrets).expect("valid");
        assert_eq!(sp, "secret");
        assert_eq!(kp, "secret");

        let empty_alias = AndroidSigningConfig {
            key_alias: "   ".to_string(),
            ..valid_cfg
        };
        assert!(validate_release_signing(&empty_alias, &secrets).is_err());
        let _ = std::fs::remove_file(&tmp_ks);
    }
}
