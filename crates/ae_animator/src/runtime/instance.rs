// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-entity runtime [`AnimatorInstance`] orchestrating parameters, layers, montages, and LOD.

use super::params::ParameterBank;
use super::snapshot::{AnimatorSnapshot, capture_snapshot, reconcile_hot_reload, restore_snapshot};
use super::state_machine::{EvalScratch, LayerRuntime, LayerStepCtx, LayerStepOut};
use super::sync::SyncGroupTracker;
use super::transitions::{crossfade_state_on_layer, play_state_on_layer};
use crate::compiled::{CompiledAnimatorController, CompiledClipOverrideTable};
use crate::diagnostics::CompileDiagnostic;
use crate::ids::{MontageId, ParamId, SectionId, stable_guid_from_bytes};
use crate::montage::{CompiledMontage, MontagePlayRequest, MontagePlayer};
use crate::output::{AnimatorEvalOutput, EventDispatch, StateTransitionDispatch};

/// Per-entity live animator runtime component evaluating compiled controllers cleanly without
/// steady-state heap allocations.
#[derive(Debug, Clone)]
pub struct AnimatorInstance {
    /// Persistent GUID of the bound controller.
    pub controller_guid: u64,
    /// Dense parameter bank supporting damped floats and conditional triggers.
    pub params: ParameterBank,
    /// Active evaluation layer runtimes matching `CompiledAnimatorController::layers`.
    pub layers: Vec<LayerRuntime>,
    /// Active and queued montages across layer injection slots.
    pub montages: MontagePlayer,
    /// Synchronized cycle phase tracker across sync groups.
    pub sync: SyncGroupTracker,
    /// Evaluation LOD interval (`1` = every tick, `2` = every 2nd tick, `4` = every 4th tick).
    pub update_interval: u8,
    /// Crowd LOD hint requesting downstream 3D IK passes to skip this entity.
    pub skip_ik_pass: bool,
    /// Global playback speed multiplier applied across all layers (`0.0` pauses, `< 0.0` reverses).
    pub speed: f32,
    pub(crate) frame_counter: u8,
    pub(crate) accumulated_dt: f32,
    pub(crate) pending_events: Vec<EventDispatch>,
    pub(crate) pending_transitions: Vec<StateTransitionDispatch>,
    pub(crate) last_cached_output: AnimatorEvalOutput,
    scratch: EvalScratch,
}

impl AnimatorInstance {
    /// Creates a new [`AnimatorInstance`] initialized at every layer's entry state.
    #[must_use]
    pub fn new(compiled: &CompiledAnimatorController) -> Self {
        let mut init_transitions = Vec::new();
        let mut layers = Vec::with_capacity(compiled.layers.len());
        for idx in 0..compiled.layers.len() {
            layers.push(LayerRuntime::from_layer(
                compiled,
                idx,
                &mut init_transitions,
            ));
        }
        Self {
            controller_guid: compiled.guid,
            params: ParameterBank::from_compiled(compiled),
            layers,
            montages: MontagePlayer::default(),
            sync: SyncGroupTracker::default(),
            update_interval: 1,
            skip_ik_pass: false,
            speed: 1.0,
            frame_counter: 0,
            accumulated_dt: 0.0,
            pending_events: Vec::new(),
            pending_transitions: init_transitions,
            last_cached_output: AnimatorEvalOutput::default(),
            scratch: EvalScratch::default(),
        }
    }

    /// Sets the global playback speed multiplier (`0.0` pauses, negative values play in reverse).
    /// Ignores non-finite values.
    pub fn set_speed(&mut self, speed: f32) {
        if speed.is_finite() {
            self.speed = speed;
        }
    }

    /// Immediately jumps layer `layer_id` to `state_name_hash` at `normalized_time`, resetting
    /// loop count and completion flags. Logs a warning and leaves state untouched if missing.
    pub fn play_state(
        &mut self,
        compiled: &CompiledAnimatorController,
        layer_id: u32,
        state_name_hash: u64,
        normalized_time: f32,
    ) -> bool {
        self.ensure_layer_runtimes(compiled);
        let Some(layer_idx) = compiled.find_layer_index_by_id(layer_id) else {
            log::warn!(
                "Animator play_state skipped: layer {} not found on controller {}",
                layer_id,
                compiled.guid
            );
            return false;
        };
        let Some(layer_rt) = self.layers.get_mut(layer_idx) else {
            return false;
        };
        let applied = play_state_on_layer(
            compiled,
            layer_idx,
            layer_rt,
            state_name_hash,
            normalized_time,
            &mut self.pending_events,
            &mut self.pending_transitions,
        );
        if applied {
            self.frame_counter = 0;
        }
        applied
    }

    /// Immediately jumps layer `layer_id` to authored `state_name` at `normalized_time`.
    pub fn play_state_by_name(
        &mut self,
        compiled: &CompiledAnimatorController,
        layer_id: u32,
        state_name: &str,
        normalized_time: f32,
    ) -> bool {
        self.play_state(
            compiled,
            layer_id,
            stable_guid_from_bytes(state_name.as_bytes()),
            normalized_time,
        )
    }

    /// Smoothly crossfades layer `layer_id` into `state_name_hash` over `duration_secs`.
    /// Cleanly absorbs any in-flight transition; logs a warning and no-ops if missing.
    pub fn crossfade_state(
        &mut self,
        compiled: &CompiledAnimatorController,
        layer_id: u32,
        state_name_hash: u64,
        duration_secs: f32,
    ) -> bool {
        self.ensure_layer_runtimes(compiled);
        let Some(layer_idx) = compiled.find_layer_index_by_id(layer_id) else {
            log::warn!(
                "Animator crossfade skipped: layer {} not found on controller {}",
                layer_id,
                compiled.guid
            );
            return false;
        };
        let Some(layer_rt) = self.layers.get_mut(layer_idx) else {
            return false;
        };
        let applied = crossfade_state_on_layer(
            compiled,
            layer_idx,
            layer_rt,
            state_name_hash,
            duration_secs,
            &mut self.pending_events,
            &mut self.pending_transitions,
        );
        if applied {
            self.frame_counter = 0;
        }
        applied
    }

    /// Smoothly crossfades layer `layer_id` into authored `state_name` over `duration_secs`.
    pub fn crossfade_state_by_name(
        &mut self,
        compiled: &CompiledAnimatorController,
        layer_id: u32,
        state_name: &str,
        duration_secs: f32,
    ) -> bool {
        self.crossfade_state(
            compiled,
            layer_id,
            stable_guid_from_bytes(state_name.as_bytes()),
            duration_secs,
        )
    }

    fn ensure_layer_runtimes(&mut self, compiled: &CompiledAnimatorController) {
        if self.layers.len() != compiled.layers.len() {
            self.layers.clear();
            for idx in 0..compiled.layers.len() {
                self.layers.push(LayerRuntime::from_layer(
                    compiled,
                    idx,
                    &mut self.pending_transitions,
                ));
            }
        }
    }

    /// Configures crowd animation update LOD (`interval` clamped to `>= 1`).
    pub fn set_lod(&mut self, update_interval: u8, skip_ik_pass: bool) {
        self.update_interval = update_interval.max(1);
        self.skip_ik_pass = skip_ik_pass;
    }

    /// Sets a boolean parameter by dense [`ParamId`].
    pub fn set_bool(&mut self, id: ParamId, val: bool) {
        self.params.set_bool(id, val);
    }

    /// Sets an integer parameter by dense [`ParamId`].
    pub fn set_int(&mut self, id: ParamId, val: i32) {
        self.params.set_int(id, val);
    }

    /// Sets a float parameter target by dense [`ParamId`]; ignores non-finite values.
    pub fn set_float(&mut self, id: ParamId, val: f32) {
        self.params.set_float(id, val);
    }

    /// Arms a trigger parameter by dense [`ParamId`]; consumed only on fired transitions.
    pub fn set_trigger(&mut self, id: ParamId) {
        self.params.set_trigger(id);
    }

    /// Manually resets a trigger parameter by dense [`ParamId`].
    pub fn reset_trigger(&mut self, id: ParamId) {
        self.params.reset_trigger(id);
    }

    /// Reads a boolean parameter.
    #[must_use]
    pub fn get_bool(&self, id: ParamId) -> bool {
        self.params.get_bool(id)
    }

    /// Reads an integer parameter.
    #[must_use]
    pub fn get_int(&self, id: ParamId) -> i32 {
        self.params.get_int(id)
    }

    /// Reads the current smoothed float parameter.
    #[must_use]
    pub fn get_float(&self, id: ParamId) -> f32 {
        self.params.get_float(id)
    }

    /// Starts or queues playback of a [`CompiledMontage`] according to its slot overlap policy.
    pub fn play_montage(&mut self, req: MontagePlayRequest, montages: &[CompiledMontage]) {
        self.montages.play(req, montages, &mut self.pending_events);
    }

    /// Jumps an active montage directly to `section`, closing open event windows via `WindowEnd`.
    pub fn jump_to_montage_section(
        &mut self,
        montage_id: MontageId,
        section: SectionId,
        montages: &[CompiledMontage],
    ) -> bool {
        self.montages
            .jump_to_section(montage_id, section, montages, &mut self.pending_events)
    }

    /// Dynamically redirects the next section following `from_section`.
    pub fn set_next_montage_section(
        &mut self,
        montage_id: MontageId,
        from_section: SectionId,
        next_section: Option<SectionId>,
    ) -> bool {
        self.montages
            .set_next_section(montage_id, from_section, next_section)
    }

    /// Stops a montage (or fades it out over `blend_out_override`), firing `WindowEnd` immediately.
    pub fn stop_montage(
        &mut self,
        montage_id: MontageId,
        blend_out_override: Option<f32>,
        montages: &[CompiledMontage],
    ) {
        self.montages.stop(
            montage_id,
            blend_out_override,
            montages,
            &mut self.pending_events,
        );
    }

    /// Captures a deterministic snapshot for save/load and same-platform verification.
    #[must_use]
    pub fn capture_snapshot(&self) -> AnimatorSnapshot {
        capture_snapshot(self)
    }

    /// Restores this instance cleanly from a previously captured [`AnimatorSnapshot`].
    pub fn restore_snapshot(&mut self, snapshot: &AnimatorSnapshot) -> bool {
        restore_snapshot(self, snapshot)
    }

    /// Reconciles live state after `old_compiled` hot-reloads into `new_compiled`.
    pub fn reconcile_hot_reload(
        &mut self,
        old_compiled: &CompiledAnimatorController,
        new_compiled: &CompiledAnimatorController,
        diags: &mut Vec<CompileDiagnostic>,
    ) {
        reconcile_hot_reload(self, old_compiled, new_compiled, diags);
    }

    /// Evaluates state machines, parameters, sync groups, montages, events, and curves over `dt`
    /// seconds into `out` without steady-state heap allocations.
    pub fn evaluate(
        &mut self,
        compiled: &CompiledAnimatorController,
        overrides: &CompiledClipOverrideTable,
        montages: &[CompiledMontage],
        dt: f32,
        out: &mut AnimatorEvalOutput,
    ) {
        out.clear();
        let safe_dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let interval = self.update_interval.max(1);

        if interval > 1 {
            self.accumulated_dt += safe_dt;
            let step_due = self.frame_counter == 0;
            self.frame_counter = (self.frame_counter + 1) % interval;
            if !step_due {
                // Replay cached pose/layers/curves while draining only immediate queued events.
                out.pose_reused_from_cache = true;
                out.layers
                    .extend_from_slice(&self.last_cached_output.layers);
                out.samples
                    .extend_from_slice(&self.last_cached_output.samples);
                out.pose_graphs
                    .extend_from_slice(&self.last_cached_output.pose_graphs);
                out.param_scalars
                    .extend_from_slice(&self.last_cached_output.param_scalars);
                out.curves
                    .extend_from_slice(&self.last_cached_output.curves);
                out.warp_windows
                    .extend_from_slice(&self.last_cached_output.warp_windows);
                out.events.append(&mut self.pending_events);
                out.transitions.append(&mut self.pending_transitions);
                return;
            }
        }

        let effective_dt = if interval > 1 {
            let d = self.accumulated_dt;
            self.accumulated_dt = 0.0;
            d
        } else {
            safe_dt
        };

        out.events.append(&mut self.pending_events);
        out.transitions.append(&mut self.pending_transitions);

        self.params.advance_damping(effective_dt);
        self.sync.begin_step();

        if self.layers.len() != compiled.layers.len() {
            self.layers.clear();
            for idx in 0..compiled.layers.len() {
                self.layers.push(LayerRuntime::from_layer(
                    compiled,
                    idx,
                    &mut out.transitions,
                ));
            }
        }

        for layer_idx in 0..compiled.layers.len() {
            let layer_def = compiled.layers[layer_idx];
            if let Some(layer_rt) = self.layers.get_mut(layer_idx) {
                let mut ctx = LayerStepCtx {
                    compiled,
                    overrides,
                    layer_idx,
                    dt: effective_dt,
                    instance_speed: self.speed,
                    params: &mut self.params,
                    sync: &mut self.sync,
                    scratch: &mut self.scratch,
                };
                let mut step_out = LayerStepOut {
                    layers: &mut out.layers,
                    samples: &mut out.samples,
                    pose_graphs: &mut out.pose_graphs,
                    curves: &mut out.curves,
                    warps: &mut out.warp_windows,
                    events: &mut out.events,
                    transitions: &mut out.transitions,
                };
                layer_rt.step(&mut ctx, &mut step_out);
            }

            // Inject any montages targeting this layer's slot directly under this layer's mask!
            if let Some(slot_id) = layer_def.montage_slot {
                let _ = self.montages.step_and_emit(
                    effective_dt,
                    montages,
                    layer_def.layer_id,
                    slot_id,
                    out,
                );
            }
        }

        self.params.write_scalars_into(&mut out.param_scalars);

        // Update cached replay output (excluding transient events/transitions).
        self.last_cached_output.layers.clear();
        self.last_cached_output
            .layers
            .extend_from_slice(&out.layers);
        self.last_cached_output.samples.clear();
        self.last_cached_output
            .samples
            .extend_from_slice(&out.samples);
        self.last_cached_output.pose_graphs.clear();
        self.last_cached_output
            .pose_graphs
            .extend_from_slice(&out.pose_graphs);
        self.last_cached_output.param_scalars.clear();
        self.last_cached_output
            .param_scalars
            .extend_from_slice(&out.param_scalars);
        self.last_cached_output.curves.clear();
        self.last_cached_output
            .curves
            .extend_from_slice(&out.curves);
        self.last_cached_output.warp_windows.clear();
        self.last_cached_output
            .warp_windows
            .extend_from_slice(&out.warp_windows);
    }
}
