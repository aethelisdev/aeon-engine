// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Step-6 deterministic animation event, window phase, and state transition dispatchers
//! routing `ae_animator` dispatches onto live entity script attachments in `Entity::to_bits()` order.

use super::coordinator::ScriptManager;
use super::state::ScriptTickInputs;
use crate::host_bridge::{AnimatorReadCache, AnimatorScriptCommand};
use ae_animator::{EventPhase, StatePhase};

/// Step-6 animation event, window lifecycle, or state transition queued for script dispatch.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimatorScriptEvent {
    /// Point animation event crossed during timeline sweep.
    PointEvent {
        /// Entity owning the animator emitting this event.
        entity_bits: u64,
        /// Optional resolved event string name (`""` if unknown).
        event_name: String,
        /// Dense compiled event ID.
        event_id: u32,
        /// Numeric float payload.
        float_val: f32,
        /// Numeric integer payload.
        int_val: i32,
    },
    /// Windowed animation event interval notification (`WindowStart`, `WindowTick`, `WindowEnd`).
    EventWindow {
        /// Entity owning the animator emitting this window phase.
        entity_bits: u64,
        /// Optional resolved event string name (`""` if unknown).
        event_name: String,
        /// Dense compiled event ID.
        event_id: u32,
        /// Window lifecycle phase.
        phase: EventPhase,
        /// Numeric float payload.
        float_val: f32,
        /// Numeric integer payload.
        int_val: i32,
    },
    /// State machine enter or exit transition notification.
    StateTransition {
        /// Entity owning the animator transitioning state.
        entity_bits: u64,
        /// Controller layer index.
        layer_id: u32,
        /// Human-readable state name.
        state_name: String,
        /// Dense compiled state ID.
        state_id: u32,
        /// `StatePhase::Enter` or `StatePhase::Exit`.
        phase: StatePhase,
    },
}

impl AnimatorScriptEvent {
    /// Returns owning entity packed bits used to order dispatches deterministically.
    #[must_use]
    pub const fn entity_bits(&self) -> u64 {
        match self {
            Self::PointEvent { entity_bits, .. }
            | Self::EventWindow { entity_bits, .. }
            | Self::StateTransition { entity_bits, .. } => *entity_bits,
        }
    }
}

impl ScriptManager {
    /// Returns mutable access to the lock-free animator read cache exposed to script queries.
    pub fn animator_cache_mut(&mut self) -> &mut AnimatorReadCache {
        &mut self.animator_cache
    }

    /// Replaces the lock-free animator read cache inspected by `anim_get_*` and `anim_is_in_state`.
    pub fn set_animator_cache(&mut self, cache: AnimatorReadCache) {
        self.animator_cache = cache;
    }

    /// Drains resolved FIFO animator commands queued during script execution phases.
    pub fn drain_animator_commands(&mut self) -> Vec<AnimatorScriptCommand> {
        std::mem::take(&mut self.host.pending_animator_commands)
    }

    /// Dispatches Step-6 animation events, event windows, and state enter/exit callbacks onto
    /// matching entity attachments in strict `(entity_bits, execution_order, stack_index)` order,
    /// flushing reactive gameplay commands cleanly upon completion.
    pub fn dispatch_animator_events(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        events: &[AnimatorScriptEvent],
        dt: f32,
    ) {
        if events.is_empty()
            || !inputs
                .event_bus
                .is_module_enabled(ae_plugin_api::EngineModule::Scripting)
        {
            return;
        }
        self.fill_schedule_scratch(false);
        for ev in events {
            let target_bits = ev.entity_bits();
            for idx in 0..self.schedule_scratch.len() {
                let key = self.schedule_scratch[idx].1;
                if key.0 != target_bits {
                    continue;
                }
                let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| match ev {
                    AnimatorScriptEvent::PointEvent {
                        event_name,
                        event_id,
                        float_val,
                        int_val,
                        ..
                    } => instance
                        .invoke_animation_event(event_name, *event_id, *float_val, *int_val, ctx),
                    AnimatorScriptEvent::EventWindow {
                        event_name,
                        event_id,
                        phase,
                        float_val,
                        int_val,
                        ..
                    } => instance.invoke_animation_event_window(
                        event_name, *event_id, *phase, *float_val, *int_val, ctx,
                    ),
                    AnimatorScriptEvent::StateTransition {
                        layer_id,
                        state_name,
                        state_id,
                        phase,
                        ..
                    } => instance.invoke_animator_state_change(
                        *layer_id,
                        state_name,
                        *state_id,
                        *phase == StatePhase::Enter,
                        ctx,
                    ),
                });
            }
        }
        self.dispatch_pending_signals(inputs, dt);
        self.dispatch_pending_custom_calls(inputs, dt);
        self.flush_commands_to_world(inputs, dt);
    }
}