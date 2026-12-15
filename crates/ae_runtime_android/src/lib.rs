// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Isolated Android `GameActivity` dynamic library entrypoint for Aeon Engine.
//!
//! Exports only the single unmangled `android_main` symbol required by the Android loader and
//! immediately delegates all lifecycle, VFS, audio, touch, and WGPU work to `ae_runtime`.

/// Android `GameActivity` native entrypoint invoked by the runtime glue thread.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub fn android_main(app: android_activity::AndroidApp) {
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .try_init();
    if let Err(err) = ae_runtime::run_android_player(app, None) {
        log::error!("Aeon Android Runtime exited with error: {err}");
    }
}

/// Returns the world manifest filename expected by runtime `.aepak` packages.
#[must_use]
pub fn android_entry_library_name() -> &'static str {
    let _manifest = ae_runtime::world_loader::default_world_manifest_name();
    "libae_runtime_android.so"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_android_entry_library_name_invariant() {
        assert_eq!(android_entry_library_name(), "libae_runtime_android.so");
    }
}
