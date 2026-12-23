// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cohesive runtime UI interaction host uniting input context routing (`UiActionRouter`),
//! hold-to-confirm timers (`HoldToConfirmTracker`), gamepad virtual cursor (`UiVirtualCursor`),
//! multi-touch gesture recognition (`MultiTouchGestureRecognizer`), drag-and-drop state
//! (`UiDragDropController`), device glyph/cursor auto-hide policy (`UiDeviceCursorPolicy` +
//! `UiInputGlyphSet`), and live IME + clipboard text editing (`UiTextEditState`).

use ae_ecs::{Entity, World};
use ae_plugin_api::UiTextInput;
use ae_ui::core::input_glyphs::{UiDeviceCursorPolicy, UiInputDeviceFamily, UiInputGlyphSet};
use ae_ui::core::text_edit::{
    UiImeEvent, UiTextEditConfig, UiTextEditOutcome, UiTextEditState, UiTextInputCommand,
};
use ae_ui::core::traits::{UiClipboard, UiFeedbackQueue};
use ae_ui::flow::{
    HoldToConfirmConfig, HoldToConfirmPhase, HoldToConfirmTracker, LocalPlayerId,
    MultiTouchGestureRecognizer, UiActionRouter, UiDragDropController, UiGestureEvent,
    UiTouchPhase, UiTouchPointerSample, UiVirtualCursor,
};

/// Persistent runtime interaction coordinator owned by [`UiRuntimeState`](super::UiRuntimeState).
pub struct UiInteractionHost {
    /// Context-layered UI input action router.
    pub action_router: UiActionRouter,
    /// Per-player hold-to-confirm progress tracker.
    pub hold_tracker: HoldToConfirmTracker,
    /// Gamepad-driven virtual pointer cursor.
    pub virtual_cursor: UiVirtualCursor,
    /// Multi-touch gesture recognizer (`Tap`, `Swipe`, `LongPress`, `Pinch`).
    pub gestures: MultiTouchGestureRecognizer,
    /// Reusable gesture events emitted by the latest touch or step call.
    pub gesture_events: Vec<UiGestureEvent>,
    /// Active drag-and-drop interaction controller.
    pub drag_drop: UiDragDropController,
    /// Active hardware device family and gamepad cursor auto-hide policy.
    pub device_cursor_policy: UiDeviceCursorPolicy,
    /// Multi-layout `[action:...]` input glyph map synchronized with active device family.
    pub input_glyphs: UiInputGlyphSet,
    /// Focused text editing buffer receiving live IME preedit/commit and clipboard commands.
    pub text_edit: UiTextEditState,
    /// Currently focused `UiTextInput` entity synchronized with [`Self::text_edit`].
    pub active_text_entity: Option<Entity>,
    /// Whether `[action:...]` rich text prompts need refresh after a device family switch.
    pub prompts_dirty: bool,
}

impl Default for UiInteractionHost {
    fn default() -> Self {
        Self::new()
    }
}

impl UiInteractionHost {
    /// Initializes default single-player interaction hosts and input glyph sets.
    #[must_use]
    pub fn new() -> Self {
        Self {
            action_router: UiActionRouter::new(),
            hold_tracker: HoldToConfirmTracker::new(),
            virtual_cursor: UiVirtualCursor::default(),
            gestures: MultiTouchGestureRecognizer::default(),
            gesture_events: Vec::new(),
            drag_drop: UiDragDropController::new(),
            device_cursor_policy: UiDeviceCursorPolicy::default(),
            input_glyphs: UiInputGlyphSet::new(),
            text_edit: UiTextEditState::with_text(String::new()),
            active_text_entity: None,
            prompts_dirty: false,
        }
    }

    /// Feeds one multi-touch sample through [`MultiTouchGestureRecognizer`] without allocating
    /// once [`Self::gesture_events`] capacity is warm.
    pub fn process_touch(&mut self, phase: UiTouchPhase, pointer_id: u64, pos: [f32; 2]) {
        self.gestures.process_pointer(
            UiTouchPointerSample {
                pointer_id,
                pos,
                phase,
            },
            &mut self.gesture_events,
        );
    }

    /// Advances active multi-touch gesture timers and hold-to-confirm tracking.
    ///
    /// Returns `true` when `LocalPlayerId(0)` reached [`HoldToConfirmPhase::Completed`].
    pub fn step_timers(
        &mut self,
        dt_sec: f32,
        hold_target: Option<Entity>,
        hold_active: bool,
        hold_config: &HoldToConfirmConfig,
    ) -> bool {
        self.gestures.advance_time(dt_sec, &mut self.gesture_events);
        matches!(
            self.hold_tracker.step(
                LocalPlayerId(0),
                hold_target,
                hold_active,
                dt_sec,
                hold_config,
            ),
            HoldToConfirmPhase::Completed
        )
    }

    /// Updates active input hardware family, marks `[action:...]` prompts dirty on transition,
    /// and returns whether pointer cursor should remain visible.
    pub fn set_active_device(&mut self, device: UiInputDeviceFamily) -> bool {
        if self.device_cursor_policy.set_active_device(device) {
            self.prompts_dirty = true;
        }
        self.device_cursor_policy.cursor_visible()
    }

    /// Returns whether the OS pointer cursor should be visible under the active device policy.
    #[must_use]
    pub const fn cursor_visible(&self) -> bool {
        self.device_cursor_policy.cursor_visible()
    }

    /// Drains queued [`UiImeEvent`]s into the active focused [`UiTextInput`] buffer via
    /// [`UiTextEditState::step`], synchronizing committed text back onto `world`.
    pub fn drain_ime_events(
        &mut self,
        world: &mut World,
        ime_events: &mut Vec<UiImeEvent>,
        clipboard: &mut dyn UiClipboard,
        feedback: &mut UiFeedbackQueue,
    ) -> usize {
        if ime_events.is_empty() {
            return 0;
        }
        let mut applied = 0usize;
        for ev in ime_events.drain(..) {
            let _ =
                self.dispatch_text_command(world, UiTextInputCommand::Ime(ev), clipboard, feedback);
            applied += 1;
        }
        applied
    }

    /// Executes one text editing / clipboard (`Copy`, `Cut`, `Paste`) / IME command against
    /// [`Self::active_text_entity`] using the injected host [`UiClipboard`].
    pub fn dispatch_text_command(
        &mut self,
        world: &mut World,
        cmd: UiTextInputCommand,
        clipboard: &mut dyn UiClipboard,
        feedback: &mut UiFeedbackQueue,
    ) -> UiTextEditOutcome {
        let Some(ent) = self.active_text_entity else {
            return UiTextEditOutcome::default();
        };
        let Ok(cfg) =
            world.inspect::<UiTextInput, UiTextEditConfig>(ent, |input| UiTextEditConfig {
                is_password: input.is_password,
                max_length: input.max_length,
                multiline: input.multiline,
                ..UiTextEditConfig::default()
            })
        else {
            return UiTextEditOutcome::default();
        };
        let outcome = self.text_edit.step(cmd, &cfg, clipboard, feedback);
        if outcome.changed {
            let updated = self.text_edit.text.clone();
            let _ = world.mutate::<UiTextInput, _>(ent, |input| input.text = updated);
        }
        outcome
    }

    /// Clears transient gestures, holds, drags, IME buffer, and prompt dirty state.
    pub fn clear(&mut self) {
        self.hold_tracker.reset(LocalPlayerId(0));
        self.gesture_events.clear();
        self.drag_drop = UiDragDropController::new();
        self.text_edit = UiTextEditState::with_text(String::new());
        self.active_text_entity = None;
        self.prompts_dirty = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_platform::HostUiClipboard;

    #[test]
    fn test_interaction_host_gestures_hold_ime_clipboard_and_cursor_policy() {
        let mut world = World::new();
        let input_ent = world.spawn((UiTextInput::default(),));
        let mut host = UiInteractionHost::new();
        let mut clip = HostUiClipboard::new_headless();
        let mut fb = UiFeedbackQueue::new();

        // Gesture recognition emits Tap on short down/up contact.
        host.process_touch(UiTouchPhase::Down, 1, [20.0, 20.0]);
        host.process_touch(UiTouchPhase::Up, 1, [21.0, 20.0]);
        assert!(
            host.gesture_events
                .iter()
                .any(|e| matches!(e, UiGestureEvent::Tap { pointer_id: 1, .. }))
        );

        // Hold-to-confirm completes cleanly.
        let cfg = HoldToConfirmConfig {
            duration_sec: 0.25,
            ..HoldToConfirmConfig::default()
        };
        assert!(!host.step_timers(0.1, Some(input_ent), true, &cfg));
        assert!(host.step_timers(0.2, Some(input_ent), true, &cfg));

        // IME Commit + headless clipboard Copy/Paste round-trip onto UiTextInput.
        host.active_text_entity = Some(input_ent);
        let mut ime_q = vec![
            UiImeEvent::Preedit {
                text: "sel".to_string(),
                cursor_bytes: Some((3, 3)),
            },
            UiImeEvent::Commit("merhaba".to_string()),
        ];
        assert_eq!(
            host.drain_ime_events(&mut world, &mut ime_q, &mut clip, &mut fb),
            2
        );
        assert_eq!(
            world
                .get_cloned::<UiTextInput>(input_ent)
                .expect("txt")
                .text,
            "merhaba"
        );
        let _ = host.dispatch_text_command(
            &mut world,
            UiTextInputCommand::SelectAll,
            &mut clip,
            &mut fb,
        );
        let _ =
            host.dispatch_text_command(&mut world, UiTextInputCommand::Copy, &mut clip, &mut fb);
        let _ =
            host.dispatch_text_command(&mut world, UiTextInputCommand::Paste, &mut clip, &mut fb);
        assert_eq!(clip.get_text().as_deref(), Some("merhaba"));

        // Gamepad device switch marks prompts dirty and hides OS pointer cursor.
        assert!(!host.set_active_device(UiInputDeviceFamily::Xbox));
        assert!(host.prompts_dirty);
        assert!(!host.cursor_visible());
        assert!(host.set_active_device(UiInputDeviceFamily::KeyboardMouse));
        assert!(host.cursor_visible());

        // Negative case: NaN touch coordinates are ignored safely without panicking.
        let before = host.gesture_events.len();
        host.process_touch(UiTouchPhase::Down, 9, [f32::NAN, 0.0]);
        assert_eq!(host.gesture_events.len(), before);
    }
}
