// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe thread-compatible host bridge connecting `'static` Rhai script callbacks to borrowed
//! [`ae_scripting::ScriptHostContext`] without `unsafe`, `RefCell`, or global state.

mod animator;
mod ops;
mod physics_2d;
mod query_exec;
mod query_types;
mod scene;
mod sprite;
mod ui;
mod worker;

pub use animator::RhaiAnimatorQuery;
pub use ops::{RhaiCommandSink, RhaiDeferredOp};
pub use physics_2d::{RHAI_OVERLAP_CAP, RhaiPhysics2DQuery};
pub use query_exec::{RhaiCallTag, RhaiQueryClient, ast_may_use_queries, run_with_host_bridge};
pub use query_types::{ActionQueryMode, RhaiHostQuery, RhaiHostQueryResult};
pub use sprite::RhaiSpriteQuery;
pub use ui::RhaiUiQuery;
pub(crate) use worker::{PooledHookParams, RhaiWorkerPool, run_pooled_hook};
