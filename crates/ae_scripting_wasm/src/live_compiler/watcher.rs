// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Recursive `notify` watcher and single-worker `dirty_rerun` background compiler coordinator.
//!
//! Guarantees at most one active compiler process at any moment, coalesces burst saves without
//! dropping trailing edits, isolates all derived outputs (`Intermediate/`), and exits cleanly on drop.

use super::filter::{PendingChangeBatch, is_relevant_event_kind};
use super::runner::{
    CompileBatchResult, CompilerExecutor, CompilerOutputSnapshot, OsCompilerExecutor,
    execute_compile_batch,
};
use crate::workspace_gen::paths::{ScriptWorkspacePaths, WorkspaceGenError};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Status event streamed from [`LiveScriptCompiler`] to engine/editor consumers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiveCompileEvent {
    /// Background compilation cycle `cycle_id` has begun.
    Started {
        /// Monotonically increasing pass identifier.
        cycle_id: u64,
    },
    /// Compilation batch finished and emitted updated `.wasm` modules and/or diagnostics.
    Finished(CompileBatchResult),
    /// Filesystem watcher failed to start or reported an OS watch error.
    WatcherError(String),
}

/// Tuning parameters governing [`LiveScriptCompiler`] debouncing and optimization profiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveCompilerConfig {
    /// Coalescing window after a filesystem save before running compilation (`60ms` default).
    pub debounce_window: Duration,
    /// When `true`, compiles scripts with release optimizations; default `false` (`opt-level = 1`).
    pub release_mode: bool,
}

impl Default for LiveCompilerConfig {
    fn default() -> Self {
        Self {
            debounce_window: Duration::from_millis(60),
            release_mode: false,
        }
    }
}

#[derive(Default)]
struct CoordinatorState {
    compiling: bool,
    dirty_rerun: bool,
    shutting_down: bool,
    pending: PendingChangeBatch,
}

struct SharedCoordinator {
    state: Mutex<CoordinatorState>,
    wake: Condvar,
    is_compiling_flag: AtomicBool,
}

/// Non-blocking live WebAssembly script compiler backed by a recursive OS watcher and single
/// `dirty_rerun`-synchronized worker thread.
pub struct LiveScriptCompiler {
    paths: ScriptWorkspacePaths,
    shared: Arc<SharedCoordinator>,
    rx: Receiver<LiveCompileEvent>,
    _watcher: Option<RecommendedWatcher>,
    worker: Option<JoinHandle<()>>,
}

impl LiveScriptCompiler {
    /// Starts recursive filesystem watching on `<project_root>/Scripts` and spawns the single
    /// background compiler worker thread using OS compilers (`cargo`, `clang`, `clang++`, `zig`).
    pub fn start(
        paths: ScriptWorkspacePaths,
        config: LiveCompilerConfig,
    ) -> Result<Self, WorkspaceGenError> {
        Self::start_with_executor(paths, config, Arc::new(OsCompilerExecutor), true)
    }

    /// Starts [`LiveScriptCompiler`] with an injected [`CompilerExecutor`] and optional OS watcher
    /// (`enable_fs_watcher = false` lets headless callers/tests drive events deterministically).
    pub fn start_with_executor(
        paths: ScriptWorkspacePaths,
        config: LiveCompilerConfig,
        executor: Arc<dyn CompilerExecutor>,
        enable_fs_watcher: bool,
    ) -> Result<Self, WorkspaceGenError> {
        paths.ensure_base_dirs()?;
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(SharedCoordinator {
            state: Mutex::new(CoordinatorState::default()),
            wake: Condvar::new(),
            is_compiling_flag: AtomicBool::new(false),
        });

        let watcher = if enable_fs_watcher {
            Some(spawn_fs_watcher(&paths, &shared, &tx)?)
        } else {
            None
        };

        let worker_paths = paths.clone();
        let worker_shared = Arc::clone(&shared);
        let worker = thread::Builder::new()
            .name("ae-wasm-live-compiler".to_owned())
            .spawn(move || {
                compiler_worker_loop(worker_paths, config, executor, worker_shared, tx);
            })
            .map_err(|source| WorkspaceGenError::Io {
                path: paths.scripts_dir(),
                source,
            })?;

        Ok(Self {
            paths,
            shared,
            rx,
            _watcher: watcher,
            worker: Some(worker),
        })
    }

    /// Lock-free O(1) check returning `true` while the background compiler pass is active.
    #[must_use]
    pub fn is_compiling(&self) -> bool {
        self.shared.is_compiling_flag.load(Ordering::Acquire)
    }

    /// Submits candidate changed paths through the strict source filter and wakes the worker if any
    /// editable script file was affected (or sets `dirty_rerun` if a build is already running).
    ///
    /// Returns the number of accepted source paths.
    pub fn enqueue_changed_paths(&self, paths: &[PathBuf]) -> usize {
        enqueue_filtered_paths(&self.shared, paths)
    }

    /// Marks every existing script source in `Scripts/` dirty and wakes the background worker cleanly.
    pub fn trigger_full_build(&self) {
        let mut full = PendingChangeBatch::default();
        full.mark_full_workspace(&self.paths.scripts_dir());
        if full.is_empty() {
            return;
        }
        let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        merge_batch(&mut guard.pending, full);
        if guard.compiling {
            guard.dirty_rerun = true;
        }
        self.shared.wake.notify_all();
    }

    /// Non-blocking drain of all queued [`LiveCompileEvent`] notifications since the previous poll.
    pub fn poll_events(&self) -> Vec<LiveCompileEvent> {
        let mut out = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            out.push(ev);
        }
        out
    }

    /// Non-blocking receive of the next single [`LiveCompileEvent`], if available.
    pub fn try_recv_event(&self) -> Option<LiveCompileEvent> {
        self.rx.try_recv().ok()
    }

    /// Returns the workspace paths managed by this compiler instance.
    #[must_use]
    pub const fn paths(&self) -> &ScriptWorkspacePaths {
        &self.paths
    }
}

impl Drop for LiveScriptCompiler {
    fn drop(&mut self) {
        // Drop OS watcher before signaling shutdown so no further notify callbacks touch state.
        self._watcher.take();
        {
            let mut guard = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
            guard.shutting_down = true;
            self.shared.wake.notify_all();
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_fs_watcher(
    paths: &ScriptWorkspacePaths,
    shared: &Arc<SharedCoordinator>,
    tx: &Sender<LiveCompileEvent>,
) -> Result<RecommendedWatcher, WorkspaceGenError> {
    let cb_shared = Arc::clone(shared);
    let cb_tx = tx.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| match res {
        Ok(event) => {
            if is_relevant_event_kind(event.kind) {
                let _ = enqueue_filtered_paths(&cb_shared, &event.paths);
            }
        }
        Err(err) => {
            let _ = cb_tx.send(LiveCompileEvent::WatcherError(err.to_string()));
        }
    })
    .map_err(|err| WorkspaceGenError::Io {
        path: paths.scripts_dir(),
        source: std::io::Error::other(err.to_string()),
    })?;

    watcher
        .watch(&paths.scripts_dir(), RecursiveMode::Recursive)
        .map_err(|err| WorkspaceGenError::Io {
            path: paths.scripts_dir(),
            source: std::io::Error::other(err.to_string()),
        })?;
    Ok(watcher)
}

fn enqueue_filtered_paths(shared: &Arc<SharedCoordinator>, paths: &[PathBuf]) -> usize {
    let mut matched = PendingChangeBatch::default();
    let mut count = 0usize;
    for path in paths {
        if path.is_dir() {
            matched.scan_directory(path);
        } else if matched.record_path(path) {
            count += 1;
        }
    }
    if matched.is_empty() {
        return 0;
    }

    let mut guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
    merge_batch(&mut guard.pending, matched);
    if guard.compiling {
        guard.dirty_rerun = true;
    }
    shared.wake.notify_all();
    count.max(1)
}

fn merge_batch(dst: &mut PendingChangeBatch, src: PendingChangeBatch) {
    dst.rebuild_rust |= src.rebuild_rust;
    dst.rebuild_all_c_cpp |= src.rebuild_all_c_cpp;
    dst.c_units.extend(src.c_units);
    dst.cpp_units.extend(src.cpp_units);
    dst.zig_units.extend(src.zig_units);
}

fn compiler_worker_loop(
    paths: ScriptWorkspacePaths,
    config: LiveCompilerConfig,
    executor: Arc<dyn CompilerExecutor>,
    shared: Arc<SharedCoordinator>,
    tx: Sender<LiveCompileEvent>,
) {
    let mut snapshot = CompilerOutputSnapshot::from_existing(&paths, config.release_mode);
    let mut next_cycle_id: u64 = 1;

    loop {
        let initial_batch = {
            let mut guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            while guard.pending.is_empty() && !guard.shutting_down {
                guard = shared.wake.wait(guard).unwrap_or_else(|e| e.into_inner());
            }
            if guard.shutting_down {
                shared.is_compiling_flag.store(false, Ordering::Release);
                return;
            }
            if !config.debounce_window.is_zero() {
                let (next_guard, _) = shared
                    .wake
                    .wait_timeout_while(guard, config.debounce_window, |s| !s.shutting_down)
                    .unwrap_or_else(|e| e.into_inner());
                guard = next_guard;
                if guard.shutting_down {
                    shared.is_compiling_flag.store(false, Ordering::Release);
                    return;
                }
            }
            guard.compiling = true;
            guard.dirty_rerun = false;
            shared.is_compiling_flag.store(true, Ordering::Release);
            core::mem::take(&mut guard.pending)
        };

        let mut current_batch = initial_batch;
        loop {
            let cycle_id = next_cycle_id;
            next_cycle_id = next_cycle_id.saturating_add(1);
            let _ = tx.send(LiveCompileEvent::Started { cycle_id });

            let result = execute_compile_batch(
                &paths,
                &current_batch,
                executor.as_ref(),
                &mut snapshot,
                cycle_id,
                config.release_mode,
            );
            let _ = tx.send(LiveCompileEvent::Finished(result));

            let mut guard = shared.state.lock().unwrap_or_else(|e| e.into_inner());
            if guard.shutting_down {
                guard.compiling = false;
                guard.dirty_rerun = false;
                shared.is_compiling_flag.store(false, Ordering::Release);
                return;
            }
            if guard.dirty_rerun {
                guard.dirty_rerun = false;
                current_batch = core::mem::take(&mut guard.pending);
                if current_batch.is_empty() {
                    guard.compiling = false;
                    shared.is_compiling_flag.store(false, Ordering::Release);
                    break;
                }
                continue;
            }
            guard.compiling = false;
            shared.is_compiling_flag.store(false, Ordering::Release);
            break;
        }
    }
}