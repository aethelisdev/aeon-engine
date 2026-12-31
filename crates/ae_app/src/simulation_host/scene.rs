// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Multi-scene runtime lifecycle manager, quota-bounded session store, double-buffered travel
//! parameters, and canonical end-of-frame transition executor.

pub mod executor;
pub mod manager;
pub mod ops;
pub mod preload_dispatch;
pub mod script_bridge;
pub mod session_store;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_extra;
#[cfg(test)]
mod tests_stress;
pub mod types;

pub use executor::{
    POST_TRANSITION_MAX_DT, SceneFlushContext, SceneFlushReport, flush_scene_transitions,
    flush_scene_transitions_headless,
};
pub use manager::{InFlightSceneOp, InitialActiveWorldDesc, SceneRuntimeManager};
pub use session_store::{
    MAX_SESSION_KEY_LEN, MAX_SESSION_KEYS, MAX_SESSION_STORE_BYTES, MAX_SESSION_VALUE_BYTES,
    SessionStore, SessionValue,
};
pub use types::{
    LoadedSceneInfo, SceneCommand, SceneErrorCode, SceneLifecycleEvent, SceneOpRecord,
    SceneOpState, SceneReadSnapshot, SceneSummarySnapshot,
};
