// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cohesive runtime UI interaction host uniting input context routing (`UiActionRouter`),
//! hold-to-confirm timers (`HoldToConfirmTracker`), gamepad virtual cursor (`UiVirtualCursor`),
//! multi-touch gesture recognition (`MultiTouchGestureRecognizer`), drag-and-drop state
//! (`UiDragDropController`), device glyph/cursor auto-hide policy (`UiDeviceCursorPolicy` +
//! `UiInputGlyphSet`), and live IME + clipboard text editing (`UiTextEditState`).

use ae_ecs::{Entity, World};
use ae_input::{InputDeviceKind, InputManager, KeyCode};
use ae_plugin_api::{UiRect, UiText, UiTextInput};
use ae_ui::core::input_feel::UiShortcutModifiers;
use ae_ui::core::input_glyphs::{
    UiDeviceCursorPolicy, UiInputDeviceFamily, UiInputGlyphSet,
    render_rich_text_with_action_prompts,
};
use ae_ui::core::layout_solver::SolvedCanvasLayout;
use ae_ui::core::rich_text::parse_rich_text;
use ae_ui::core::text_edit::{
    UiImeEvent, UiTextEditConfig, UiTextEditOutcome, UiTextEditState, UiTextInputCommand,
};
use ae_ui::core::traits::{UiClipboard, UiFeedbackQueue};
use ae_ui::flow::{
    HoldToConfirmConfig, HoldToConfirmPhase, HoldToConfirmTracker, LocalPlayerId,
    MultiTouchGestureRecognizer, UiActionRouter, UiActionTrigger, UiDragCancelReason,
    UiDragDropController, UiDragEvent, UiDragPayload, UiDropAcceptance, UiGestureEvent,
    UiLayerStack, UiTouchPhase, UiTouchPointerSample, UiVirtualCursor,
};
use std::collections::BTreeMap;

/// Builds platform-agnostic [`UiShortcutModifiers`] from held modifier keys in [`InputManager`].
#[must_use]
pub fn shortcut_modifiers_from_input(input: &InputManager) -> UiShortcutModifiers {
    let mut mods = UiShortcutModifiers::default();
    if input.is_ctrl_pressed() {
        mods = mods.union(UiShortcutModifiers::CTRL);
    }
    if input.is_shift_pressed() {
        mods = mods.union(UiShortcutModifiers::SHIFT);
    }
    if input.is_alt_pressed() {
        mods = mods.union(UiShortcutModifiers::ALT);
    }
    if input.is_key_pressed(KeyCode::SuperLeft) || input.is_key_pressed(KeyCode::SuperRight) {
        mods = mods.union(UiShortcutModifiers::META);
    }
    mods
}

/// Converts engine [`InputDeviceKind`] into the UI glyph/cursor [`UiInputDeviceFamily`].
#[inline]
#[must_use]
pub const fn input_device_kind_to_ui_family(kind: InputDeviceKind) -> UiInputDeviceFamily {
    match kind {
        InputDeviceKind::KeyboardMouse => UiInputDeviceFamily::KeyboardMouse,
        InputDeviceKind::Xbox => UiInputDeviceFamily::Xbox,
        InputDeviceKind::PlayStation => UiInputDeviceFamily::PlayStation,
        InputDeviceKind::Switch => UiInputDeviceFamily::Switch,
        InputDeviceKind::SteamDeck => UiInputDeviceFamily::SteamDeck,
        InputDeviceKind::Touch => UiInputDeviceFamily::Touch,
    }
}

/// Persistent runtime interaction coordinator owned by [`UiRuntimeState`](super::UiRuntimeState).
pub struct UiInteractionHost {
    /// Context-layered UI input action router.
    pub action_router: UiActionRouter,
    /// Per-player hold-to-confirm progress tracker.
    pub hold_tracker: HoldToConfirmTracker,
    /// Gamepad-driven virtual pointer cursors indexed by local player (`0..4`).
    pub virtual_cursors: [UiVirtualCursor; 4],
    /// Multi-touch gesture recognizer (`Tap`, `Swipe`, `LongPress`, `Pinch`).
    pub gestures: MultiTouchGestureRecognizer,
    /// Reusable gesture events emitted by the latest touch or step call.
    pub gesture_events: Vec<UiGestureEvent>,
    /// Active drag-and-drop interaction controller.
    pub drag_drop: UiDragDropController,
    /// Reusable drag-and-drop events emitted during pointer updates and drops.
    pub drag_events: Vec<UiDragEvent>,
    /// Active hardware device family and gamepad cursor auto-hide policy.
    pub device_cursor_policy: UiDeviceCursorPolicy,
    /// Multi-layout `[action:...]` input glyph map synchronized with active device family.
    pub input_glyphs: UiInputGlyphSet,
    /// Original unexpanded `[action:...]` rich text strings keyed by entity so device switches
    /// always re-substitute prompts cleanly without losing placeholders.
    pub prompt_templates: BTreeMap<Entity, String>,
    /// Focused text editing buffer receiving live IME preedit/commit and clipboard commands.
    pub text_edit: UiTextEditState,
    /// Focused `UiTextInput` entity synchronized with [`Self::text_edit`].
    pub active_text_entity: Option<Entity>,
    /// Queue of `UiTextInput` entities that received an Enter/Submit action this frame.
    pub pending_text_submits: Vec<Entity>,
    /// Most recently initiated drag payload identifier keyed by local player index for script events.
    pub last_drag_payload_key: BTreeMap<u8, String>,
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
            virtual_cursors: std::array::from_fn(|_| UiVirtualCursor::default()),
            gestures: MultiTouchGestureRecognizer::default(),
            gesture_events: Vec::new(),
            drag_drop: UiDragDropController::new(),
            drag_events: Vec::new(),
            device_cursor_policy: UiDeviceCursorPolicy::default(),
            input_glyphs: UiInputGlyphSet::with_standard_ui_defaults(),
            prompt_templates: BTreeMap::new(),
            text_edit: UiTextEditState::with_text(String::new()),
            active_text_entity: None,
            pending_text_submits: Vec::new(),
            last_drag_payload_key: BTreeMap::new(),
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

    /// Advances active multi-touch gesture timers and hold-to-confirm tracking for `player`.
    ///
    /// Returns `true` when `player` reached [`HoldToConfirmPhase::Completed`].
    pub fn step_timers_for_player(
        &mut self,
        player: LocalPlayerId,
        dt_sec: f32,
        hold_target: Option<Entity>,
        hold_active: bool,
        hold_config: &HoldToConfirmConfig,
    ) -> bool {
        self.gestures.advance_time(dt_sec, &mut self.gesture_events);
        matches!(
            self.hold_tracker
                .step(player, hold_target, hold_active, dt_sec, hold_config),
            HoldToConfirmPhase::Completed
        )
    }

    /// Advances active multi-touch gesture timers and hold-to-confirm tracking for player `0`.
    pub fn step_timers(
        &mut self,
        dt_sec: f32,
        hold_target: Option<Entity>,
        hold_active: bool,
        hold_config: &HoldToConfirmConfig,
    ) -> bool {
        self.step_timers_for_player(
            LocalPlayerId(0),
            dt_sec,
            hold_target,
            hold_active,
            hold_config,
        )
    }

    /// Clears transient interaction pointers and prompt templates targeting entities no longer alive
    /// in `world` while preserving surviving persistent UI interaction state.
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        let mut pruned = 0usize;
        if let Some(active_text) = self.active_text_entity
            && !world.contains(active_text)
        {
            self.active_text_entity = None;
            self.text_edit = UiTextEditState::default();
            pruned += 1;
        }
        for cursor in &mut self.virtual_cursors {
            if let Some(hovered) = cursor.hovered_target
                && !world.contains(hovered)
            {
                cursor.hovered_target = None;
                pruned += 1;
            }
        }
        pruned += self.hold_tracker.prune_despawned_entities(world);
        pruned += self.drag_drop.prune_despawned_entities(world);
        self.last_drag_payload_key
            .retain(|&idx, _| self.drag_drop.has_session(LocalPlayerId(idx)));
        let before_submits = self.pending_text_submits.len();
        self.pending_text_submits.retain(|&e| world.contains(e));
        pruned += before_submits - self.pending_text_submits.len();
        let before_prompts = self.prompt_templates.len();
        self.prompt_templates.retain(|&e, _| world.contains(e));
        pruned += before_prompts - self.prompt_templates.len();
        pruned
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

    /// Synchronizes active [`InputDeviceKind`] into [`Self::device_cursor_policy`], refreshes
    /// `[action:...]` rich text prompt labels when the device switches, and returns cursor
    /// visibility.
    pub fn update_device_from_kind(&mut self, world: &mut World, kind: InputDeviceKind) -> bool {
        let visible = self.set_active_device(input_device_kind_to_ui_family(kind));
        if self.prompts_dirty {
            let _ = self.refresh_action_prompts(world);
        }
        visible
    }

    /// Re-evaluates all registered `[action:...]` [`UiText`] prompt labels against the active
    /// device family and glyph map, auto-discovering new `[action:...]` nodes in `world`.
    pub fn refresh_action_prompts(&mut self, world: &mut World) -> usize {
        let discovered: Vec<(Entity, String)> = world
            .query::<(Entity, &UiText)>()
            .iter()
            .filter(|&(ent, txt)| {
                !self.prompt_templates.contains_key(&ent) && txt.text.contains("[action:")
            })
            .map(|(ent, txt)| (ent, txt.text.clone()))
            .collect();
        for (ent, raw) in discovered {
            self.prompt_templates.insert(ent, raw);
        }
        self.prompt_templates.retain(|ent, _| world.contains(*ent));
        let device = self.device_cursor_policy.active_device;
        let mut updated = 0usize;
        for (&ent, template) in &self.prompt_templates {
            let parsed = parse_rich_text(template);
            let rendered =
                render_rich_text_with_action_prompts(&parsed, &self.input_glyphs, device);
            if world
                .mutate::<UiText, _>(ent, |txt| {
                    let changed = txt.text != rendered;
                    txt.text = rendered;
                    changed
                })
                .unwrap_or(false)
            {
                updated += 1;
            }
        }
        self.prompts_dirty = false;
        updated
    }

    /// Synchronizes focused entity transitions into [`Self::active_text_entity`] /
    /// [`Self::text_edit`] and returns typed `FocusExit`/`FocusEnter` triggers to dispatch.
    pub fn sync_focus(
        &mut self,
        world: &World,
        prev_focus: Option<Entity>,
        next_focus: Option<Entity>,
    ) -> Vec<(Entity, UiActionTrigger)> {
        if prev_focus == next_focus {
            return Vec::new();
        }
        let mut triggers = Vec::new();
        if let Some(prev) = prev_focus {
            triggers.push((prev, UiActionTrigger::FocusExit));
        }
        if let Some(next) = next_focus {
            if let Ok(input) = world.get_cloned::<UiTextInput>(next) {
                self.active_text_entity = Some(next);
                self.text_edit = UiTextEditState::with_text(input.text);
            } else {
                self.active_text_entity = None;
            }
            triggers.push((next, UiActionTrigger::FocusEnter));
        } else {
            self.active_text_entity = None;
        }
        triggers
    }

    /// Advances the gamepad-driven [`UiVirtualCursor`] for `player` with optional hover magnetism.
    pub fn step_virtual_cursor_for_player(
        &mut self,
        player: LocalPlayerId,
        stick_xy: [f32; 2],
        dt_sec: f32,
        viewport: UiRect,
        hover_ctx: Option<(&World, &SolvedCanvasLayout, &UiLayerStack)>,
    ) -> [f32; 2] {
        let idx = usize::from(player.0.min(3));
        self.virtual_cursors[idx].step(
            stick_xy,
            dt_sec,
            viewport,
            hover_ctx.map(|(w, l, s)| (w, l, s, player)),
        )
    }

    /// Advances the gamepad-driven [`UiVirtualCursor`] for `player` (defaults to `0`).
    pub fn step_virtual_cursor(
        &mut self,
        stick_xy: [f32; 2],
        dt_sec: f32,
        viewport: UiRect,
        hover_ctx: Option<(&World, &SolvedCanvasLayout, &UiLayerStack, LocalPlayerId)>,
    ) -> [f32; 2] {
        let (player, ctx) = match hover_ctx {
            Some((w, l, s, p)) => (p, Some((w, l, s))),
            None => (LocalPlayerId(0), None),
        };
        self.step_virtual_cursor_for_player(player, stick_xy, dt_sec, viewport, ctx)
    }

    /// Drains buffered gesture events into typed action triggers (`Tap` -> `Click`,
    /// `LongPress` -> `HoldCompleted`) without freeing vector capacity.
    pub fn drain_gesture_triggers(&mut self) -> Vec<UiActionTrigger> {
        let mut out = Vec::new();
        for ev in self.gesture_events.drain(..) {
            match ev {
                UiGestureEvent::Tap { .. } => out.push(UiActionTrigger::Click),
                UiGestureEvent::LongPress { .. } => out.push(UiActionTrigger::HoldCompleted),
                UiGestureEvent::Swipe { direction, .. } => {
                    let dir_name = match direction {
                        ae_ui::flow::UiNavDirection::Up => "swipe_up",
                        ae_ui::flow::UiNavDirection::Down => "swipe_down",
                        ae_ui::flow::UiNavDirection::Left => "swipe_left",
                        ae_ui::flow::UiNavDirection::Right => "swipe_right",
                    };
                    out.push(UiActionTrigger::Custom {
                        name: dir_name.to_owned(),
                    });
                }
                UiGestureEvent::PinchStart { .. } => out.push(UiActionTrigger::Custom {
                    name: "pinch_start".to_owned(),
                }),
                UiGestureEvent::PinchUpdate { .. } => out.push(UiActionTrigger::Custom {
                    name: "pinch_update".to_owned(),
                }),
                UiGestureEvent::PinchEnd { .. } => out.push(UiActionTrigger::Custom {
                    name: "pinch_end".to_owned(),
                }),
            }
        }
        out
    }

    /// Arms a pointer drag-and-drop session when `payload` originates from `player`.
    pub fn begin_drag_press(
        &mut self,
        player: LocalPlayerId,
        payload: UiDragPayload,
        pos: [f32; 2],
    ) {
        let key = if !payload.tag.is_empty() {
            payload.tag.clone()
        } else if !payload.label.is_empty() {
            payload.label.clone()
        } else {
            format!("entity_{}", payload.source_entity.to_bits().get())
        };
        self.last_drag_payload_key.insert(player.0, key);
        self.drag_drop.begin_press(player, payload, pos, None);
    }

    /// Advances an armed/active drag-and-drop session against `UiDropAcceptance` components.
    pub fn update_drag_pointer(
        &mut self,
        world: &World,
        player: LocalPlayerId,
        pos: [f32; 2],
        hovered_target: Option<Entity>,
        feedback: &mut UiFeedbackQueue,
    ) {
        self.drag_drop.update_pointer(
            player,
            pos,
            hovered_target,
            |target, payload| {
                world
                    .inspect::<UiDropAcceptance, _>(target, |acc| acc.accepts(target, payload))
                    .unwrap_or(false)
            },
            &mut self.drag_events,
            feedback,
        );
    }

    /// Releases an active drag session, returning `(drop_target, payload)` when accepted.
    pub fn release_drag_pointer(
        &mut self,
        world: &World,
        player: LocalPlayerId,
        feedback: &mut UiFeedbackQueue,
    ) -> Option<(Entity, UiDragPayload)> {
        self.drag_drop.release_pointer(
            player,
            |target, payload| {
                world
                    .inspect::<UiDropAcceptance, _>(target, |acc| acc.accepts(target, payload))
                    .unwrap_or(false)
            },
            &mut self.drag_events,
            feedback,
        )
    }

    /// Cancels an active drag session explicitly (e.g., `Escape` or focus loss).
    pub fn cancel_drag(
        &mut self,
        player: LocalPlayerId,
        reason: UiDragCancelReason,
        feedback: &mut UiFeedbackQueue,
    ) {
        self.drag_drop
            .cancel(player, reason, &mut self.drag_events, feedback);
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
        let effective_cmd = if matches!(cmd, UiTextInputCommand::Submit) && cfg.multiline {
            UiTextInputCommand::InsertText("\n".to_owned())
        } else {
            cmd
        };
        let outcome = self
            .text_edit
            .step(effective_cmd, &cfg, clipboard, feedback);
        if outcome.changed {
            let updated = self.text_edit.text.clone();
            let _ = world.mutate::<UiTextInput, _>(ent, |input| input.text = updated);
            let mut color_events = Vec::new();
            let _ =
                ae_ui::widgets::sync_color_picker_from_child(world, ent, None, &mut color_events);
        }
        if outcome.submitted {
            self.pending_text_submits.push(ent);
        }
        outcome
    }

    /// Clears transient gestures, holds, cursors, drags, IME buffer, and prompt dirty state.
    pub fn clear(&mut self) {
        for p in 0..4_u8 {
            self.hold_tracker.reset(LocalPlayerId(p));
            self.virtual_cursors[usize::from(p)] = UiVirtualCursor::default();
        }
        self.gesture_events.clear();
        self.drag_drop = UiDragDropController::new();
        self.drag_events.clear();
        self.prompt_templates.clear();
        self.text_edit = UiTextEditState::with_text(String::new());
        self.active_text_entity = None;
        self.pending_text_submits.clear();
        self.last_drag_payload_key.clear();
        self.prompts_dirty = false;
    }
}

/// Maps a pressed physical key code and modifier flags into a [`UiTextInputCommand`] shared
/// across standalone runtime and editor Play hosts.
#[must_use]
pub fn map_key_to_text_command(
    key: ae_input::KeyCode,
    shift: bool,
    ctrl_or_cmd: bool,
) -> Option<UiTextInputCommand> {
    use ae_input::KeyCode;
    use ae_ui::core::text_edit::UiCaretMotion;
    if ctrl_or_cmd {
        return match key {
            KeyCode::KeyA => Some(UiTextInputCommand::SelectAll),
            KeyCode::KeyC => Some(UiTextInputCommand::Copy),
            KeyCode::KeyX => Some(UiTextInputCommand::Cut),
            KeyCode::KeyV => Some(UiTextInputCommand::Paste),
            _ => None,
        };
    }
    match key {
        KeyCode::Backspace => Some(UiTextInputCommand::DeleteBackward),
        KeyCode::Delete => Some(UiTextInputCommand::DeleteForward),
        KeyCode::Enter | KeyCode::NumpadEnter => Some(UiTextInputCommand::Submit),
        KeyCode::ArrowLeft => Some(UiTextInputCommand::MoveCaret {
            motion: UiCaretMotion::Left,
            extend_selection: shift,
        }),
        KeyCode::ArrowRight => Some(UiTextInputCommand::MoveCaret {
            motion: UiCaretMotion::Right,
            extend_selection: shift,
        }),
        KeyCode::Home => Some(UiTextInputCommand::MoveCaret {
            motion: UiCaretMotion::Home,
            extend_selection: shift,
        }),
        KeyCode::End => Some(UiTextInputCommand::MoveCaret {
            motion: UiCaretMotion::End,
            extend_selection: shift,
        }),
        _ => None,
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

        // Prompt re-substitution across Xbox -> PlayStation -> KeyboardMouse preserves template.
        let prompt_ent = world.spawn((UiText::new("Press [action:UiConfirm]", 16.0),));
        assert!(!host.update_device_from_kind(&mut world, InputDeviceKind::Xbox));
        assert_eq!(
            world.get_cloned::<UiText>(prompt_ent).expect("p").text,
            "Press [A]"
        );
        let _ = host.update_device_from_kind(&mut world, InputDeviceKind::PlayStation);
        assert_eq!(
            world.get_cloned::<UiText>(prompt_ent).expect("p").text,
            "Press [Cross]"
        );
        assert!(host.update_device_from_kind(&mut world, InputDeviceKind::KeyboardMouse));
        assert_eq!(
            world.get_cloned::<UiText>(prompt_ent).expect("p").text,
            "Press [Enter]"
        );

        // Focus sync loads UiTextInput buffer and emits FocusEnter / FocusExit triggers.
        let _ = world.mutate::<UiTextInput, _>(input_ent, |t| t.text = "seed".to_string());
        let enter_triggers = host.sync_focus(&world, None, Some(input_ent));
        assert_eq!(
            enter_triggers,
            vec![(input_ent, UiActionTrigger::FocusEnter)]
        );
        assert_eq!(host.text_edit.text, "seed");
        let exit_triggers = host.sync_focus(&world, Some(input_ent), None);
        assert_eq!(exit_triggers, vec![(input_ent, UiActionTrigger::FocusExit)]);
        assert!(host.active_text_entity.is_none());

        // Drag-and-drop rejects self-drop and accepts valid target drop.
        let src = world.spawn((UiDropAcceptance {
            accepted_tags: vec!["slot".to_string()],
            reject_self: true,
        },));
        let dst = world.spawn((UiDropAcceptance {
            accepted_tags: vec!["slot".to_string()],
            reject_self: true,
        },));
        let payload = UiDragPayload {
            source_entity: src,
            kind: ae_ui::flow::UiDragPayloadKind::EntityRef {
                entity_bits: src.to_bits().get(),
            },
            label: "item".to_string(),
            tag: "slot".to_string(),
        };
        host.begin_drag_press(LocalPlayerId(0), payload, [0.0, 0.0]);
        host.update_drag_pointer(&world, LocalPlayerId(0), [20.0, 0.0], Some(src), &mut fb);
        assert!(
            host.release_drag_pointer(&world, LocalPlayerId(0), &mut fb)
                .is_none()
        );
        host.begin_drag_press(
            LocalPlayerId(0),
            UiDragPayload {
                source_entity: src,
                kind: ae_ui::flow::UiDragPayloadKind::EntityRef {
                    entity_bits: src.to_bits().get(),
                },
                label: "item".to_string(),
                tag: "slot".to_string(),
            },
            [0.0, 0.0],
        );
        host.update_drag_pointer(&world, LocalPlayerId(0), [20.0, 0.0], Some(dst), &mut fb);
        assert_eq!(
            host.release_drag_pointer(&world, LocalPlayerId(0), &mut fb)
                .map(|(e, _)| e),
            Some(dst)
        );
    }

    #[test]
    fn map_key_to_text_command_covers_shortcuts_and_navigation() {
        use ae_input::KeyCode;
        use ae_ui::core::text_edit::UiCaretMotion;
        assert_eq!(
            map_key_to_text_command(KeyCode::KeyA, false, true),
            Some(UiTextInputCommand::SelectAll)
        );
        assert_eq!(
            map_key_to_text_command(KeyCode::KeyC, false, true),
            Some(UiTextInputCommand::Copy)
        );
        assert_eq!(
            map_key_to_text_command(KeyCode::KeyX, false, true),
            Some(UiTextInputCommand::Cut)
        );
        assert_eq!(
            map_key_to_text_command(KeyCode::KeyV, false, true),
            Some(UiTextInputCommand::Paste)
        );
        assert_eq!(
            map_key_to_text_command(KeyCode::Backspace, false, false),
            Some(UiTextInputCommand::DeleteBackward)
        );
        assert_eq!(
            map_key_to_text_command(KeyCode::Delete, false, false),
            Some(UiTextInputCommand::DeleteForward)
        );
        assert_eq!(
            map_key_to_text_command(KeyCode::Enter, false, false),
            Some(UiTextInputCommand::Submit)
        );
        assert_eq!(
            map_key_to_text_command(KeyCode::ArrowLeft, true, false),
            Some(UiTextInputCommand::MoveCaret {
                motion: UiCaretMotion::Left,
                extend_selection: true,
            })
        );
        assert_eq!(map_key_to_text_command(KeyCode::KeyZ, false, false), None);
    }
}
