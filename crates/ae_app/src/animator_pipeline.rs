// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic 6-step animation simulation pipeline for [`crate::SimulationHost`].
//!
//! Coordinates script command application (Step 1), parallel-ready controller evaluation
//! (Step 2), `rayon` per-entity isolated pose evaluation with ascending `Entity::to_bits()`
//! merge & lock-free `AnimatorReadCache` updates (Step 3), fixed-step `RootMotionDelta`
//! physics integration (Step 4), `alpha`-interpolated & cached IK queries (Step 5), and
//! deterministic animation event/state hook dispatch (Step 6).

pub mod assets;
#[cfg(feature = "ui")]
pub mod disk_loader;
pub mod ik_cache;
pub mod pose_3d;
pub mod root_motion;
#[cfg(feature = "2d")]
mod skeleton_2d;
pub mod step;
mod step_commands;
mod step_events;
mod step_timings;

#[cfg(test)]
mod pose3d_tests;
#[cfg(test)]
mod rig_ik_pipeline_tests;
#[cfg(all(test, feature = "2d"))]
mod skeleton_2d_tests;
#[cfg(test)]
mod stepper_bridge_tests;
#[cfg(test)]
mod tests;

pub use assets::{AnimatorAssetStore, RegisteredController, RootMotionClipMotion};
#[cfg(feature = "ui")]
pub use disk_loader::{AnimationDirLoadReport, load_animations_from_dir};
#[cfg(all(feature = "2d", feature = "ui", feature = "rendering"))]
pub use disk_loader::{AnimatorTexturePreloader, load_pending_animator_textures};
pub use ik_cache::{
    CachedGroundHit, EntityIkState, IkPassConfig, IkPassMetrics, TransformSnapshot,
};
pub use root_motion::{
    EntityWarpTargets, PendingRootMotion, RootMotionAccumulator, WarpTargetPose,
};
#[cfg(feature = "2d")]
pub use skeleton_2d::sync_mesh_skin_2d_rest_poses;
pub use step::{AnimatorPipeline, AnimatorStepMetrics};
