// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Synchronous host query request/response envelopes shared between `RhaiCallTag` and host
//! responder execution.

use super::animator::RhaiAnimatorQuery;
use super::physics_2d::RhaiPhysics2DQuery;
use super::sprite::RhaiSpriteQuery;
use super::ui::RhaiUiQuery;
use crate::api::scene::RhaiSceneQuery;
use crate::types::{BatchTransform, RhaiRaycastHit, RhaiRaycastHit2D};
use ae_input::{KeyCode, MouseButton};
use ae_plugin_api::{ScriptPropertyValue, SpriteDrawMode};

/// Selector for [`RhaiHostQuery::ActionState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionQueryMode {
    /// Held continuously this frame.
    Pressed,
    /// Transitioned to pressed this frame.
    JustPressed,
    /// Transitioned to released this frame.
    JustReleased,
}

/// Synchronous read query, reserved entity spawn, or cross-script call issued to host context.
#[derive(Debug, Clone)]
pub enum RhaiHostQuery {
    IsAlive(u64),
    GetPosition(u64),
    GetWorldPosition(u64),
    GetRotationQuat(u64),
    GetRotationEuler(u64),
    GetForward(u64),
    GetRight(u64),
    GetUp(u64),
    GetScale(u64),
    GetParent(u64),
    GetChildren(u64),
    GetLinearVelocity(u64),
    GetLightParams(u64),
    GetCameraFov(u64),
    LookAt {
        entity_bits: u64,
        target: [f32; 3],
        up_hint: [f32; 3],
    },
    PhysicsRaycast {
        origin: [f32; 3],
        direction: [f32; 3],
        max_distance: f32,
        exclude_bits: Option<u64>,
        exclude_sensors: bool,
    },
    OverlapSphere {
        center: [f32; 3],
        radius: f32,
        exclude_sensors: bool,
    },
    FindPlayer,
    FindByGuid(u128),
    FindByTag(String),
    GetScriptProperty {
        entity_bits: u64,
        prop_name: String,
    },
    ActionState {
        action: String,
        mode: ActionQueryMode,
    },
    GetAxis(String),
    KeyState {
        key: KeyCode,
        just_pressed: bool,
    },
    MouseButtonPressed(MouseButton),
    MouseDelta,
    SpawnEmpty,
    SpawnPrefab {
        path: String,
        position: [f32; 3],
        rotation_quat: Option<[f32; 4]>,
    },
    BatchGetTransforms(Vec<u64>),
    CallScript {
        target_bits: u64,
        script_path: String,
        fn_name: String,
        payload: Vec<u8>,
    },
    AnimGetBool {
        entity_bits: u64,
        param: String,
    },
    AnimGetInt {
        entity_bits: u64,
        param: String,
    },
    AnimGetFloat {
        entity_bits: u64,
        param: String,
    },
    AnimGetCurve {
        entity_bits: u64,
        curve: String,
    },
    AnimIsInState {
        entity_bits: u64,
        layer_id: u32,
        state_name: String,
    },
    /// Queries whether hashed runtime audio channel `u64` is playing.
    IsAudioChannelPlaying(u64),
    /// Routes query envelope onto [`RhaiAnimatorQuery`].
    Animator(RhaiAnimatorQuery),
    /// Routes query envelope onto [`RhaiPhysics2DQuery`].
    Physics2D(RhaiPhysics2DQuery),
    /// Routes query envelope onto [`RhaiSpriteQuery`].
    Sprite(RhaiSpriteQuery),
    /// Routes query envelope onto [`crate::api::line::RhaiLineQuery`].
    Line(crate::api::line::RhaiLineQuery),
    /// Routes query envelope onto [`RhaiUiQuery`].
    Ui(RhaiUiQuery),
    /// Routes query or `op_id`-allocating transition request onto [`RhaiSceneQuery`].
    Scene(RhaiSceneQuery),
    /// Reads the current effective simulation `time_scale` from [`ae_scripting::FeelReadCache`].
    GetTimeScale,
}

/// Typed host response returned synchronously over the scoped query channel.
#[derive(Debug, Clone)]
pub enum RhaiHostQueryResult {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f32),
    Float64(f64),
    Text(String),
    OptFloat(Option<f32>),
    Vec2([f32; 2]),
    OptVec2(Option<[f32; 2]>),
    OptVec3(Option<[f32; 3]>),
    OptVec4(Option<[f32; 4]>),
    OptLight(Option<([f32; 3], f32)>),
    EntityBits(u64),
    EntityList(Vec<u64>),
    OverlapResult {
        hits: Vec<u64>,
        total_count: u32,
        truncated: bool,
    },
    OptBool(Option<bool>),
    OptInt(Option<i32>),
    OptInt64(Option<i64>),
    OptText(Option<String>),
    OptSpriteDrawMode(Option<SpriteDrawMode>),
    Raycast(RhaiRaycastHit),
    Raycast2D(RhaiRaycastHit2D),
    Property(Option<ScriptPropertyValue>),
    OptSessionValue(Option<ae_scripting::SessionValue>),
    BatchTransforms(Vec<BatchTransform>),
}
