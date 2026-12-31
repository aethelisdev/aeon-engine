// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Generic subsystem extension read caches, FIFO command drainage, and ordered Step-6 hook
//! dispatch over [`ScriptManager`].

use super::coordinator::ScriptManager;
use super::state::ScriptTickInputs;
use crate::extensions::{ExtensionCommandQueue, ExtensionReadRegistry};
use std::any::Any;

impl ScriptManager {
    /// Returns immutable access to the heterogeneous extension read-cache registry exposed to scripts.
    #[must_use]
    pub const fn extensions(&self) -> &ExtensionReadRegistry {
        &self.extensions
    }

    /// Returns mutable access to the heterogeneous extension read-cache registry exposed to scripts.
    pub fn extensions_mut(&mut self) -> &mut ExtensionReadRegistry {
        &mut self.extensions
    }

    /// Returns mutable access to the coordinator's [`ExtensionCommandQueue`] so owning bridges can
    /// return recycled backing buffers after consuming drained commands.
    pub fn extension_commands_mut(&mut self) -> &mut ExtensionCommandQueue {
        &mut self.host.ext_commands
    }

    /// Resolves an interned [`crate::SymbolId`] string slice from the coordinator's symbol table.
    #[must_use]
    pub fn resolve_symbol(&self, sym: crate::SymbolId) -> Option<&str> {
        self.host.symbols.resolve(sym)
    }

    /// Drains resolved FIFO extension commands of type `T` queued during prior script execution phases.
    pub fn drain_extension_commands<T: Any + Send>(&mut self) -> Vec<T> {
        self.host.ext_commands.drain::<T>()
    }

    /// Shared deterministic schedule-safe extension dispatch helper reusing `schedule_scratch`
    /// without heap allocation in steady state.
    pub(super) fn dispatch_scheduled_extension_hooks(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        dt: f32,
        flush_world_commands: bool,
        mut visit: impl FnMut(&mut Self, &mut ScriptTickInputs<'_>, (u64, u64), f32),
    ) {
        if !inputs
            .event_bus
            .is_module_enabled(ae_plugin_api::EngineModule::Scripting)
        {
            return;
        }
        self.fill_schedule_scratch(false);
        let schedule = std::mem::take(&mut self.schedule_scratch);
        for &(_, key) in &schedule {
            visit(self, inputs, key, dt);
        }
        self.schedule_scratch = schedule;
        if flush_world_commands {
            self.dispatch_pending_signals(inputs, dt);
            self.dispatch_pending_custom_calls(inputs, dt);
            self.flush_commands_to_world(inputs, dt);
        }
    }

    /// Dispatches arbitrary subsystem hook payloads onto matching entity script attachments in
    /// deterministic `(event_order, execution_order, stack_index)` order, flushing reactive script
    /// signals, custom calls, and world commands cleanly upon completion.
    pub fn dispatch_extension_hooks<H: Any>(
        &mut self,
        inputs: &mut ScriptTickInputs<'_>,
        events: &[H],
        entity_bits_of: impl Fn(&H) -> u64,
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
        let schedule = std::mem::take(&mut self.schedule_scratch);
        for ev in events {
            let target_bits = entity_bits_of(ev);
            for &(_, key) in &schedule {
                if key.0 != target_bits {
                    continue;
                }
                let _ = self.invoke_on_instance(inputs, key, dt, false, |instance, ctx| {
                    instance.invoke_extension_hook(ev, ctx)
                });
            }
        }
        self.schedule_scratch = schedule;
        self.dispatch_pending_signals(inputs, dt);
        self.dispatch_pending_custom_calls(inputs, dt);
        self.flush_commands_to_world(inputs, dt);
    }
}
