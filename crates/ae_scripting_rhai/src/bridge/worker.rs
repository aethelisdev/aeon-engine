// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pooled persistent worker threads eliminating per-call OS thread spawns and `mpsc` channel
//! allocations for live-querying Rhai scripts while preserving 100% safe Rust (`zero unsafe`,
//! `zero globals`, `zero RefCell`) and full re-entrancy for nested cross-script calls.

use super::ops::RhaiCommandSink;
use super::query_exec::{RhaiCallTag, RhaiQueryClient, execute_host_query, finalize_sink_guard};
use super::query_types::{RhaiHostQuery, RhaiHostQueryResult};
use crate::types::{EntityHandle, RhaiTimeSnapshot};
use ae_scripting::ScriptHostContext;
use rhai::{AST, CallFnOptions, Dynamic, Engine, FuncArgs, Scope};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle, Thread};

const STATE_IDLE: u8 = 0;
const STATE_HAS_JOB: u8 = 1;
const STATE_HAS_QUERY: u8 = 2;
const STATE_HAS_ANSWER: u8 = 3;
const STATE_JOB_DONE: u8 = 4;
const STATE_SHUTDOWN: u8 = 5;

const SPIN_ITERS: u32 = 512;

struct WorkerJob {
    engine: Arc<Engine>,
    ast: AST,
    scope: Scope<'static>,
    fn_name: String,
    args: Vec<Dynamic>,
    tag: RhaiCallTag,
}

struct WorkerDone {
    scope: Scope<'static>,
    result: Result<Dynamic, String>,
}

#[derive(Default)]
struct MailboxData {
    job: Option<WorkerJob>,
    query: Option<RhaiHostQuery>,
    answer: Option<RhaiHostQueryResult>,
    done: Option<WorkerDone>,
}

/// Shared single-slot rendezvous coordinating one host thread and one parked Rhai worker thread.
///
/// Uses a short `spin_loop()` before `thread::park()` so synchronous host queries (`get_position`,
/// `ui_vm_get_*`, `is_key_pressed`) complete in cache-line latency without OS `futex` stalls.
pub(crate) struct RhaiRendezvous {
    state: AtomicU8,
    host_thread: Mutex<Option<Thread>>,
    worker_thread: Mutex<Option<Thread>>,
    data: Mutex<MailboxData>,
}

impl std::fmt::Debug for RhaiRendezvous {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RhaiRendezvous")
            .field("state", &self.state.load(Ordering::Relaxed))
            .finish()
    }
}

impl RhaiRendezvous {
    fn new() -> Self {
        Self {
            state: AtomicU8::new(STATE_IDLE),
            host_thread: Mutex::new(None),
            worker_thread: Mutex::new(None),
            data: Mutex::new(MailboxData::default()),
        }
    }

    fn set_host_thread(&self, thread: Option<Thread>) {
        if let Ok(mut g) = self.host_thread.lock() {
            *g = thread;
        }
    }

    fn set_worker_thread(&self, thread: Thread) {
        if let Ok(mut g) = self.worker_thread.lock() {
            *g = Some(thread);
        }
    }

    fn wake_host(&self) {
        if let Ok(g) = self.host_thread.lock()
            && let Some(ref t) = *g
        {
            t.unpark();
        }
    }

    fn wake_worker(&self) {
        if let Ok(g) = self.worker_thread.lock()
            && let Some(ref t) = *g
        {
            t.unpark();
        }
    }

    fn wait_while_not(&self, predicate: impl Fn(u8) -> bool) -> u8 {
        for _ in 0..SPIN_ITERS {
            let s = self.state.load(Ordering::Acquire);
            if predicate(s) {
                return s;
            }
            std::hint::spin_loop();
        }
        loop {
            let s = self.state.load(Ordering::Acquire);
            if predicate(s) {
                return s;
            }
            thread::park();
        }
    }

    /// Invoked from the worker thread to execute one synchronous host query on the waiting host.
    pub(super) fn query_from_worker(
        &self,
        req: RhaiHostQuery,
    ) -> Result<RhaiHostQueryResult, String> {
        {
            let mut d = self
                .data
                .lock()
                .map_err(|_| "Rhai rendezvous mailbox poisoned".to_owned())?;
            d.query = Some(req);
        }
        self.state.store(STATE_HAS_QUERY, Ordering::Release);
        self.wake_host();

        let next = self.wait_while_not(|s| s == STATE_HAS_ANSWER || s == STATE_SHUTDOWN);
        if next == STATE_SHUTDOWN {
            return Err("Rhai worker shut down during host query".to_owned());
        }
        let mut d = self
            .data
            .lock()
            .map_err(|_| "Rhai rendezvous mailbox poisoned".to_owned())?;
        d.answer
            .take()
            .ok_or_else(|| "Rhai host query answered with empty slot".to_owned())
    }
}

struct PooledWorker {
    rdv: Arc<RhaiRendezvous>,
    handle: Option<JoinHandle<()>>,
}

impl PooledWorker {
    fn spawn() -> Result<Self, String> {
        let rdv = Arc::new(RhaiRendezvous::new());
        let worker_rdv = Arc::clone(&rdv);
        let handle = thread::Builder::new()
            .name("ae-rhai-worker".to_owned())
            .spawn(move || worker_loop(worker_rdv))
            .map_err(|e| format!("Failed to spawn Rhai worker thread: {e}"))?;
        Ok(Self {
            rdv,
            handle: Some(handle),
        })
    }
}

impl Drop for PooledWorker {
    fn drop(&mut self) {
        self.rdv.state.store(STATE_SHUTDOWN, Ordering::Release);
        self.rdv.wake_worker();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn worker_loop(rdv: Arc<RhaiRendezvous>) {
    rdv.set_worker_thread(thread::current());
    loop {
        let s = rdv.wait_while_not(|st| st == STATE_HAS_JOB || st == STATE_SHUTDOWN);
        if s == STATE_SHUTDOWN {
            break;
        }
        let job_opt = rdv.data.lock().ok().and_then(|mut d| d.job.take());
        let Some(mut job) = job_opt else {
            rdv.state.store(STATE_IDLE, Ordering::Release);
            continue;
        };

        let result = catch_unwind(AssertUnwindSafe(|| {
            let options = CallFnOptions::new()
                .eval_ast(false)
                .rewind_scope(true)
                .with_tag(job.tag);
            job.engine
                .call_fn_with_options::<Dynamic>(
                    options,
                    &mut job.scope,
                    &job.ast,
                    &job.fn_name,
                    job.args,
                )
                .map_err(|err| err.to_string())
        }))
        .unwrap_or_else(|_| Err("Rhai script worker panicked unexpectedly".to_owned()));

        if let Ok(mut d) = rdv.data.lock() {
            d.done = Some(WorkerDone {
                scope: job.scope,
                result,
            });
        }
        rdv.state.store(STATE_JOB_DONE, Ordering::Release);
        rdv.wake_host();
    }
}

/// Owned idle pool of persistent Rhai worker threads scoped strictly to one [`crate::RhaiBackend`].
///
/// Reuses 1 worker thread for sequential script frames (or `N` threads under parallel `rayon`
/// lanes or nested `call_script` calls) with zero per-call OS thread creation and clean `Drop` join.
#[derive(Default)]
pub(crate) struct RhaiWorkerPool {
    idle: Mutex<Vec<PooledWorker>>,
}

impl RhaiWorkerPool {
    /// Creates an empty pool; worker threads are spawned lazily on first live-query call.
    pub(crate) fn new() -> Self {
        Self {
            idle: Mutex::new(Vec::new()),
        }
    }

    fn acquire(&self) -> Result<PooledWorker, String> {
        if let Ok(mut idle) = self.idle.lock()
            && let Some(worker) = idle.pop()
        {
            return Ok(worker);
        }
        PooledWorker::spawn()
    }

    fn release(&self, worker: PooledWorker) {
        if let Ok(mut idle) = self.idle.lock() {
            idle.push(worker);
        }
    }
}

/// Inputs required to execute one live-querying Rhai hook on a pooled worker thread.
pub(crate) struct PooledHookParams<'a, A> {
    /// Owned worker pool from [`crate::RhaiBackend`].
    pub pool: &'a RhaiWorkerPool,
    /// Shared compiled Rhai engine.
    pub engine: &'a Arc<Engine>,
    /// Shared compiled script AST.
    pub ast: &'a AST,
    /// Per-entity mutable script scope moved into the worker and returned cleanly on completion.
    pub scope: &'a mut Scope<'static>,
    /// Hook function name.
    pub fn_name: &'a str,
    /// Strongly typed hook arguments packed into `Vec<Dynamic>`.
    pub args: A,
    /// Deferred command sink shared with the host thread.
    pub sink: &'a Arc<Mutex<RhaiCommandSink>>,
    /// Per-instance timer ID counter.
    pub next_timer_id: &'a Arc<AtomicU64>,
    /// Script source path for formatted error strings.
    pub script_path: &'a str,
    /// Lifecycle phase label for formatted error strings.
    pub phase_label: &'a str,
}

/// Executes a live-querying Rhai hook on a reused pooled worker thread without per-call OS thread
/// creation or `mpsc::channel` allocations.
pub(crate) fn run_pooled_hook<A: FuncArgs>(
    ctx: &mut ScriptHostContext<'_>,
    params: PooledHookParams<'_, A>,
) -> Result<Dynamic, String> {
    let mut arg_vec: Vec<Dynamic> = Vec::new();
    params.args.parse(&mut arg_vec);

    let worker = params.pool.acquire()?;
    let rdv = Arc::clone(&worker.rdv);
    rdv.set_host_thread(Some(thread::current()));

    let tag = RhaiCallTag {
        self_entity: EntityHandle::new(ctx.read.self_entity_bits),
        self_attachment_id: ctx.read.self_attachment_id,
        time: RhaiTimeSnapshot {
            dt: ctx.read.delta_time,
            fixed_dt: ctx.read.fixed_delta_time,
            elapsed_time: ctx.read.total_time,
            frame_count: ctx.read.frame_count,
        },
        sink: Arc::clone(params.sink),
        next_timer_id: Arc::clone(params.next_timer_id),
        query_client: Some(Arc::new(Mutex::new(RhaiQueryClient::from_rendezvous(
            Arc::clone(&rdv),
        )))),
    };

    let taken_scope = std::mem::take(params.scope);
    if let Ok(mut d) = rdv.data.lock() {
        d.job = Some(WorkerJob {
            engine: Arc::clone(params.engine),
            ast: params.ast.clone(),
            scope: taken_scope,
            fn_name: params.fn_name.to_owned(),
            args: arg_vec,
            tag,
        });
    }
    rdv.state.store(STATE_HAS_JOB, Ordering::Release);
    rdv.wake_worker();

    let result = loop {
        let s = rdv.wait_while_not(|st| {
            st == STATE_HAS_QUERY || st == STATE_JOB_DONE || st == STATE_SHUTDOWN
        });
        if s == STATE_HAS_QUERY {
            let q = rdv.data.lock().ok().and_then(|mut d| d.query.take());
            if let Some(query) = q {
                let answer = execute_host_query(query, ctx, params.sink);
                if let Ok(mut d) = rdv.data.lock() {
                    d.answer = Some(answer);
                }
                rdv.state.store(STATE_HAS_ANSWER, Ordering::Release);
                rdv.wake_worker();
            }
            continue;
        }
        if s == STATE_JOB_DONE {
            let done_opt = rdv.data.lock().ok().and_then(|mut d| d.done.take());
            if let Some(done) = done_opt {
                *params.scope = done.scope;
                break done.result.map_err(|err| {
                    format!(
                        "Rhai error in '{}' during {}: {err}",
                        params.script_path, params.phase_label
                    )
                });
            }
        }
        break Err("Rhai worker terminated unexpectedly".to_owned());
    };

    rdv.set_host_thread(None);
    rdv.state.store(STATE_IDLE, Ordering::Release);
    params.pool.release(worker);
    finalize_sink_guard(params.sink, ctx);
    result
}
