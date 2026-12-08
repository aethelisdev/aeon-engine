// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Step-6 animation event, window phase, and state transition export invocation for `WasmiInstance`.

use super::instance::WasmiInstance;
use crate::abi_contract::{
    EXPORT_ON_ANIMATION_EVENT, EXPORT_ON_ANIMATION_EVENT_WINDOW, EXPORT_ON_STATE_ENTER,
    EXPORT_ON_STATE_EXIT,
};
use ae_animator::EventPhase;
use ae_scripting::ScriptHostContext;

impl WasmiInstance {
    pub(super) fn write_name_to_scratch_or_empty(&mut self, name: &str) -> (i32, i32) {
        if name.is_empty() {
            return (0, 0);
        }
        let bytes = name.as_bytes();
        if let Some(ptr) = self.write_to_scratch(bytes) {
            (ptr, i32::try_from(bytes.len()).unwrap_or(0))
        } else {
            (0, 0)
        }
    }

    pub(super) fn dispatch_animation_event(
        &mut self,
        event_name: &str,
        event_id: u32,
        float_val: f32,
        int_val: i32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let Some(func) = self.exports.on_animation_event else {
            return Ok(());
        };
        let (ptr, len) = self.write_name_to_scratch_or_empty(event_name);
        self.run_resumable(
            func,
            (self.entity_bits, event_id, ptr, len, float_val, int_val),
            ctx,
            EXPORT_ON_ANIMATION_EVENT,
        )
    }

    pub(super) fn dispatch_animation_event_window(
        &mut self,
        event_name: &str,
        event_id: u32,
        phase: EventPhase,
        float_val: f32,
        int_val: i32,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let Some(func) = self.exports.on_animation_event_window else {
            return Ok(());
        };
        let phase_u32 = match phase {
            EventPhase::Point => 0u32,
            EventPhase::WindowStart => 0u32,
            EventPhase::WindowTick => 1u32,
            EventPhase::WindowEnd => 2u32,
        };
        let (ptr, len) = self.write_name_to_scratch_or_empty(event_name);
        self.run_resumable(
            func,
            (
                self.entity_bits,
                event_id,
                phase_u32,
                ptr,
                len,
                float_val,
                int_val,
            ),
            ctx,
            EXPORT_ON_ANIMATION_EVENT_WINDOW,
        )
    }

    pub(super) fn dispatch_animator_state_change(
        &mut self,
        layer_id: u32,
        state_name: &str,
        state_id: u32,
        entering: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let (func_opt, export_name) = if entering {
            (self.exports.on_state_enter, EXPORT_ON_STATE_ENTER)
        } else {
            (self.exports.on_state_exit, EXPORT_ON_STATE_EXIT)
        };
        let Some(func) = func_opt else {
            return Ok(());
        };
        let (ptr, len) = self.write_name_to_scratch_or_empty(state_name);
        self.run_resumable(
            func,
            (self.entity_bits, layer_id, state_id, ptr, len),
            ctx,
            export_name,
        )
    }
}