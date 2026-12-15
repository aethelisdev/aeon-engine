// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Safe engine read/command bridge exposed to all scripting backends without raw ECS pointers.

pub mod animator;
pub mod commands;
pub mod physics_2d;
pub mod read_queries;
pub mod write_context;

pub use animator::{
    AnimationWindowPhase, AnimatorReadCache, AnimatorScriptAction, AnimatorScriptCommand,
    AnimatorScriptEvent, AnimatorStatePhase, AnimatorSymbolAction, EntityAnimatorSnapshot,
    QueuedAnimatorCommand,
};
pub use commands::{PlayerLookupCache, ScriptCommand, ScriptPropertyLookup, ScriptReadView};
pub use physics_2d::{
    DynamicJointKind2D, DynamicJointScriptSpec2D, MAX_DYNAMIC_JOINT_EPOCH, MAX_DYNAMIC_JOINT_LANE,
    MAX_DYNAMIC_JOINT_SEQ, Physics2DBodyShadow, Physics2DBodySnapshot, Physics2DOverlapHit,
    Physics2DQueryBackend, Physics2DQueryFilter, Physics2DRayHit, Physics2DReadCache,
    Physics2DScriptCommand, Physics2DWriteShadow, QUERY_ALL, QUERY_SENSORS_ONLY, QUERY_SOLIDS_ONLY,
    allocate_dynamic_joint_token, is_valid_sensor_mode, pack_dynamic_joint_token,
    resolve_body_snapshot, resolve_collider_enabled, resolve_joint_alive,
};
pub use write_context::{ScriptDirectOutput, ScriptHostContext, ScriptHostOutput};
