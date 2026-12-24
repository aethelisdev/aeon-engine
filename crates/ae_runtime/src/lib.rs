// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Editor-free standalone game player shell backed by [`ae_app`], modular scripting,
//! and `.aepak` / partitioned VFS world loading.

pub mod app;
mod input_events;
pub mod live_push;
pub mod platform_bridge;
pub mod secondary_hud;
pub mod world_loader;

pub use ae_app::{
    BehaviorRunnerParams, PlayerMovementParams, SaveLoadDispatchContext,
    apply_runtime_save_snapshot, behavior_runner, capture_runtime_save_snapshot,
    process_save_load_requests, save_slot_path, simulation, step_play_state_and_pause,
    step_player_movement, update_gameplay_behaviors, update_gameplay_behaviors_with_config,
    update_skeletal_animations,
};
#[cfg(target_os = "android")]
pub use app::run_android_player;
pub use app::{RuntimeSession, run_desktop_player};
pub use platform_bridge::{RuntimePlatformState, map_winit_ime};
#[cfg(target_os = "android")]
pub use world_loader::launch_args_from_android_app;
pub use world_loader::{
    LoadedRuntimeWorld, RuntimeLaunchArgs, discover_vfs_and_entry, load_world_into_runtime,
    resolve_entry_world_path,
};
