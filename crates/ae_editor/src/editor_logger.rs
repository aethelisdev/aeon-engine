// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
use chrono::Local;
use log::{Level, Metadata, Record};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_LOGS: usize = 1000;

/// Single log entry stored in the in-memory ring buffer.
///
/// Contains the log level, module target, formatted message, timestamp, and optional
/// click-to-jump script source coordinates (`source_file`, `source_line`).
/// Displayed by the editor's Console panel via `LOGGER.logs`.
pub struct LogEntry {
    pub level: Level,
    pub target: String,
    pub msg: String,
    pub timestamp: String,
    /// Optional project-relative script source path attached to structured compiler/runtime diagnostics.
    pub source_file: Option<String>,
    /// Optional 1-based source line number inside [`Self::source_file`].
    pub source_line: Option<u32>,
}

/// Dual-output logger: prints colorized logs to the terminal AND stores them
/// in a `Mutex<VecDeque>` ring buffer for the editor Console panel.
///
/// Capped at `MAX_LOGS` (1000) entries to prevent unbounded memory growth.
/// Filters out verbose wgpu/winit/naga/mio logs to prevent UI lag.
/// Uses `AtomicU64` counter for lock-free change detection by the UI.
pub struct EditorLogger {
    // We use a VecDeque to maintain a capped history of logs (discarding oldest).
    pub logs: Mutex<VecDeque<LogEntry>>,
    /// Monotonic counter to track updates without locking.
    pub log_count: AtomicU64,
}

impl EditorLogger {
    /// Clears all stored in-memory log entries and resets the update counter.
    pub fn clear(&self) {
        if let Ok(mut lock) = self.logs.lock() {
            lock.clear();
        }
        self.log_count.store(0, Ordering::Relaxed);
    }

    /// Appends a log entry carrying optional structured source location metadata (`file`, `line`)
    /// for direct click-to-open navigation inside the Console panel.
    pub fn push_sourced(
        &self,
        level: Level,
        target: &str,
        msg: impl Into<String>,
        source_file: Option<String>,
        source_line: Option<u32>,
    ) {
        self.push_entry(level, target, msg.into(), source_file, source_line);
    }

    fn push_entry(
        &self,
        level: Level,
        target: &str,
        msg_str: String,
        source_file: Option<String>,
        source_line: Option<u32>,
    ) {
        let ts = Local::now().format("%H:%M:%S").to_string();
        let color_code = match level {
            Level::Error => "\x1b[31m",
            Level::Warn => "\x1b[33m",
            Level::Info => "\x1b[32m",
            Level::Debug => "\x1b[34m",
            Level::Trace => "\x1b[36m",
        };
        use std::io::Write;
        let _ = writeln!(
            std::io::stdout(),
            "{color_code}{level}\x1b[0m [{target}] {msg_str}"
        );

        if let Ok(mut lock) = self.logs.lock().or_else(|poisoned| {
            let _ = writeln!(
                std::io::stderr(),
                "[EditorLogger] WARNING: Log mutex was poisoned, recovering."
            );
            Ok::<_, ()>(poisoned.into_inner())
        }) {
            if lock.len() >= MAX_LOGS {
                lock.pop_front();
            }
            lock.push_back(LogEntry {
                level,
                target: target.to_string(),
                msg: msg_str,
                timestamp: ts,
                source_file,
                source_line,
            });
            self.log_count.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// Global static logger instance registered with the `log` crate.
///
/// Initialized once via `init()`. Safe for multi-threaded access due to
/// `Mutex`-protected log storage and `AtomicU64` counter.
pub static LOGGER: EditorLogger = EditorLogger {
    logs: Mutex::new(VecDeque::new()),
    log_count: AtomicU64::new(0),
};

impl log::Log for EditorLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= Level::Info
            && !metadata.target().starts_with("wgpu")
            && !metadata.target().starts_with("winit")
            && !metadata.target().starts_with("mio")
            && !metadata.target().starts_with("naga")
            && !metadata.target().starts_with("tracing")
            && !metadata.target().starts_with("calloop")
            && !metadata.target().starts_with("sctk")
            && !metadata.target().starts_with("wayland")
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let msg_str = format!("{}", record.args());
            self.push_entry(record.level(), record.target(), msg_str, None, None);
        }
    }

    fn flush(&self) {}
}

/// Registers the global `EditorLogger` with the `log` crate at Debug level.
///
/// Must be called exactly once at engine startup, before any `log::info!()` calls.
/// Returns `Err` if another logger has already been registered.
pub fn init() -> Result<(), log::SetLoggerError> {
    log::set_logger(&LOGGER).map(|()| log::set_max_level(log::LevelFilter::Debug))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_push_sourced_records_location_and_clear_resets_logger() {
        LOGGER.clear();
        LOGGER.push_sourced(
            Level::Error,
            "script-compiler",
            "expected `;`",
            Some("Scripts/crates/player/src/lib.rs".to_owned()),
            Some(42),
        );

        let lock = LOGGER.logs.lock().expect("logger lock");
        let last = lock.back().expect("sourced log entry");
        assert_eq!(last.level, Level::Error);
        assert_eq!(last.target, "script-compiler");
        assert_eq!(last.msg, "expected `;`");
        assert_eq!(
            last.source_file.as_deref(),
            Some("Scripts/crates/player/src/lib.rs")
        );
        assert_eq!(last.source_line, Some(42));
        drop(lock);

        LOGGER.clear();
        assert_eq!(LOGGER.log_count.load(Ordering::Relaxed), 0);
        assert!(LOGGER.logs.lock().expect("logger lock").is_empty());
    }
}
