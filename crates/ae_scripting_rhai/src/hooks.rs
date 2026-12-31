// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Cached Rhai callback hook arity lookup table scanned once upon AST instantiation.

use rhai::AST;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct CallbackArity {
    pub has_zero: bool,
    pub has_one: bool,
    pub has_two: bool,
    pub has_three: bool,
    pub has_four: bool,
    pub has_five: bool,
}

impl CallbackArity {
    pub fn record(&mut self, arity: usize) {
        match arity {
            0 => self.has_zero = true,
            1 => self.has_one = true,
            2 => self.has_two = true,
            3 => self.has_three = true,
            4 => self.has_four = true,
            5 => self.has_five = true,
            _ => {}
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NamedHook {
    pub ae_prefixed: CallbackArity,
    pub plain: CallbackArity,
}

impl NamedHook {
    pub fn has_up_to(&self, max_arity: usize) -> bool {
        let check = |a: &CallbackArity| {
            a.has_zero || (max_arity >= 1 && a.has_one) || (max_arity >= 2 && a.has_two)
        };
        check(&self.ae_prefixed) || check(&self.plain)
    }

    pub fn has_any_arity(&self, max_arity: usize) -> bool {
        let check = |a: &CallbackArity| {
            a.has_zero
                || (max_arity >= 1 && a.has_one)
                || (max_arity >= 2 && a.has_two)
                || (max_arity >= 3 && a.has_three)
                || (max_arity >= 4 && a.has_four)
                || (max_arity >= 5 && a.has_five)
        };
        check(&self.ae_prefixed) || check(&self.plain)
    }

    pub fn pick(
        &self,
        ae_name: &'static str,
        plain_name: &'static str,
        arity: usize,
    ) -> Option<&'static str> {
        let has = |a: &CallbackArity| match arity {
            0 => a.has_zero,
            1 => a.has_one,
            2 => a.has_two,
            3 => a.has_three,
            4 => a.has_four,
            5 => a.has_five,
            _ => false,
        };
        if has(&self.ae_prefixed) {
            Some(ae_name)
        } else if has(&self.plain) {
            Some(plain_name)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct RhaiHookTable {
    pub validate: NamedHook,
    pub start: NamedHook,
    pub fixed_update: NamedHook,
    pub update: NamedHook,
    pub late_update: NamedHook,
    pub destroy: NamedHook,
    pub collision_enter: NamedHook,
    pub collision_stay: NamedHook,
    pub collision_exit: NamedHook,
    pub trigger_enter: NamedHook,
    pub trigger_stay: NamedHook,
    pub trigger_exit: NamedHook,
    pub joint_broken_2d: NamedHook,
    pub signal: NamedHook,
    pub timer: NamedHook,
    pub custom_call: NamedHook,
    pub animation_event: NamedHook,
    pub animation_event_window: NamedHook,
    pub state_enter: NamedHook,
    pub state_exit: NamedHook,
    pub ui_click: NamedHook,
    pub ui_pointer_down: NamedHook,
    pub ui_pointer_up: NamedHook,
    pub ui_value_changed: NamedHook,
    pub ui_submit: NamedHook,
    pub ui_focus: NamedHook,
    pub ui_screen_transition: NamedHook,
    pub ui_drag: NamedHook,
    pub ui_action: NamedHook,
    pub ui_list_bind: NamedHook,
    pub awake: NamedHook,
    pub scene_unloading: NamedHook,
    pub scene_unloaded: NamedHook,
    pub scene_loaded: NamedHook,
    pub active_scene_changed: NamedHook,
    pub scene_load_failed: NamedHook,
}

impl RhaiHookTable {
    pub fn scan(ast: &AST) -> Self {
        let mut table = Self::default();
        for meta in ast.iter_functions() {
            let arity = meta.params.len();
            match meta.name {
                "ae_on_validate" => table.validate.ae_prefixed.record(arity),
                "on_validate" => table.validate.plain.record(arity),
                "ae_on_start" => table.start.ae_prefixed.record(arity),
                "on_start" => table.start.plain.record(arity),
                "ae_on_fixed_update" => table.fixed_update.ae_prefixed.record(arity),
                "on_fixed_update" => table.fixed_update.plain.record(arity),
                "ae_on_update" => table.update.ae_prefixed.record(arity),
                "on_update" => table.update.plain.record(arity),
                "ae_on_late_update" => table.late_update.ae_prefixed.record(arity),
                "on_late_update" => table.late_update.plain.record(arity),
                "ae_on_destroy" => table.destroy.ae_prefixed.record(arity),
                "on_destroy" => table.destroy.plain.record(arity),
                "ae_on_collision_enter" => table.collision_enter.ae_prefixed.record(arity),
                "on_collision_enter" => table.collision_enter.plain.record(arity),
                "ae_on_collision_stay" => table.collision_stay.ae_prefixed.record(arity),
                "on_collision_stay" => table.collision_stay.plain.record(arity),
                "ae_on_collision_exit" => table.collision_exit.ae_prefixed.record(arity),
                "on_collision_exit" => table.collision_exit.plain.record(arity),
                "ae_on_trigger_enter" => table.trigger_enter.ae_prefixed.record(arity),
                "on_trigger_enter" => table.trigger_enter.plain.record(arity),
                "ae_on_trigger_stay" => table.trigger_stay.ae_prefixed.record(arity),
                "on_trigger_stay" => table.trigger_stay.plain.record(arity),
                "ae_on_trigger_exit" => table.trigger_exit.ae_prefixed.record(arity),
                "on_trigger_exit" => table.trigger_exit.plain.record(arity),
                "ae_on_joint_broken_2d" => table.joint_broken_2d.ae_prefixed.record(arity),
                "on_joint_broken_2d" => table.joint_broken_2d.plain.record(arity),
                "ae_on_signal" => table.signal.ae_prefixed.record(arity),
                "on_signal" => table.signal.plain.record(arity),
                "ae_on_timer" => table.timer.ae_prefixed.record(arity),
                "on_timer" => table.timer.plain.record(arity),
                "ae_on_custom_call" => table.custom_call.ae_prefixed.record(arity),
                "on_custom_call" => table.custom_call.plain.record(arity),
                "ae_on_animation_event" => table.animation_event.ae_prefixed.record(arity),
                "on_animation_event" => table.animation_event.plain.record(arity),
                "ae_on_animation_event_window" => {
                    table.animation_event_window.ae_prefixed.record(arity);
                }
                "on_animation_event_window" => table.animation_event_window.plain.record(arity),
                "ae_on_state_enter" => table.state_enter.ae_prefixed.record(arity),
                "on_state_enter" => table.state_enter.plain.record(arity),
                "ae_on_state_exit" => table.state_exit.ae_prefixed.record(arity),
                "on_state_exit" => table.state_exit.plain.record(arity),
                "ae_on_ui_click" => table.ui_click.ae_prefixed.record(arity),
                "on_ui_click" => table.ui_click.plain.record(arity),
                "ae_on_ui_pointer_down" => table.ui_pointer_down.ae_prefixed.record(arity),
                "on_ui_pointer_down" => table.ui_pointer_down.plain.record(arity),
                "ae_on_ui_pointer_up" => table.ui_pointer_up.ae_prefixed.record(arity),
                "on_ui_pointer_up" => table.ui_pointer_up.plain.record(arity),
                "ae_on_ui_value_changed" => table.ui_value_changed.ae_prefixed.record(arity),
                "on_ui_value_changed" => table.ui_value_changed.plain.record(arity),
                "ae_on_ui_submit" => table.ui_submit.ae_prefixed.record(arity),
                "on_ui_submit" => table.ui_submit.plain.record(arity),
                "ae_on_ui_focus" => table.ui_focus.ae_prefixed.record(arity),
                "on_ui_focus" => table.ui_focus.plain.record(arity),
                "ae_on_ui_screen_transition" => {
                    table.ui_screen_transition.ae_prefixed.record(arity)
                }
                "on_ui_screen_transition" => table.ui_screen_transition.plain.record(arity),
                "ae_on_ui_drag" => table.ui_drag.ae_prefixed.record(arity),
                "on_ui_drag" => table.ui_drag.plain.record(arity),
                "ae_on_ui_action" => table.ui_action.ae_prefixed.record(arity),
                "on_ui_action" => table.ui_action.plain.record(arity),
                "ae_on_ui_list_bind" => table.ui_list_bind.ae_prefixed.record(arity),
                "on_ui_list_bind" => table.ui_list_bind.plain.record(arity),
                "ae_on_awake" => table.awake.ae_prefixed.record(arity),
                "on_awake" => table.awake.plain.record(arity),
                "ae_on_scene_unloading" => table.scene_unloading.ae_prefixed.record(arity),
                "on_scene_unloading" => table.scene_unloading.plain.record(arity),
                "ae_on_scene_unloaded" => table.scene_unloaded.ae_prefixed.record(arity),
                "on_scene_unloaded" => table.scene_unloaded.plain.record(arity),
                "ae_on_scene_loaded" => table.scene_loaded.ae_prefixed.record(arity),
                "on_scene_loaded" => table.scene_loaded.plain.record(arity),
                "ae_on_active_scene_changed" => {
                    table.active_scene_changed.ae_prefixed.record(arity);
                }
                "on_active_scene_changed" => table.active_scene_changed.plain.record(arity),
                "ae_on_scene_load_failed" => table.scene_load_failed.ae_prefixed.record(arity),
                "on_scene_load_failed" => table.scene_load_failed.plain.record(arity),
                _ => {}
            }
        }
        table
    }

    pub fn wants_collision_phase(&self, phase: ae_scripting::ContactPhase) -> bool {
        let h = match phase {
            ae_scripting::ContactPhase::Enter => &self.collision_enter,
            ae_scripting::ContactPhase::Stay => &self.collision_stay,
            ae_scripting::ContactPhase::Exit => &self.collision_exit,
        };
        h.has_any_arity(4)
    }

    pub fn wants_trigger_phase(&self, phase: ae_scripting::ContactPhase) -> bool {
        let h = match phase {
            ae_scripting::ContactPhase::Enter => &self.trigger_enter,
            ae_scripting::ContactPhase::Stay => &self.trigger_stay,
            ae_scripting::ContactPhase::Exit => &self.trigger_exit,
        };
        h.has_up_to(2)
    }

    pub fn wants_joint_broken_2d(&self) -> bool {
        let check = |a: &CallbackArity| a.has_one || a.has_two || a.has_four || a.has_five;
        check(&self.joint_broken_2d.ae_prefixed) || check(&self.joint_broken_2d.plain)
    }
}
