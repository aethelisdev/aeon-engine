// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Serializable `.aeanimctrl` and `.aeanimoverride` asset schemas consumed by the compiler.

use crate::curves::{FloatCurveAsset, WarpWindowAsset};
use crate::ids::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, StableClipId, StableCurveId, StableEventId,
    StableLayerId, StableMachineId, StableNodeId, StableParamId,
};
use serde::{Deserialize, Serialize};

const fn default_clip_duration_secs() -> f32 {
    1.0
}

/// Controls which root motion axes are extracted as world deltas vs. baked into the pose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RootMotionMode {
    /// When `true`, root yaw rotation is baked into the pose rather than extracted as delta yaw.
    pub bake_rotation_y: bool,
    /// When `true`, horizontal XZ root translation is baked into the pose instead of extracted.
    pub bake_position_xz: bool,
    /// When `true`, vertical Y root translation is baked into the pose instead of extracted.
    pub bake_position_y: bool,
}

impl Default for RootMotionMode {
    fn default() -> Self {
        Self {
            bake_rotation_y: true,
            bake_position_xz: true,
            bake_position_y: true,
        }
    }
}

impl RootMotionMode {
    /// Extracts full 3D root translation and Y-axis rotation as root motion deltas.
    #[must_use]
    pub const fn extract_all() -> Self {
        Self {
            bake_rotation_y: false,
            bake_position_xz: false,
            bake_position_y: false,
        }
    }
}

/// Space in which an additive animation layer computes and applies bone deltas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AdditiveSpace {
    /// Deltas are evaluated and added in each bone's local parent space.
    #[default]
    Local,
    /// Deltas are evaluated and added in component/mesh space so aim offsets remain stable.
    Mesh,
}

/// Blending rule governing how a layer combines with preceding layers in the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum LayerBlendMode {
    /// Replaces underlying joint transforms proportionally to layer weight and joint mask.
    #[default]
    Override,
    /// Adds deltas onto the underlying pose using the selected [`AdditiveSpace`].
    Additive(AdditiveSpace),
}

/// Typed parameter definition stored in an [`AnimatorControllerAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ParameterDefault {
    /// Boolean flag (`false`/`true`).
    Bool(bool),
    /// Signed 32-bit integer value.
    Int(i32),
    /// Floating-point scalar with optional smoothing time (`damp_time >= 0.0` in seconds).
    Float {
        /// Initial value when an instance starts or resets.
        default: f32,
        /// Exponential damping duration in seconds (`0.0` disables smoothing).
        damp_time: f32,
    },
    /// One-shot boolean trigger consumed only when a matching transition actually fires.
    Trigger,
}

/// Serializable parameter entry binding a human-readable name and persistent GUID.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterAsset {
    /// Persistent GUID surviving renames and hot-reloads.
    pub guid: StableParamId,
    /// Editor and script-facing parameter name.
    pub name: String,
    /// Value type, default, and damping configuration.
    pub default_value: ParameterDefault,
}

/// Logical clip slot declaration inside a controller asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ClipSlotAsset {
    /// Persistent GUID identifying this clip slot across controller variants.
    pub guid: StableClipId,
    /// Human-readable clip slot label (e.g., `"Locomotion/Run"`).
    pub name: String,
    /// Default asset GUID or path identifier bound when no override table replaces it.
    pub default_clip_asset_guid: u64,
    /// Nominal clip duration in seconds used for normalized-time stepping (`>= 0.01`).
    #[serde(default = "default_clip_duration_secs")]
    pub duration_secs: f32,
}

/// Single clip binding override mapping a controller's logical clip slot to a variant asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipOverrideEntry {
    /// Logical clip slot GUID defined by the target controller.
    pub clip_slot_guid: StableClipId,
    /// Replacement clip asset GUID (2D `.aeanim2d` or 3D `.aeanim`).
    pub override_clip_asset_guid: u64,
}

/// Independent asset allowing character variants to swap clip bindings without duplicating graphs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnimatorOverrideAsset {
    /// Asset schema version (must be `<= ANIMATOR_FORMAT_VERSION`).
    pub format_version: u32,
    /// Codec tag for forward compatibility.
    pub codec_id: AnimationCodecId,
    /// Base controller asset GUID this override targets.
    pub base_controller_guid: u64,
    /// Per-slot clip asset overrides.
    pub overrides: Vec<ClipOverrideEntry>,
}

impl Default for AnimatorOverrideAsset {
    fn default() -> Self {
        Self {
            format_version: ANIMATOR_FORMAT_VERSION,
            codec_id: AnimationCodecId::default(),
            base_controller_guid: 0,
            overrides: Vec::new(),
        }
    }
}

/// Comparison operator used by [`TransitionConditionAsset`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ConditionMode {
    /// Numeric equality (`Int`).
    Equals,
    /// Numeric inequality (`Int`).
    NotEquals,
    /// Strictly greater (`Float` / `Int`).
    Greater,
    /// Greater than or equal (`Float` / `Int`).
    GreaterOrEqual,
    /// Strictly less (`Float` / `Int`).
    Less,
    /// Less than or equal (`Float` / `Int`).
    LessOrEqual,
    /// Boolean parameter is `true`.
    IfTrue,
    /// Boolean parameter is `false`.
    IfFalse,
    /// Trigger parameter is currently set; consumed only if the entire transition fires.
    Trigger,
}

/// Single condition predicate attached to a state transition.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TransitionConditionAsset {
    /// Target parameter GUID.
    pub param_guid: StableParamId,
    /// Comparison operator.
    pub mode: ConditionMode,
    /// Numeric threshold used by `Equals`, `NotEquals`, `Greater*`, and `Less*`.
    pub threshold: f32,
}

/// Governs whether and how an in-flight crossfade may be interrupted by another transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum InterruptionSource {
    /// Active transition cannot be interrupted until completion.
    #[default]
    None,
    /// Only outgoing transitions from the source state may interrupt.
    CurrentState,
    /// Only outgoing transitions from the destination state may interrupt.
    NextState,
    /// Source state transitions take priority over destination state transitions.
    CurrentThenNext,
    /// Destination state transitions take priority over source state transitions.
    NextThenCurrent,
}

/// Blending algorithm selected for a state transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum TransitionBlendMode {
    /// Standard dual-pose linear/curved crossfade.
    #[default]
    Crossfade,
    /// $O(1)$ fifth-degree polynomial inertialization avoiding multi-pose combo stacking.
    Inertialization,
}

/// Easing curve applied to a transition blend factor `t in [0.0, 1.0]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub enum BlendCurve {
    /// Constant-rate linear interpolation `t`.
    #[default]
    Linear,
    /// Smooth cubic Hermite `t * t * (3.0 - 2.0 * t)`.
    EaseInOut,
    /// Cubic Bezier easing with normalized control points `[x1, y1, x2, y2]`.
    CustomCurve([f32; 4]),
}

/// Point event triggered when clip playback crosses `normalized_time`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimEventDef {
    /// Persistent event GUID.
    pub guid: StableEventId,
    /// Event identifier string (compiled into an `EventId`).
    pub name: String,
    /// Normalized clip timestamp in `[0.0, 1.0]`.
    pub normalized_time: f32,
    /// Optional floating-point payload passed without string allocation at runtime.
    pub float_val: f32,
    /// Optional integer payload passed without string allocation at runtime.
    pub int_val: i32,
}

/// Time-windowed event firing `WindowStart`, `WindowTick`, and guaranteed `WindowEnd` even on cut.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimEventWindowDef {
    /// Persistent event GUID.
    pub guid: StableEventId,
    /// Window identifier string (compiled into an `EventId`).
    pub name: String,
    /// Inclusive normalized start timestamp in `[0.0, 1.0]`.
    pub start_norm: f32,
    /// Exclusive normalized end timestamp in `[start_norm, 1.0]`.
    pub end_norm: f32,
    /// Optional floating-point payload.
    pub float_val: f32,
    /// Optional integer payload.
    pub int_val: i32,
}

/// Single sample entry inside a 1D blend tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlendPoint1DAsset {
    /// Logical clip slot GUID.
    pub clip_guid: StableClipId,
    /// Parameter threshold position on the 1D axis.
    pub threshold: f32,
    /// Local playback speed multiplier.
    pub speed: f32,
}

/// Single sample entry inside a 2D blend space.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlendPoint2DAsset {
    /// Logical clip slot GUID.
    pub clip_guid: StableClipId,
    /// 2D parameter space coordinates `[x, y]`.
    pub position: [f32; 2],
    /// Local playback speed multiplier.
    pub speed: f32,
}

/// Single channel inside a direct blend tree driven straight by a float parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DirectBlendEntryAsset {
    /// Logical clip slot GUID.
    pub clip_guid: StableClipId,
    /// Float parameter GUID supplying this clip's blend weight directly.
    pub weight_param_guid: StableParamId,
}

/// Motion source evaluated by a compiled state node.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StateMotionAsset {
    /// Single animation clip slot.
    Clip(StableClipId),
    /// 1D blend tree driven by `param_guid`.
    BlendTree1D {
        /// Driving float parameter GUID.
        param_guid: StableParamId,
        /// Optional sync group name for foot-phase locking.
        sync_group: Option<String>,
        /// Ordered 1D threshold points.
        points: Vec<BlendPoint1DAsset>,
    },
    /// 2D Delaunay-triangulated blend space driven by `(param_x_guid, param_y_guid)`.
    BlendTree2D {
        /// Horizontal axis float parameter GUID.
        param_x_guid: StableParamId,
        /// Vertical axis float parameter GUID.
        param_y_guid: StableParamId,
        /// Optional sync group name for foot-phase locking.
        sync_group: Option<String>,
        /// Sample points placed in 2D parameter space.
        points: Vec<BlendPoint2DAsset>,
    },
    /// Direct multi-clip blend tree (ideal for facial expressions, morphs, and additive layers).
    BlendTreeDirect {
        /// Entries whose weights are read directly from float parameters.
        entries: Vec<DirectBlendEntryAsset>,
    },
    /// Nested child state machine referenced by GUID.
    SubStateMachine(StableMachineId),
    /// Reserved forward-compatible reference for free-form pose-node graphs (Phase 11).
    PoseGraph {
        /// Stable pose-graph asset identifier.
        graph_guid: u64,
    },
}

/// State node definition inside a [`StateMachineAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateAsset {
    /// Persistent GUID surviving edits and hot-reloads.
    pub guid: StableNodeId,
    /// Editor display name.
    pub name: String,
    /// Motion evaluation payload (clip, blend tree, sub-state machine, or pose graph).
    pub motion: StateMotionAsset,
    /// Base playback speed multiplier (`1.0` normal).
    pub speed: f32,
    /// Optional float parameter GUID multiplying playback speed.
    pub speed_param_guid: Option<StableParamId>,
    /// Optional float parameter GUID directly driving normalized time (`[0.0, 1.0]`).
    pub motion_time_param_guid: Option<StableParamId>,
    /// Static normalized cycle offset in `[0.0, 1.0)`.
    pub cycle_offset: f32,
    /// Optional float parameter GUID supplying cycle offset.
    pub cycle_offset_param_guid: Option<StableParamId>,
    /// Static left/right pose mirroring toggle.
    pub mirror: bool,
    /// Optional bool parameter GUID controlling mirroring dynamically.
    pub mirror_param_guid: Option<StableParamId>,
    /// Whether the motion loops at normalized time `1.0`.
    pub looping: bool,
    /// Optional synchronization group name for phase-matched transitions.
    pub sync_group: Option<String>,
    /// Root motion axis extraction vs. pose baking policy.
    pub root_motion_mode: RootMotionMode,
    /// Optional motion warping target name active during `[0.0, 1.0]` if configured.
    pub warp_target: Option<String>,
    /// Point events attached to this state.
    pub events: Vec<AnimEventDef>,
    /// Windowed events attached to this state.
    pub event_windows: Vec<AnimEventWindowDef>,
    /// Custom float curves evaluated along normalized state time.
    #[serde(default)]
    pub curves: Vec<FloatCurveAsset>,
    /// Motion warping windows active over sub-intervals of state playback.
    #[serde(default)]
    pub warp_windows: Vec<WarpWindowAsset>,
    /// Node canvas coordinates `[x, y]` for the visual graph editor.
    pub editor_pos: [f32; 2],
}

/// Origin kind of a transition inside a state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransitionOrigin {
    /// Outgoing from a specific state GUID.
    State(StableNodeId),
    /// Outgoing from `AnyState` (fires from any active state in the machine).
    AnyState,
}

/// Destination kind of a transition inside a state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransitionDestination {
    /// Enters a target state (or sub-state machine) GUID.
    State(StableNodeId),
    /// Exits the current sub-state machine back to its parent machine.
    Exit,
}

/// Transition edge connecting states, `AnyState`, and `Exit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionAsset {
    /// Source origin (`State` or `AnyState`).
    pub origin: TransitionOrigin,
    /// Destination target (`State` or `Exit`).
    pub destination: TransitionDestination,
    /// When `true`, state normalized time must reach `exit_time` before firing.
    pub has_exit_time: bool,
    /// Normalized exit threshold (`0.0..=1.0+`).
    pub exit_time: f32,
    /// Blend duration in seconds.
    pub duration: f32,
    /// Whether an `AnyState` transition may re-enter the currently active state (defaults `false`).
    pub can_transition_to_self: bool,
    /// Evaluation priority (higher evaluated first).
    pub priority: i32,
    /// Editor debug toggle disabling this transition without deleting it.
    pub mute: bool,
    /// Editor debug toggle isolating transitions on the same origin.
    pub solo: bool,
    /// Interruption rules while crossfading.
    pub interruption_source: InterruptionSource,
    /// Respects transition priority order when interrupting.
    pub ordered_interruption: bool,
    /// Blending strategy (`Crossfade` vs `Inertialization`).
    pub blend_mode: TransitionBlendMode,
    /// Easing curve applied to the blend factor.
    pub blend_curve: BlendCurve,
    /// Optional per-bone blend timing profile name.
    pub blend_profile: Option<String>,
    /// Logical-AND list of conditions required to fire.
    pub conditions: Vec<TransitionConditionAsset>,
}

/// Hierarchical state machine container asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateMachineAsset {
    /// Persistent GUID identifying this machine.
    pub guid: StableMachineId,
    /// Editor display name.
    pub name: String,
    /// Entry state GUID entered when transitioning into this machine.
    pub entry_state_guid: Option<StableNodeId>,
    /// States and sub-state machine nodes owned directly by this machine.
    pub states: Vec<StateAsset>,
    /// Transitions originating from states or `AnyState` within this machine.
    pub transitions: Vec<TransitionAsset>,
}

/// Independent evaluation layer inside an [`AnimatorControllerAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerAsset {
    /// Persistent layer GUID.
    pub guid: StableLayerId,
    /// Editor display name (e.g., `"Base Layer"`, `"UpperBody"`).
    pub name: String,
    /// Root state machine GUID driving this layer.
    pub root_machine_guid: StableMachineId,
    /// Blending weight in `[0.0, 1.0]`.
    pub default_weight: f32,
    /// Override vs. Local/Mesh additive blending rule.
    pub blend_mode: LayerBlendMode,
    /// Optional bone/joint mask asset name.
    pub mask_name: Option<String>,
    /// Optional montage slot name injected at this layer's evaluation point.
    pub montage_slot: Option<String>,
    /// Optional phase-locking sync group name applied across states in this layer.
    pub sync_group: Option<String>,
}

/// Top-level serializable `.aeanimctrl` asset compiled into [`crate::CompiledAnimatorController`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorControllerAsset {
    /// Schema format version checked at compile time (`ANIMATOR_FORMAT_VERSION`).
    pub format_version: u32,
    /// Codec discriminant embedded for forward compatibility.
    pub codec_id: AnimationCodecId,
    /// Persistent controller asset GUID.
    pub guid: u64,
    /// Human-readable controller name.
    pub name: String,
    /// Logical clip slots referenced by states and blend trees.
    pub clip_slots: Vec<ClipSlotAsset>,
    /// Parameter definitions shared across all layers.
    pub parameters: Vec<ParameterAsset>,
    /// Custom float curve channel names declared by clips/controller.
    pub curve_names: Vec<(StableCurveId, String)>,
    /// Flat list of state machines (root + nested sub-state machines).
    pub state_machines: Vec<StateMachineAsset>,
    /// Ordered evaluation layers (`layers[0]` is the base layer).
    pub layers: Vec<LayerAsset>,
}

impl Default for AnimatorControllerAsset {
    fn default() -> Self {
        Self {
            format_version: ANIMATOR_FORMAT_VERSION,
            codec_id: AnimationCodecId::default(),
            guid: 0,
            name: String::new(),
            clip_slots: Vec::new(),
            parameters: Vec::new(),
            curve_names: Vec::new(),
            state_machines: Vec::new(),
            layers: Vec::new(),
        }
    }
}
