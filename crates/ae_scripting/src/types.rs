// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared scripting metadata, schema descriptors, snapshot containers, debug primitives,
//! and per-file frame budget telemetry types.

use crate::symbols::SymbolId;
use ae_plugin_api::{ScriptLanguageKind, ScriptPropertyValue};
use serde::{Deserialize, Serialize};

/// Preferred WebAssembly virtual machine backend selected in Editor Preferences and Exports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum WasmVmPreference {
    /// Uses Wasmtime JIT on desktop when compiled in, and Wasmi interpreter elsewhere.
    #[default]
    Auto,
    /// Forces portable zero-JIT Wasmi bytecode execution (lowest memory footprint, Android-safe).
    Wasmi,
    /// Forces native Cranelift JIT execution when compiled with `backend-wasmtime`.
    Wasmtime,
}

/// Execution phase within a single simulation frame or edit-time validation pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ScriptLifecyclePhase {
    /// Edit-mode validation hook triggered when Inspector properties change before Play mode.
    Validate,
    /// First-activation hook invoked once when an enabled script instance begins running.
    Start,
    /// Deterministic fixed-timestep physics hook.
    FixedUpdate,
    /// Variable-timestep per-frame gameplay hook.
    Update,
    /// Post-gameplay update hook (ideal for camera rig tracking and final alignment).
    LateUpdate,
    /// Cleanup hook executed on entity despawn, script removal, or Play-to-Edit transition.
    Destroy,
}

/// Reflected schema kind describing how an exported script property behaves in tooling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ScriptPropertyKind {
    /// Boolean toggle checkbox.
    Bool,
    /// Signed 64-bit integer field.
    Int,
    /// Single-precision floating-point scalar or bounded range slider.
    Float,
    /// 3D Cartesian vector (`[x, y, z]`).
    Vec3,
    /// Linear/sRGB RGBA color picker swatch.
    ColorRgba,
    /// Persistent entity reference remapped automatically across prefab spawns.
    EntityGuid,
    /// Normalized virtual asset or prefab path selector.
    AssetPath,
    /// Enumerated dropdown populated with named variants.
    Enum {
        /// Ordered display names corresponding to zero-based variant indices.
        variants: Vec<String>,
    },
}

/// Complete reflected descriptor for a single exported script parameter.
///
/// Generated optionally by WASM (`ae_describe_properties`) or Rhai (`describe_properties`)
/// modules so the editor Inspector can render grouped, typed controls cleanly.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptPropertyDescriptor {
    /// Stable property identifier matching [`ae_plugin_api::ScriptAttachment::overrides`] keys.
    pub name: String,
    /// Optional collapsible Inspector group heading (e.g. `"Combat"`, `"Movement"`).
    pub group: Option<String>,
    /// Data and widget representation kind.
    pub kind: ScriptPropertyKind,
    /// Default value applied when no user override or preserved snapshot value exists.
    pub default_value: ScriptPropertyValue,
    /// Optional inclusive numeric `[min, max]` slider bounds for `Int` or `Float` fields.
    pub range: Option<[f32; 2]>,
    /// Optional numeric scrub increment step.
    pub step: Option<f32>,
    /// Optional tooltip displayed on Inspector hover.
    pub tooltip: Option<String>,
}

/// Schema-evolution-resilient hot-reload snapshot keyed by field symbol name and value variant.
///
/// Unlike fragile positional binary blobs, fields added after reload keep their defaults and
/// removed or type-changed fields are silently discarded without corrupting memory offsets.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScriptStateSnapshot {
    /// Preserved `(field_name_symbol, typed_value)` pairs captured prior to reload.
    pub fields: Vec<(SymbolId, ScriptPropertyValue)>,
}

impl ScriptStateSnapshot {
    /// Creates an empty [`ScriptStateSnapshot`].
    #[must_use]
    pub const fn new() -> Self {
        Self { fields: Vec::new() }
    }

    /// Appends or replaces the snapshot value associated with `name`.
    pub fn insert(&mut self, name: SymbolId, value: ScriptPropertyValue) {
        if let Some((_, existing)) = self.fields.iter_mut().find(|(k, _)| *k == name) {
            *existing = value;
        } else {
            self.fields.push((name, value));
        }
    }

    /// Looks up a preserved snapshot field matching both `name` and expected `template` variant.
    ///
    /// Returns `None` when the field was absent before reload or changed data type across edits.
    #[must_use]
    pub fn get_matching(
        &self,
        name: SymbolId,
        template: &ScriptPropertyValue,
    ) -> Option<&ScriptPropertyValue> {
        self.fields
            .iter()
            .find(|(k, v)| *k == name && v.same_variant_kind(template))
            .map(|(_, v)| v)
    }
}

/// Execution health of a single live script attachment instance.
///
/// Faulted instances are isolated cleanly so other entities and scripts continue running.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum ScriptRuntimeStatus {
    /// Loaded cleanly and awaiting first frame activation or currently disabled.
    #[default]
    Idle,
    /// Actively ticking in Play mode.
    Running,
    /// Halted due to runtime error, invalid binary, or exceeded fuel/operation budget.
    Faulted {
        /// Diagnostic failure description.
        message: String,
        /// Source file associated with the error, when available.
        file: Option<String>,
        /// One-based line number inside `file`, when available.
        line: Option<u32>,
    },
}

/// Severity classification for caller-tracked script logs routed to the editor Console.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScriptLogLevel {
    /// Informational diagnostic message.
    Info,
    /// Non-fatal runtime warning.
    Warn,
    /// Fault or assertion error diagnostic.
    Error,
}

/// Structured script log entry carrying optional caller source file and line numbers for
/// direct click-to-open navigation inside external code editors (`$EDITOR`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptLogEntry {
    /// Diagnostic severity.
    pub level: ScriptLogLevel,
    /// Raw `Entity::to_bits().get()` identifier of the emitting entity (`0` if system-wide).
    pub entity_bits: u64,
    /// Script attachment identifier emitting this message (`0` if system-wide).
    pub attachment_id: u64,
    /// Logged message text.
    pub message: String,
    /// Optional source file path captured via `#[track_caller]`, `__FILE__`, or `@src()`.
    pub source_file: Option<String>,
    /// Optional 1-based line number inside [`Self::source_file`].
    pub source_line: Option<u32>,
}

/// Transient single-frame 3D debug wireframe primitive requested by a script.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ScriptDebugShape {
    /// World-space 3D line segment rendered for the current frame.
    Line {
        /// Segment start coordinates in world space.
        start: [f32; 3],
        /// Segment end coordinates in world space.
        end: [f32; 3],
        /// Linear RGB line color.
        color: [f32; 3],
    },
    /// World-space 3-ring wireframe sphere rendered for the current frame.
    Sphere {
        /// Sphere center in world space.
        center: [f32; 3],
        /// Sphere radius in world units (clamped positive; non-finite values ignored).
        radius: f32,
        /// Linear RGB wireframe color.
        color: [f32; 3],
    },
}

/// Lifecycle phase of a solid collision contact or sensor trigger pair event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum ContactPhase {
    /// Initial contact/overlap established during this physics step (`on_*_enter`).
    Enter = 0,
    /// Persistent contact/overlap maintained across subsequent steps (`on_*_stay`).
    Stay = 1,
    /// Separation, collider disable, or entity despawn ending the pair (`on_*_exit`).
    Exit = 2,
}

/// Forwarded physical collision contact summary delivered to attached script callbacks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScriptCollisionEvent {
    /// Packed bits of entity A.
    pub entity_a_bits: u64,
    /// Packed bits of entity B.
    pub entity_b_bits: u64,
    /// Normal vector from contact pair when entering or staying in collision.
    pub normal: [f32; 3],
    /// Impulse magnitude exchanged at contact.
    pub impulse: f32,
    /// Pair lifecycle phase (`Enter`, `Stay`, or `Exit`).
    pub phase: ContactPhase,
}

/// Forwarded sensor trigger overlap transition delivered to attached script callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScriptTriggerEvent {
    /// Packed bits of first entity in trigger pair.
    pub entity_a_bits: u64,
    /// Packed bits of second entity in trigger pair.
    pub entity_b_bits: u64,
    /// Pair lifecycle phase (`Enter`, `Stay`, or `Exit`).
    pub phase: ContactPhase,
}

/// Extension hook event forwarded when a 2D physics joint ruptures due to break force/torque.
///
/// Dispatched via [`crate::ScriptInstance::invoke_extension_hook`] onto the owning entity's
/// script attachments without enlarging the core [`crate::ScriptInstance`] trait surface.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct JointBrokenScriptEvent2D {
    /// Entity that owned the ruptured joint.
    pub owner_entity_bits: u64,
    /// Connected entity bits (`0` when anchored to the world).
    pub connected_entity_bits: u64,
    /// Runtime dynamic joint slot token (`0` for authored ECS `Joint2D`).
    pub dynamic_joint_id: u64,
    /// Peak linear reaction force magnitude (Newtons) at rupture.
    pub peak_force: f32,
    /// Peak reaction torque magnitude (N·m) at rupture.
    pub peak_torque: f32,
}

/// Aggregated per-script-file CPU budget telemetry for one frame (`Stats` panel breakdown).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptPerFileTelemetry {
    /// Normalized virtual path of the script file (e.g. `"Scripts/enemy_ai.wasm"`).
    pub script_path: String,
    /// Runtime backend executing this file.
    pub language: ScriptLanguageKind,
    /// Summed CPU execution time in microseconds across all instances of this script this frame.
    pub total_exec_us: u64,
    /// Number of active instances evaluated this frame.
    pub instance_count: u32,
    /// Number of instances currently in [`ScriptRuntimeStatus::Faulted`].
    pub faulted_count: u32,
}

/// Frame-wide scripting budget snapshot ordered descending by CPU cost.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ScriptBudgetSnapshot {
    /// Sum of CPU execution time across all script files in microseconds.
    pub total_exec_us: u64,
    /// Total active script instances evaluated this frame.
    pub total_instances: u32,
    /// Total faulted instances across the active session.
    pub total_faulted: u32,
    /// Per-file breakdown sorted descending by [`ScriptPerFileTelemetry::total_exec_us`].
    pub per_file: Vec<ScriptPerFileTelemetry>,
}

/// Maximum byte length allowed for a single cross-script [`ScriptCustomCall`] payload (`64 KiB`).
pub const MAX_CUSTOM_CALL_PAYLOAD_BYTES: usize = 64 * 1024;

/// Deferred cross-script custom function invocation routed safely across backends without
/// re-entrant mutable backend borrows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptCustomCall {
    /// Target live entity bits (`!= 0`).
    pub target_entity_bits: u64,
    /// Optional exact normalized script path symbol (`SymbolId::INVALID` matches all enabled scripts on target).
    pub script_sym: SymbolId,
    /// Interned target exported function name symbol.
    pub fn_sym: SymbolId,
    /// Opaque serialized invocation payload bytes passed directly to the callee.
    pub payload: Vec<u8>,
}
