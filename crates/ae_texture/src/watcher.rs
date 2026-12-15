// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! File modification tracking and live hot-reloading utilities for texture assets.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

/// Texture file watcher that tracks disk modification timestamps for live asset hot-reloading.
#[derive(Debug, Default)]
pub struct TextureFileWatcher {
    /// Maps canonical disk paths to their last checked modification timestamp.
    tracked_files: HashMap<PathBuf, SystemTime>,
}

impl TextureFileWatcher {
    /// Creates a new texture file watcher instance.
    pub fn new() -> Self {
        Self {
            tracked_files: HashMap::new(),
        }
    }

    /// Registers or updates a tracked texture path with an initial timestamp.
    ///
    /// Uses `entry().or_insert_with()` so existing file timestamps are preserved
    /// and not overwritten on every frame check.
    pub fn track_file(&mut self, path: &Path, initial_modified: Option<SystemTime>) {
        if !self.tracked_files.contains_key(path) {
            let time = initial_modified
                .or_else(|| std::fs::metadata(path).and_then(|m| m.modified()).ok())
                .unwrap_or_else(SystemTime::now);
            self.tracked_files.insert(path.to_path_buf(), time);
        }
    }

    /// Manually updates the recorded modification timestamp for a tracked file.
    pub fn update_timestamp(&mut self, path: &Path, time: SystemTime) {
        if let Some(tracked) = self.tracked_files.get_mut(path) {
            *tracked = time;
        }
    }

    /// Untracks a texture file.
    pub fn untrack_file(&mut self, path: &Path) {
        self.tracked_files.remove(path);
    }

    /// Scans all tracked texture files on disk and returns a list of canonical paths
    /// that have been modified since their last recorded timestamp.
    ///
    /// Automatically updates internal timestamps for modified files.
    pub fn check_modified_files(&mut self) -> Vec<PathBuf> {
        let mut modified = Vec::new();

        for (path, last_time) in self.tracked_files.iter_mut() {
            if let Ok(meta) = std::fs::metadata(path)
                && let Ok(current_time) = meta.modified()
                && current_time > *last_time
            {
                *last_time = current_time;
                modified.push(path.clone());
            }
        }

        modified
    }

    /// Returns the number of files currently tracked for live hot-reloading.
    pub fn tracked_count(&self) -> usize {
        self.tracked_files.len()
    }
}

struct WatcherProbeResult {
    initial_timestamps: Vec<(PathBuf, SystemTime)>,
    modified_paths: Vec<(PathBuf, SystemTime)>,
}

/// Non-blocking wrapper around [`TextureFileWatcher`] that polls filesystem metadata on a
/// detached worker thread so render and simulation frames never stall on disk `stat` calls.
#[derive(Debug)]
pub struct BackgroundTextureWatcher {
    tracked: HashMap<PathBuf, Option<SystemTime>>,
    last_dispatch: Instant,
    poll_interval: Duration,
    pending_rx: Option<Receiver<WatcherProbeResult>>,
}

impl Default for BackgroundTextureWatcher {
    fn default() -> Self {
        Self::new(Duration::from_millis(500))
    }
}

impl BackgroundTextureWatcher {
    /// Creates a background texture watcher polling at most once per `poll_interval`.
    #[must_use]
    pub fn new(poll_interval: Duration) -> Self {
        Self {
            tracked: HashMap::new(),
            last_dispatch: Instant::now(),
            poll_interval,
            pending_rx: None,
        }
    }

    /// Registers `path` for tracking without performing synchronous filesystem metadata lookups.
    pub fn track_path(&mut self, path: &Path) {
        if !path.as_os_str().is_empty() && !self.tracked.contains_key(path) {
            self.tracked.insert(path.to_path_buf(), None);
        }
    }

    /// Drains any finished background probe and triggers a new off-thread check once
    /// `poll_interval` has elapsed, never blocking the caller thread on disk I/O.
    pub fn poll_modified_files(&mut self) -> Vec<PathBuf> {
        let mut modified = Vec::new();
        if let Some(rx) = self.pending_rx.take() {
            match rx.try_recv() {
                Ok(result) => {
                    for (path, ts) in result.initial_timestamps {
                        if let Some(slot) = self.tracked.get_mut(&path)
                            && slot.is_none()
                        {
                            *slot = Some(ts);
                        }
                    }
                    for (path, new_ts) in result.modified_paths {
                        if let Some(slot) = self.tracked.get_mut(&path) {
                            *slot = Some(new_ts);
                        }
                        modified.push(path);
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending_rx = Some(rx);
                    return modified;
                }
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }

        if self.tracked.is_empty() || self.last_dispatch.elapsed() < self.poll_interval {
            return modified;
        }
        self.last_dispatch = Instant::now();
        let snapshot: Vec<(PathBuf, Option<SystemTime>)> = self
            .tracked
            .iter()
            .map(|(p, ts)| (p.clone(), *ts))
            .collect();
        let (tx, rx) = mpsc::channel();
        self.pending_rx = Some(rx);
        std::thread::spawn(move || {
            let result = probe_tracked_timestamps(&snapshot);
            let _ = tx.send(result);
        });
        modified
    }
}

fn probe_tracked_timestamps(snapshot: &[(PathBuf, Option<SystemTime>)]) -> WatcherProbeResult {
    let mut initial_timestamps = Vec::new();
    let mut modified_paths = Vec::new();
    for (path, known_ts) in snapshot {
        let Ok(meta) = std::fs::metadata(path) else {
            continue;
        };
        let Ok(current) = meta.modified() else {
            continue;
        };
        match known_ts {
            None => initial_timestamps.push((path.clone(), current)),
            Some(prev) if current > *prev => modified_paths.push((path.clone(), current)),
            Some(_) => {}
        }
    }
    WatcherProbeResult {
        initial_timestamps,
        modified_paths,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_background_texture_watcher_handles_empty_and_missing_paths() {
        let mut watcher = BackgroundTextureWatcher::new(Duration::from_millis(0));
        watcher.track_path(Path::new(""));
        assert!(watcher.tracked.is_empty());

        watcher.track_path(Path::new("/nonexistent/aeon_missing_texture.png"));
        let result = probe_tracked_timestamps(&[(
            PathBuf::from("/nonexistent/aeon_missing_texture.png"),
            None,
        )]);
        assert!(result.initial_timestamps.is_empty());
        assert!(result.modified_paths.is_empty());
    }
}
