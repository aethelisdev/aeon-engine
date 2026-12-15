// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! ECS [`Animator`] component binding compiled state-machine runtime state, LOD settings, and
//! unified dual-layer snapshots into [`ae_ecs::ComponentRegistry`].

use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimatorInstance, AnimatorSnapshot, CompileDiagnostic,
    CompiledAnimatorController, capture_snapshot, reconcile_hot_reload, restore_snapshot,
};
use serde::{Deserialize, Serialize};

use crate::identity::AssetGuid;

/// Frustum visibility culling strategy evaluated before stepping an [`Animator`] instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum AnimatorCullingMode {
    /// Steps state machines, events, and pose evaluation unconditionally regardless of visibility.
    #[default]
    AlwaysAnimate,
    /// Advances timers, transitions, and event dispatchers off-screen while skipping expensive pose
    /// and IK evaluation until visible again.
    CullUpdateTransforms,
    /// Freezes animator time progression completely whenever the entity is outside the frustum.
    CullCompletely,
}

/// Unified serializable snapshot combining `ae_animator::AnimatorSnapshot` with optional opaque
/// 3D pose runtime inertialization state (`ae_animation::PoseRuntimeSnapshot`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnimatorComponentSnapshot {
    /// Snapshot container schema version matching `ANIMATOR_FORMAT_VERSION`.
    pub format_version: u32,
    /// Compiled state-machine runtime state (damped floats, montages, sync phases, event cursors).
    pub animator: AnimatorSnapshot,
    /// Optional serialized 3D `PoseRuntimeSnapshot` payload (`None` for 2D or idle poses).
    pub pose_runtime_bytes: Option<Vec<u8>>,
}

/// ECS animator component shared across 2D sprite and 3D skeletal entities.
///
/// Persists authoring asset GUIDs, LOD cadence, culling settings, and optional combined
/// [`AnimatorComponentSnapshot`] through `postcard` and JSON serialization in
/// [`crate::engine_component_registry`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Animator {
    /// Persistent 128-bit GUID referencing the `.aeanimctrl` asset on disk or `.aepak`.
    pub controller_guid: AssetGuid,
    /// Optional 128-bit GUID referencing a `.aeanimoverride` variant clip table.
    pub override_guid: Option<AssetGuid>,
    /// Active playback flag (`false` freezes controller progression in simulation ticks).
    pub enabled: bool,
    /// Playback delta-time multiplier clamped to non-negative finite values.
    pub speed: f32,
    /// Forwards root motion deltas from animation evaluation to character physics/transform.
    pub apply_root_motion: bool,
    /// Evaluation interval LOD (`1` = every tick, `2` = every 2nd tick, `4` = every 4th tick).
    pub update_interval: u8,
    /// Distance LOD hint allowing downstream 3D IK solvers to bypass expensive solves.
    pub skip_ik_pass: bool,
    /// Behavior when the animated entity lies outside active camera frustums.
    pub culling_mode: AnimatorCullingMode,
    /// Optional persisted dual-layer runtime snapshot restored automatically when rebinding.
    pub snapshot: Option<AnimatorComponentSnapshot>,
    /// Lazily instantiated live controller runtime (`None` while unattached in pure ECS storage).
    #[serde(skip)]
    pub runtime: Option<AnimatorInstance>,
}

impl Default for Animator {
    fn default() -> Self {
        Self {
            controller_guid: AssetGuid::NIL,
            override_guid: None,
            enabled: true,
            speed: 1.0,
            apply_root_motion: false,
            update_interval: 1,
            skip_ik_pass: false,
            culling_mode: AnimatorCullingMode::AlwaysAnimate,
            snapshot: None,
            runtime: None,
        }
    }
}

impl PartialEq for Animator {
    fn eq(&self, other: &Self) -> bool {
        self.controller_guid == other.controller_guid
            && self.override_guid == other.override_guid
            && self.enabled == other.enabled
            && self.speed == other.speed
            && self.apply_root_motion == other.apply_root_motion
            && self.update_interval == other.update_interval
            && self.skip_ik_pass == other.skip_ik_pass
            && self.culling_mode == other.culling_mode
            && self.snapshot == other.snapshot
    }
}

impl Animator {
    /// Creates an [`Animator`] component targeting `controller_guid` with default settings.
    #[must_use]
    pub fn with_controller(controller_guid: AssetGuid) -> Self {
        Self {
            controller_guid,
            ..Default::default()
        }
    }

    /// Binds an optional `.aeanimoverride` asset GUID onto this component.
    #[must_use]
    pub fn with_override(mut self, override_guid: AssetGuid) -> Self {
        self.override_guid = Some(override_guid);
        self
    }

    /// Computes sanitized evaluation delta time applying `enabled`, `speed`, and finiteness guards.
    #[must_use]
    pub fn effective_dt(&self, raw_dt: f32) -> f32 {
        if !self.enabled || !raw_dt.is_finite() || raw_dt <= 0.0 {
            return 0.0;
        }
        let safe_speed = if self.speed.is_finite() {
            self.speed.max(0.0)
        } else {
            1.0
        };
        raw_dt * safe_speed
    }

    /// Ensures a live [`AnimatorInstance`] exists bound to `compiled`, restoring matching persisted
    /// snapshot state on first bind and synchronizing LOD fields.
    pub fn ensure_runtime(
        &mut self,
        compiled: &CompiledAnimatorController,
    ) -> &mut AnimatorInstance {
        let needs_init = self
            .runtime
            .as_ref()
            .is_none_or(|inst| inst.controller_guid != compiled.guid);
        if needs_init {
            let mut inst = AnimatorInstance::new(compiled);
            if let Some(ref snap) = self.snapshot
                && snap.format_version <= ANIMATOR_FORMAT_VERSION
                && snap.animator.controller_guid == compiled.guid
            {
                let _ = restore_snapshot(&mut inst, &snap.animator);
            }
            self.runtime = Some(inst);
        }
        let inst = self
            .runtime
            .get_or_insert_with(|| AnimatorInstance::new(compiled));
        inst.set_lod(self.update_interval, self.skip_ik_pass);
        inst
    }

    /// Captures a unified snapshot combining the active `ae_animator` state and optional 3D
    /// `PoseRuntimeSnapshot` payload without mutating live playback.
    #[must_use]
    pub fn capture_snapshot(
        &self,
        pose_runtime_bytes: Option<Vec<u8>>,
    ) -> Option<AnimatorComponentSnapshot> {
        if let Some(ref inst) = self.runtime {
            return Some(AnimatorComponentSnapshot {
                format_version: ANIMATOR_FORMAT_VERSION,
                animator: capture_snapshot(inst),
                pose_runtime_bytes,
            });
        }
        let mut fallback = self.snapshot.clone()?;
        if pose_runtime_bytes.is_some() {
            fallback.pose_runtime_bytes = pose_runtime_bytes;
        }
        Some(fallback)
    }

    /// Writes the current runtime state + `pose_runtime_bytes` into [`Self::snapshot`] prior to
    /// world/save serialization (`ComponentRegistry::capture`).
    pub fn sync_snapshot(&mut self, pose_runtime_bytes: Option<Vec<u8>>) -> bool {
        let captured = self.capture_snapshot(pose_runtime_bytes);
        if captured.is_some() {
            self.snapshot = captured;
            true
        } else {
            false
        }
    }

    /// Restores both persisted `self.snapshot` and live `self.runtime` from `snapshot`.
    ///
    /// Returns `false` if `snapshot.format_version` exceeds [`ANIMATOR_FORMAT_VERSION`] or the
    /// inner animator snapshot is incompatible.
    pub fn restore_snapshot(
        &mut self,
        snapshot: &AnimatorComponentSnapshot,
        compiled: &CompiledAnimatorController,
    ) -> bool {
        if snapshot.format_version > ANIMATOR_FORMAT_VERSION {
            return false;
        }
        let inst = self
            .runtime
            .get_or_insert_with(|| AnimatorInstance::new(compiled));
        if !restore_snapshot(inst, &snapshot.animator) {
            return false;
        }
        self.update_interval = inst.update_interval;
        self.skip_ik_pass = inst.skip_ik_pass;
        self.snapshot = Some(snapshot.clone());
        true
    }

    /// Reconciles live runtime state across a hot-reloaded controller compilation and refreshes
    /// any stored snapshot.
    pub fn reconcile_hot_reload(
        &mut self,
        old_compiled: &CompiledAnimatorController,
        new_compiled: &CompiledAnimatorController,
        diags: &mut Vec<CompileDiagnostic>,
    ) {
        let pose_bytes = self
            .snapshot
            .as_ref()
            .and_then(|s| s.pose_runtime_bytes.clone());
        if let Some(ref mut inst) = self.runtime {
            reconcile_hot_reload(inst, old_compiled, new_compiled, diags);
            if self.snapshot.is_some() {
                self.snapshot = Some(AnimatorComponentSnapshot {
                    format_version: ANIMATOR_FORMAT_VERSION,
                    animator: capture_snapshot(inst),
                    pose_runtime_bytes: pose_bytes,
                });
            }
        }
    }
}
