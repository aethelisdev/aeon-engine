// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host toolchain verification, `wasm32-unknown-unknown` target auto-provisioning,
//! and structured setup diagnostics for compiled Rust WASM scripting.
//!
//! All external CLI invocations are isolated behind [`ProcessProbe`] so availability parsing,
//! version extraction, and remediation messages execute deterministically in unit tests.

use core::fmt::{self, Display};
use std::path::PathBuf;
use std::process::Command;

/// Rust WebAssembly compilation target triple required by Aeon Engine guest crates.
pub const RUST_WASM_TARGET_TRIPLE: &str = "wasm32-unknown-unknown";

/// Compiled guest scripting languages targeting WebAssembly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CompiledScriptLanguage {
    /// Rust (`#![no_std]` `cdylib` compiled via `cargo build --target wasm32-unknown-unknown`).
    Rust,
}

impl CompiledScriptLanguage {
    /// Returns every supported compiled WASM guest language in canonical display order.
    pub const ALL: [Self; 1] = [Self::Rust];

    /// Human-readable language label for UI menus and diagnostics.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Rust => "Rust",
        }
    }

    /// Primary source file extension (without leading dot).
    #[must_use]
    pub const fn source_extension(self) -> &'static str {
        match self {
            Self::Rust => "rs",
        }
    }
}

/// Captured stdout/stderr and exit code returned by a probed CLI command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandOutputSnapshot {
    /// True when the command spawned and exited with status `0`.
    pub success: bool,
    /// Captured UTF-8 stdout stream.
    pub stdout: String,
    /// Captured UTF-8 stderr stream.
    pub stderr: String,
}

/// Abstracts external process invocation (`rustup`, `cargo`, `rustc`) for
/// deterministic testing without modifying the developer's environment.
pub trait ProcessProbe {
    /// Executes `program` with `args` and returns its captured output, or `None` if not found on `PATH`.
    fn run(&self, program: &str, args: &[&str]) -> Option<CommandOutputSnapshot>;
}

/// Production [`ProcessProbe`] backed by `std::process::Command`.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsProcessProbe;

impl ProcessProbe for OsProcessProbe {
    fn run(&self, program: &str, args: &[&str]) -> Option<CommandOutputSnapshot> {
        let out = Command::new(program).args(args).output().ok()?;
        Some(CommandOutputSnapshot {
            success: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        })
    }
}

/// Detailed availability status of a language compiler and linker toolchain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolchainStatus {
    /// Toolchain binary, target stdlib, and WebAssembly linker are verified ready.
    Ready {
        /// Primary compiler banner line (e.g., `rustc 1.100.0`).
        version_line: String,
    },
    /// Required executable is absent from `PATH` or failed version query.
    MissingTool {
        /// Name of the missing binary (`rustup`, `cargo`).
        binary: &'static str,
        /// Actionable user-facing installation instruction.
        remediation: &'static str,
    },
    /// Compiler exists (`rustup`), but the `wasm32-unknown-unknown` target component is missing.
    MissingWasmTarget {
        /// Missing target triple name.
        target: &'static str,
        /// Shell command that installs the target.
        install_command: &'static str,
    },
}

impl ToolchainStatus {
    /// Returns `true` when scripts in the inspected language can compile immediately.
    #[must_use]
    pub const fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }
}

/// Complete verification report returned by [`probe_toolchain`] and [`ensure_rust_wasm_target`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolchainReport {
    /// Language evaluated by this report.
    pub language: CompiledScriptLanguage,
    /// Readiness state and remediation instructions if incomplete.
    pub status: ToolchainStatus,
    /// True if this call ran `rustup target add wasm32-unknown-unknown` to fix a missing target.
    pub installed_target_now: bool,
}

impl Display for ToolchainReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.status {
            ToolchainStatus::Ready { version_line } => {
                write!(
                    f,
                    "{} WASM toolchain ready ({version_line})",
                    self.language.display_name()
                )
            }
            ToolchainStatus::MissingTool {
                binary,
                remediation,
            } => {
                write!(
                    f,
                    "{} WASM toolchain unavailable (missing '{binary}'): {remediation}",
                    self.language.display_name()
                )
            }
            ToolchainStatus::MissingWasmTarget {
                target,
                install_command,
            } => write!(
                f,
                "{} target '{target}' is not installed. Run: {install_command}",
                self.language.display_name()
            ),
        }
    }
}

/// Parses `rustup target list --installed` stdout and verifies exact presence of `wasm32-unknown-unknown`.
///
/// Rejects partial substring matches such as `wasm32-unknown-emscripten` or empty lines.
#[must_use]
pub fn parse_rustup_installed_targets(stdout: &str) -> bool {
    stdout
        .lines()
        .map(str::trim)
        .any(|line| line == RUST_WASM_TARGET_TRIPLE)
}

/// Inspects compiler and WebAssembly target readiness for `language` on the current host.
#[must_use]
pub fn probe_toolchain(language: CompiledScriptLanguage) -> ToolchainReport {
    probe_toolchain_with(language, &OsProcessProbe)
}

/// Testable variant of [`probe_toolchain`] backed by an injected [`ProcessProbe`].
#[must_use]
pub fn probe_toolchain_with(
    language: CompiledScriptLanguage,
    probe: &dyn ProcessProbe,
) -> ToolchainReport {
    let status = match language {
        CompiledScriptLanguage::Rust => probe_rust(probe),
    };
    ToolchainReport {
        language,
        status,
        installed_target_now: false,
    }
}

/// Probes Rust WebAssembly readiness and automatically invokes `rustup target add wasm32-unknown-unknown`
/// if `rustup` and `cargo` are installed but the `wasm32-unknown-unknown` target is absent.
///
/// Returns `Ok(report)` when the toolchain is ready after probing/installation, or `Err(report)`
/// containing exact remediation instructions if `rustup`/`cargo` is absent or installation fails.
pub fn ensure_rust_wasm_target() -> Result<ToolchainReport, ToolchainReport> {
    ensure_rust_wasm_target_with(&OsProcessProbe)
}

/// Testable variant of [`ensure_rust_wasm_target`] backed by an injected [`ProcessProbe`].
pub fn ensure_rust_wasm_target_with(
    probe: &dyn ProcessProbe,
) -> Result<ToolchainReport, ToolchainReport> {
    let initial = probe_toolchain_with(CompiledScriptLanguage::Rust, probe);
    match &initial.status {
        ToolchainStatus::Ready { .. } => Ok(initial),
        ToolchainStatus::MissingTool { .. } => Err(initial),
        ToolchainStatus::MissingWasmTarget { .. } => {
            let Some(add_out) = probe.run("rustup", &["target", "add", RUST_WASM_TARGET_TRIPLE])
            else {
                return Err(initial);
            };
            if !add_out.success {
                return Err(initial);
            }
            let after = probe_toolchain_with(CompiledScriptLanguage::Rust, probe);
            if after.status.is_ready() {
                Ok(ToolchainReport {
                    installed_target_now: true,
                    ..after
                })
            } else {
                Err(after)
            }
        }
    }
}

/// Resolves the installed Rust `library` sysroot source folder (`<sysroot>/lib/rustlib/src/rust/library`)
/// for `rust-project.json` when present on disk.
#[must_use]
pub fn probe_rust_sysroot_src() -> Option<PathBuf> {
    probe_rust_sysroot_src_with(&OsProcessProbe)
}

/// Testable variant of [`probe_rust_sysroot_src`] using an injected [`ProcessProbe`].
#[must_use]
pub fn probe_rust_sysroot_src_with(probe: &dyn ProcessProbe) -> Option<PathBuf> {
    let out = probe
        .run("rustc", &["--print", "sysroot"])
        .filter(|o| o.success)?;
    let sysroot = first_non_empty_line(&out.stdout)?;
    let lib_src = PathBuf::from(sysroot)
        .join("lib")
        .join("rustlib")
        .join("src")
        .join("rust")
        .join("library");
    lib_src.is_dir().then_some(lib_src)
}

fn first_non_empty_line(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

fn probe_rust(probe: &dyn ProcessProbe) -> ToolchainStatus {
    let Some(cargo_out) = probe.run("cargo", &["--version"]).filter(|o| o.success) else {
        return ToolchainStatus::MissingTool {
            binary: "cargo",
            remediation: "Install Rust toolchain via https://rustup.rs and restart the editor.",
        };
    };
    let Some(targets_out) = probe
        .run("rustup", &["target", "list", "--installed"])
        .filter(|o| o.success)
    else {
        return ToolchainStatus::MissingTool {
            binary: "rustup",
            remediation: "Install rustup from https://rustup.rs and add target wasm32-unknown-unknown.",
        };
    };
    if !parse_rustup_installed_targets(&targets_out.stdout) {
        return ToolchainStatus::MissingWasmTarget {
            target: RUST_WASM_TARGET_TRIPLE,
            install_command: "rustup target add wasm32-unknown-unknown",
        };
    }
    let version_line = probe
        .run("rustc", &["--version"])
        .filter(|o| o.success)
        .and_then(|o| first_non_empty_line(&o.stdout))
        .or_else(|| first_non_empty_line(&cargo_out.stdout))
        .unwrap_or_else(|| "rustc".to_owned());
    ToolchainStatus::Ready { version_line }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    struct MockProbe {
        responses: BTreeMap<String, CommandOutputSnapshot>,
    }

    impl MockProbe {
        fn new() -> Self {
            Self {
                responses: BTreeMap::new(),
            }
        }

        fn set(&mut self, program: &str, args: &[&str], success: bool, stdout: &str) {
            let key = format!("{program} {}", args.join(" "));
            self.responses.insert(
                key,
                CommandOutputSnapshot {
                    success,
                    stdout: stdout.to_owned(),
                    stderr: String::new(),
                },
            );
        }
    }

    impl ProcessProbe for MockProbe {
        fn run(&self, program: &str, args: &[&str]) -> Option<CommandOutputSnapshot> {
            let key = format!("{program} {}", args.join(" "));
            self.responses.get(&key).cloned()
        }
    }

    #[test]
    fn test_parse_rustup_installed_targets_exact_matching() {
        let with_wasm = "  x86_64-unknown-linux-gnu \n  wasm32-unknown-unknown\r\n";
        assert!(parse_rustup_installed_targets(with_wasm));

        // Negative checks: empty and similar-prefix targets must NOT pass as wasm32-unknown-unknown.
        assert!(!parse_rustup_installed_targets(""));
        assert!(!parse_rustup_installed_targets(
            "wasm32-unknown-emscripten\nwasm32-wasip1\n"
        ));
    }

    #[test]
    fn test_ensure_rust_wasm_target_missing_and_auto_provision_flow() {
        let mut mock = MockProbe::new();
        mock.set("cargo", &["--version"], true, "cargo 1.100.0");
        mock.set(
            "rustup",
            &["target", "list", "--installed"],
            true,
            "x86_64-unknown-linux-gnu\n",
        );

        let before = probe_toolchain_with(CompiledScriptLanguage::Rust, &mock);
        assert_eq!(
            before.status,
            ToolchainStatus::MissingWasmTarget {
                target: RUST_WASM_TARGET_TRIPLE,
                install_command: "rustup target add wasm32-unknown-unknown",
            }
        );
        assert!(!before.installed_target_now);

        // Auto-install fails cleanly when `rustup target add` returns non-zero.
        mock.set(
            "rustup",
            &["target", "add", RUST_WASM_TARGET_TRIPLE],
            false,
            "",
        );
        assert!(ensure_rust_wasm_target_with(&mock).is_err());

        // Succeeds cleanly once `rustup target add` succeeds and target is reported installed.
        let mut post_install = MockProbe::new();
        post_install.set("cargo", &["--version"], true, "cargo 1.100.0");
        post_install.set("rustc", &["--version"], true, "rustc 1.100.0");
        post_install.set(
            "rustup",
            &["target", "list", "--installed"],
            true,
            "x86_64-unknown-linux-gnu\nwasm32-unknown-unknown\n",
        );
        let ready = ensure_rust_wasm_target_with(&post_install).expect("ready");
        assert!(ready.status.is_ready());
        assert!(!ready.installed_target_now);

        // Stateful auto-provision path: `rustup target add` flips target availability live.
        let installed = core::sync::atomic::AtomicBool::new(false);
        struct AutoInstallProbe<'a> {
            installed: &'a core::sync::atomic::AtomicBool,
        }
        impl ProcessProbe for AutoInstallProbe<'_> {
            fn run(&self, program: &str, args: &[&str]) -> Option<CommandOutputSnapshot> {
                match (program, args) {
                    ("cargo", ["--version"]) => Some(CommandOutputSnapshot {
                        success: true,
                        stdout: "cargo 1.100.0".to_owned(),
                        stderr: String::new(),
                    }),
                    ("rustc", ["--version"]) => Some(CommandOutputSnapshot {
                        success: true,
                        stdout: "rustc 1.100.0".to_owned(),
                        stderr: String::new(),
                    }),
                    ("rustup", ["target", "list", "--installed"]) => Some(CommandOutputSnapshot {
                        success: true,
                        stdout: if self.installed.load(core::sync::atomic::Ordering::Relaxed) {
                            "wasm32-unknown-unknown\n".to_owned()
                        } else {
                            "x86_64-unknown-linux-gnu\n".to_owned()
                        },
                        stderr: String::new(),
                    }),
                    ("rustup", ["target", "add", RUST_WASM_TARGET_TRIPLE]) => {
                        self.installed
                            .store(true, core::sync::atomic::Ordering::Relaxed);
                        Some(CommandOutputSnapshot {
                            success: true,
                            stdout: String::new(),
                            stderr: String::new(),
                        })
                    }
                    _ => None,
                }
            }
        }
        let provisioned = ensure_rust_wasm_target_with(&AutoInstallProbe {
            installed: &installed,
        })
        .expect("auto-provisioned");
        assert!(provisioned.status.is_ready());
        assert!(provisioned.installed_target_now);
    }

    #[test]
    fn test_probe_rust_missing_cargo_and_missing_rustup() {
        let empty_mock = MockProbe::new();
        let no_cargo = probe_toolchain_with(CompiledScriptLanguage::Rust, &empty_mock);
        assert!(matches!(
            no_cargo.status,
            ToolchainStatus::MissingTool {
                binary: "cargo",
                ..
            }
        ));

        let mut cargo_only = MockProbe::new();
        cargo_only.set("cargo", &["--version"], true, "cargo 1.100.0");
        let no_rustup = probe_toolchain_with(CompiledScriptLanguage::Rust, &cargo_only);
        assert!(matches!(
            no_rustup.status,
            ToolchainStatus::MissingTool {
                binary: "rustup",
                ..
            }
        ));
    }

    #[test]
    fn test_probe_rust_sysroot_src_existing_and_missing() {
        let base = std::env::temp_dir().join("ae_sysroot_probe_test");
        let _ = std::fs::remove_dir_all(&base);
        let lib_dir = base
            .join("lib")
            .join("rustlib")
            .join("src")
            .join("rust")
            .join("library");
        std::fs::create_dir_all(&lib_dir).expect("mkdir sysroot");

        let mut mock = MockProbe::new();
        mock.set(
            "rustc",
            &["--print", "sysroot"],
            true,
            &format!("{}\n", base.display()),
        );
        assert_eq!(probe_rust_sysroot_src_with(&mock), Some(lib_dir));

        // Negative: absent sysroot folder returns None without error.
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(probe_rust_sysroot_src_with(&mock), None);
    }
}
