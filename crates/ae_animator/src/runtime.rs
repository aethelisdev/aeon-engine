// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime animator execution, parameter smoothing, sync locking, LOD, and snapshots.

mod instance;
mod params;
mod snapshot;
mod state_machine;
mod sync;
mod transitions;

pub use instance::AnimatorInstance;
pub use params::{ParameterBank, RuntimeParamValue};
pub use snapshot::{AnimatorSnapshot, capture_snapshot, reconcile_hot_reload, restore_snapshot};
pub use state_machine::{ActiveMachineFrame, ActiveTransition, LayerRuntime};
pub use sync::{SyncGroupState, SyncGroupTracker};
