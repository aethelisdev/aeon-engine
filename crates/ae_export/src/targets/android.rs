// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Android (`aarch64-linux-android` + `GameActivity`) toolchain discovery, Gradle project
//! template generation, `libae_runtime_android.so` / `game.aepak` staging, and optional
//! `gradle assembleDebug` APK assembly.

use crate::dependency_graph::ExportProjectManifest;
use crate::error::{ExportError, ExportResult};
use crate::targets::android_toolchain::{
    ANDROID_GRADLE_PLUGIN_VERSION, AndroidToolchain, detect_android_toolchain,
    detect_compile_sdk_version, ensure_gradle_executable, resolve_or_build_android_so,
};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Inputs configuring Android `GameActivity` Gradle staging and optional APK build.
pub struct AndroidBundleRequest<'a> {
    /// Project root containing optional icon overrides and project configuration.
    pub project_root: &'a Path,
    /// Workspace root containing `Cargo.toml` and `crates/ae_runtime_android`.
    pub workspace_root: &'a Path,
    /// Raw bytes of `aeon_project.json` embedded for metadata extraction.
    pub project_config_bytes: &'a [u8],
    /// Destination directory where `android_project/` and optional debug APK are placed.
    pub output_dir: &'a Path,
    /// Path to cooked/packed `game.aepak`.
    pub pak_path: &'a Path,
    /// When `true`, prepares `arm64-v8a/libae_runtime_android.so` (reusing up-to-date binary or compiling)
    /// and invokes Gradle (bootstrapping if needed) to assemble a debug `.apk`.
    pub build_binary: bool,
    /// Cargo build profile (`Release` or `Debug`).
    pub build_profile: crate::preset::ExportBuildProfile,
    /// Optional app identity overrides (blank fields fall back to `aeon_project.json`).
    pub app_metadata: &'a crate::preset::ExportAppMetadata,
}

/// Output summary returned after staging an Android bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidBundleOutcome {
    /// Primary binary or APK path (`.apk` when Gradle built it, `.so` if Gradle bootstrap is offline/unavailable, or `None` when `--no-build`).
    pub primary_artifact: Option<PathBuf>,
    /// Non-fatal warnings (for example if automatic Gradle bootstrap fails offline after `.so` staging).
    pub warnings: Vec<String>,
}

/// Stages a ready-to-build `GameActivity` Android Gradle project containing `assets/game.aepak`,
/// adaptive/PNG app icons, `AndroidManifest.xml`, and (when `build_binary` is `true`) the
/// compiled `arm64-v8a/libae_runtime_android.so` library and debug `.apk` (when `gradle` is available).
///
/// # Errors
/// Returns [`ExportError`] if `pak_path` is missing, Gradle template directories cannot be created,
/// or Cargo NDK compilation fails.
pub fn stage_android_bundle(req: &AndroidBundleRequest<'_>) -> ExportResult<AndroidBundleOutcome> {
    if !req.pak_path.is_file() {
        return Err(ExportError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Packed archive missing at {}", req.pak_path.display()),
        )));
    }

    let parsed_manifest =
        serde_json::from_slice::<ExportProjectManifest>(req.project_config_bytes).ok();
    let project_name = parsed_manifest
        .as_ref()
        .map(|m| m.name.trim())
        .filter(|name| !name.is_empty())
        .unwrap_or("Aeon Game");
    let raw_name = if req.app_metadata.app_name.trim().is_empty() {
        project_name
    } else {
        req.app_metadata.app_name.trim()
    };
    let slug = sanitize_file_slug(raw_name);
    let package_id = if req.app_metadata.package_id.trim().is_empty() {
        sanitize_android_package_id(raw_name)
    } else {
        req.app_metadata.package_id.trim().to_string()
    };
    let version_name = if req.app_metadata.version_name.trim().is_empty() {
        "1.0.0"
    } else {
        req.app_metadata.version_name.trim()
    };
    let version_code = req.app_metadata.version_code.unwrap_or(1).max(1);
    let pkg_rel_dir: PathBuf = package_id.split('.').collect();

    let gradle_root = req.output_dir.join("android_project");
    let app_dir = gradle_root.join("app");
    let main_dir = app_dir.join("src").join("main");
    let java_pkg_dir = main_dir.join("java").join(&pkg_rel_dir);
    let res_values_dir = main_dir.join("res").join("values");
    let res_mipmap_dir = main_dir.join("res").join("mipmap-xxxhdpi");
    let assets_dir = main_dir.join("assets");
    let jni_arm64_dir = main_dir.join("jniLibs").join("arm64-v8a");

    for dir in [
        &gradle_root,
        &app_dir,
        &main_dir,
        &java_pkg_dir,
        &res_values_dir,
        &res_mipmap_dir,
        &assets_dir,
        &jni_arm64_dir,
    ] {
        std::fs::create_dir_all(dir)?;
    }

    let toolchain = detect_android_toolchain();
    write_gradle_template_files(
        &gradle_root,
        &app_dir,
        raw_name,
        &slug,
        &package_id,
        AndroidVersionInfo {
            name: version_name,
            code: version_code,
        },
        &toolchain,
    )?;
    write_android_manifest_and_sources(
        &main_dir,
        &java_pkg_dir,
        &res_values_dir,
        &res_mipmap_dir,
        req.project_root,
        raw_name,
        &package_id,
    )?;

    std::fs::copy(req.pak_path, assets_dir.join("game.aepak"))?;

    if !req.build_binary {
        return Ok(AndroidBundleOutcome {
            primary_artifact: None,
            warnings: Vec::new(),
        });
    }

    let (built_so, _reused_cached_so) =
        resolve_or_build_android_so(req.workspace_root, req.build_profile)?;
    let staged_so = jni_arm64_dir.join("libae_runtime_android.so");
    std::fs::copy(&built_so, &staged_so)?;

    let mut warnings = Vec::new();
    let gradle_bin = if let Some(ref existing) = toolchain.gradle_bin {
        existing.clone()
    } else {
        match ensure_gradle_executable() {
            Ok(bootstrapped) => bootstrapped,
            Err(err) => {
                warnings.push(format!(
                    "Automatic Gradle bootstrap did not succeed ({err}); staged GameActivity project with libae_runtime_android.so at {}. Run Gradle or Android Studio inside it to package the APK.",
                    gradle_root.display()
                ));
                return Ok(AndroidBundleOutcome {
                    primary_artifact: Some(staged_so),
                    warnings,
                });
            }
        }
    };

    let mut gradle_cmd = Command::new(&gradle_bin);
    gradle_cmd
        .current_dir(&gradle_root)
        .args(["assembleDebug", "--no-daemon"]);
    if let Some(ref java_home) = toolchain.java_home {
        gradle_cmd.env("JAVA_HOME", java_home);
    }
    if let Some(ref sdk) = toolchain.sdk_root {
        gradle_cmd.env("ANDROID_HOME", sdk);
    }
    let status = gradle_cmd.status()?;
    if !status.success() {
        return Err(ExportError::CargoBuildFailed(format!(
            "gradle assembleDebug exited with {status} in {}",
            gradle_root.display()
        )));
    }

    let built_apk = app_dir
        .join("build")
        .join("outputs")
        .join("apk")
        .join("debug")
        .join("app-debug.apk");
    if !built_apk.is_file() {
        return Err(ExportError::CargoBuildFailed(format!(
            "Gradle finished but debug APK was not found at {}",
            built_apk.display()
        )));
    }

    let final_apk = req.output_dir.join(format!("{slug}-debug.apk"));
    std::fs::copy(&built_apk, &final_apk)?;

    Ok(AndroidBundleOutcome {
        primary_artifact: Some(final_apk),
        warnings,
    })
}

/// Sanitizes an arbitrary project display title into a valid reverse-domain Android application ID
/// (`dev.aeon.<identifier>`).
#[must_use]
pub fn sanitize_android_package_id(project_name: &str) -> String {
    let mut slug = String::new();
    let mut last_was_underscore = false;
    for ch in project_name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_was_underscore = false;
        } else if !last_was_underscore && !slug.is_empty() {
            slug.push('_');
            last_was_underscore = true;
        }
    }
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        return "dev.aeon.game".to_string();
    }
    let starts_with_digit = trimmed.chars().next().is_some_and(|c| c.is_ascii_digit());
    if starts_with_digit {
        format!("dev.aeon.app_{trimmed}")
    } else {
        format!("dev.aeon.{trimmed}")
    }
}

/// Escapes XML special characters (`&`, `<`, `>`, `"`, `'`) safely for Android XML manifests/resources.
#[must_use]
pub fn escape_xml_text(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

fn sanitize_file_slug(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if (ch.is_whitespace() || ch == '-' || ch == '_') && !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "aeon_game".to_string()
    } else {
        trimmed.to_string()
    }
}

struct AndroidVersionInfo<'a> {
    name: &'a str,
    code: u32,
}

fn write_gradle_template_files(
    gradle_root: &Path,
    app_dir: &Path,
    app_name: &str,
    slug: &str,
    package_id: &str,
    ver: AndroidVersionInfo<'_>,
    toolchain: &AndroidToolchain,
) -> ExportResult<()> {
    let settings = format!(
        "pluginManagement {{\n\
    repositories {{\n\
        google()\n\
        mavenCentral()\n\
        gradlePluginPortal()\n\
    }}\n\
}}\n\
dependencyResolutionManagement {{\n\
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)\n\
    repositories {{\n\
        google()\n\
        mavenCentral()\n\
    }}\n\
}}\n\
rootProject.name = \"{slug}\"\n\
include(\":app\")\n"
    );
    std::fs::write(gradle_root.join("settings.gradle.kts"), settings)?;

    let root_build = format!(
        "plugins {{\n\
    id(\"com.android.application\") version \"{ANDROID_GRADLE_PLUGIN_VERSION}\" apply false\n\
}}\n"
    );
    std::fs::write(gradle_root.join("build.gradle.kts"), root_build)?;

    let props = "org.gradle.jvmargs=-Xmx2048m -Dfile.encoding=UTF-8\n\
android.useAndroidX=true\n\
android.nonTransitiveRClass=true\n";
    std::fs::write(gradle_root.join("gradle.properties"), props)?;

    if let Some(ref sdk) = toolchain.sdk_root {
        let escaped = sdk.to_string_lossy().replace('\\', "\\\\");
        std::fs::write(
            gradle_root.join("local.properties"),
            format!("sdk.dir={escaped}\n"),
        )?;
    }

    let compile_sdk = detect_compile_sdk_version(toolchain.sdk_root.as_deref());
    let safe_app_name = app_name.replace('"', "'");
    let ver_code = ver.code;
    let ver_name = ver.name.replace('"', "'");
    let app_build = format!(
        "// Auto-generated by Aeon Engine Exporter for {safe_app_name}\n\
plugins {{\n\
    id(\"com.android.application\")\n\
}}\n\n\
android {{\n\
    namespace = \"{package_id}\"\n\
    compileSdk = {compile_sdk}\n\n\
    defaultConfig {{\n\
        applicationId = \"{package_id}\"\n\
        minSdk = 24\n\
        targetSdk = {compile_sdk}\n\
        versionCode = {ver_code}\n\
        versionName = \"{ver_name}\"\n\
        ndk {{\n\
            abiFilters += \"arm64-v8a\"\n\
        }}\n\
    }}\n\n\
    buildFeatures {{\n\
        prefab = true\n\
    }}\n\n\
    androidResources {{\n\
        noCompress += listOf(\"aepak\")\n\
    }}\n\n\
    compileOptions {{\n\
        sourceCompatibility = JavaVersion.VERSION_17\n\
        targetCompatibility = JavaVersion.VERSION_17\n\
    }}\n\n\
    packaging {{\n\
        jniLibs {{\n\
            keepDebugSymbols += listOf(\"**/libae_runtime_android.so\")\n\
        }}\n\
    }}\n\
}}\n\n\
dependencies {{\n\
    implementation(\"androidx.appcompat:appcompat:1.7.0\")\n\
    implementation(\"androidx.games:games-activity:3.0.5\")\n\
}}\n"
    );
    std::fs::write(app_dir.join("build.gradle.kts"), app_build)?;
    Ok(())
}

fn write_android_manifest_and_sources(
    main_dir: &Path,
    java_pkg_dir: &Path,
    res_values_dir: &Path,
    res_mipmap_dir: &Path,
    project_root: &Path,
    app_name: &str,
    package_id: &str,
) -> ExportResult<()> {
    let manifest_xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\">\n\
    <uses-feature android:glEsVersion=\"0x00030000\" android:required=\"true\" />\n\
    <uses-feature android:name=\"android.hardware.vulkan.level\" android:required=\"false\" />\n\n\
    <application\n\
        android:allowBackup=\"true\"\n\
        android:icon=\"@mipmap/ic_launcher\"\n\
        android:label=\"@string/app_name\"\n\
        android:theme=\"@style/Theme.AeonRuntime.Fullscreen\">\n\
        <activity\n\
            android:name=\".AeonGameActivity\"\n\
            android:exported=\"true\"\n\
            android:screenOrientation=\"sensorLandscape\"\n\
            android:launchMode=\"singleTask\"\n\
            android:configChanges=\"orientation|screenSize|screenLayout|keyboardHidden|smallestScreenSize|uiMode|density\">\n\
            <meta-data\n\
                android:name=\"android.app.lib_name\"\n\
                android:value=\"ae_runtime_android\" />\n\
            <intent-filter>\n\
                <action android:name=\"android.intent.action.MAIN\" />\n\
                <category android:name=\"android.intent.category.LAUNCHER\" />\n\
            </intent-filter>\n\
        </activity>\n\
    </application>\n\
</manifest>\n";
    std::fs::write(main_dir.join("AndroidManifest.xml"), manifest_xml)?;

    let activity_java = format!(
        "package {package_id};\n\n\
import android.os.Bundle;\n\
import android.view.View;\n\
import com.google.androidgamesdk.GameActivity;\n\n\
public class AeonGameActivity extends GameActivity {{\n\
    static {{\n\
        System.loadLibrary(\"ae_runtime_android\");\n\
    }}\n\n\
    @Override\n\
    protected void onCreate(Bundle savedInstanceState) {{\n\
        super.onCreate(savedInstanceState);\n\
    }}\n\n\
    @Override\n\
    public void onWindowFocusChanged(boolean hasFocus) {{\n\
        super.onWindowFocusChanged(hasFocus);\n\
        if (hasFocus) {{\n\
            getWindow().getDecorView().setSystemUiVisibility(\n\
                View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY\n\
                    | View.SYSTEM_UI_FLAG_FULLSCREEN\n\
                    | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION\n\
            );\n\
        }}\n\
    }}\n\
}}\n"
    );
    std::fs::write(java_pkg_dir.join("AeonGameActivity.java"), activity_java)?;

    let strings_xml = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<resources>\n\
    <string name=\"app_name\">{}</string>\n\
</resources>\n",
        escape_xml_text(app_name)
    );
    std::fs::write(res_values_dir.join("strings.xml"), strings_xml)?;

    let themes_xml = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
<resources>\n\
    <style name=\"Theme.AeonRuntime.Fullscreen\" parent=\"Theme.AppCompat.NoActionBar\">\n\
        <item name=\"android:windowFullscreen\">true</item>\n\
    </style>\n\
</resources>\n";
    std::fs::write(res_values_dir.join("themes.xml"), themes_xml)?;

    write_launcher_icon(project_root, &res_mipmap_dir.join("ic_launcher.png"))?;
    Ok(())
}

fn write_launcher_icon(project_root: &Path, dst_png: &Path) -> ExportResult<()> {
    for candidate in [
        project_root.join("icon.png"),
        project_root.join("Content").join("icon.png"),
        project_root.join("ProjectIcon.png"),
    ] {
        if candidate.is_file() {
            std::fs::copy(candidate, dst_png)?;
            return Ok(());
        }
    }

    let size = 192u32;
    let img = image::RgbaImage::from_fn(size, size, |x, y| {
        let dx = x as f32 - 96.0;
        let dy = y as f32 - 96.0;
        let dist = (dx * dx + dy * dy).sqrt();
        if dist < 56.0 && dist > 38.0 {
            [56, 189, 248, 255].into()
        } else if dist < 24.0 {
            [248, 250, 252, 255].into()
        } else {
            [18, 24, 38, 255].into()
        }
    });
    img.save(dst_png)
        .map_err(|e| ExportError::Io(std::io::Error::other(format!("Icon encode failed: {e}"))))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_android_package_id_and_xml_escaping() {
        assert_eq!(
            sanitize_android_package_id("My Cool Game!"),
            "dev.aeon.my_cool_game"
        );
        assert_eq!(
            sanitize_android_package_id("3D Shooter"),
            "dev.aeon.app_3d_shooter"
        );
        assert_eq!(sanitize_android_package_id("!!!"), "dev.aeon.game");
        assert_eq!(
            escape_xml_text("Aeon <Demo> & \"Mobile\" 'v1'"),
            "Aeon &lt;Demo&gt; &amp; &quot;Mobile&quot; &apos;v1&apos;"
        );
    }

    #[test]
    fn test_stage_android_bundle_generates_game_activity_gradle_project() {
        let root = std::env::temp_dir().join("ae_export_android_stage_test");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("create root");
        let pak_path = root.join("game.aepak");
        std::fs::write(&pak_path, b"FAKE_PAK_PAYLOAD").expect("write pak");

        let out_dir = root.join("dist_android");
        let req = AndroidBundleRequest {
            project_root: &root,
            workspace_root: &root,
            project_config_bytes:
                br#"{"name":"Desert Runner 2026","entry_scene":"Worlds/Main/world.aeworld"}"#,
            output_dir: &out_dir,
            pak_path: &pak_path,
            build_binary: false,
            build_profile: crate::preset::ExportBuildProfile::Release,
            app_metadata: &crate::preset::ExportAppMetadata {
                app_name: "Runner Custom".to_string(),
                package_id: "com.custom.runner".to_string(),
                version_name: "2.5.0".to_string(),
                version_code: Some(9),
            },
        };

        let outcome = stage_android_bundle(&req).expect("stage android gradle template");
        assert!(outcome.primary_artifact.is_none());

        let gradle_dir = out_dir.join("android_project");
        assert!(gradle_dir.join("settings.gradle.kts").is_file());
        assert!(gradle_dir.join("app/build.gradle.kts").is_file());
        let build_kts =
            std::fs::read_to_string(gradle_dir.join("app/build.gradle.kts")).expect("read gradle");
        assert!(build_kts.contains("applicationId = \"com.custom.runner\""));
        assert!(build_kts.contains("versionCode = 9"));
        assert!(build_kts.contains("versionName = \"2.5.0\""));
        assert!(
            gradle_dir
                .join("app/src/main/AndroidManifest.xml")
                .is_file()
        );
        assert!(gradle_dir.join("app/src/main/assets/game.aepak").is_file());
        assert!(
            gradle_dir
                .join("app/src/main/res/mipmap-xxxhdpi/ic_launcher.png")
                .is_file()
        );
        assert!(
            gradle_dir
                .join("app/src/main/java/com/custom/runner/AeonGameActivity.java")
                .is_file()
        );

        let manifest = std::fs::read_to_string(gradle_dir.join("app/src/main/AndroidManifest.xml"))
            .expect("manifest");
        assert!(manifest.contains("ae_runtime_android"));
        assert!(manifest.contains("AeonGameActivity"));

        let missing_req = AndroidBundleRequest {
            pak_path: &root.join("missing.aepak"),
            ..req
        };
        assert!(stage_android_bundle(&missing_req).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }
}
