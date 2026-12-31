// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai UI hook dispatchers routing [`UiScriptEvent`] payloads onto script callback functions
//! (`on_ui_click`, `on_ui_pointer_down`, `on_ui_pointer_up`, `on_ui_value_changed`,
//! `on_ui_submit`, `on_ui_focus`, `on_ui_screen_transition`, `on_ui_drag`, `on_ui_action`,
//! `on_ui_list_bind`).

use crate::instance::RhaiInstance;
use crate::types::EntityHandle;
use ae_scripting::{ScriptHostContext, UiScriptDragKind, UiScriptEvent, UiScriptValue};
use rhai::Dynamic;

impl RhaiInstance {
    pub(super) fn dispatch_ui_event(
        &mut self,
        event: &UiScriptEvent,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        match event {
            UiScriptEvent::Click { entity_bits } => self.dispatch_ui_click(*entity_bits, ctx),
            UiScriptEvent::PointerDown {
                entity_bits,
                button,
            } => self.dispatch_ui_pointer_edge(true, *entity_bits, *button, ctx),
            UiScriptEvent::PointerUp {
                entity_bits,
                button,
            } => self.dispatch_ui_pointer_edge(false, *entity_bits, *button, ctx),
            UiScriptEvent::ValueChanged {
                entity_bits,
                property,
                value,
                ..
            } => self.dispatch_ui_value_changed(*entity_bits, property, value, ctx),
            UiScriptEvent::Submit { entity_bits, text } => {
                self.dispatch_ui_submit(*entity_bits, text, ctx)
            }
            UiScriptEvent::FocusChanged {
                entity_bits,
                focused,
                player_index,
            } => self.dispatch_ui_focus(*entity_bits, *focused, *player_index, ctx),
            UiScriptEvent::ScreenTransition { route, entered, .. } => {
                self.dispatch_ui_screen_transition(route, *entered, ctx)
            }
            UiScriptEvent::DragEvent {
                source_bits,
                target_bits,
                kind,
                payload_key,
            } => self.dispatch_ui_drag(*source_bits, *target_bits, *kind, payload_key, ctx),
            UiScriptEvent::ActionTriggered {
                entity_bits,
                action_name,
            } => self.dispatch_ui_action(*entity_bits, action_name, ctx),
            UiScriptEvent::VirtualListBindItem {
                list_entity_bits,
                item_entity_bits,
                data_index,
                data_key,
            } => self.dispatch_ui_list_bind(
                *list_entity_bits,
                *item_entity_bits,
                *data_index,
                data_key,
                ctx,
            ),
        }
    }

    fn dispatch_ui_click(
        &mut self,
        entity_bits: u64,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().ui_click;
        if let Some(name) = hook.pick("ae_on_ui_click", "on_ui_click", 2) {
            let target = EntityHandle::new(entity_bits);
            let _ = self.call_hook(name, "UiClick", (self.entity_handle(), target), ctx)?;
        } else if let Some(name) = hook.pick("ae_on_ui_click", "on_ui_click", 1) {
            let target = EntityHandle::new(entity_bits);
            let _ = self.call_hook(name, "UiClick", (target,), ctx)?;
        }
        Ok(())
    }

    fn dispatch_ui_pointer_edge(
        &mut self,
        is_down: bool,
        entity_bits: u64,
        button: u8,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let (hook, ae_name, plain_name, label) = if is_down {
            (
                self.hooks().ui_pointer_down,
                "ae_on_ui_pointer_down",
                "on_ui_pointer_down",
                "UiPointerDown",
            )
        } else {
            (
                self.hooks().ui_pointer_up,
                "ae_on_ui_pointer_up",
                "on_ui_pointer_up",
                "UiPointerUp",
            )
        };
        let target = EntityHandle::new(entity_bits);
        if let Some(name) = hook.pick(ae_name, plain_name, 3) {
            let _ = self.call_hook(
                name,
                label,
                (self.entity_handle(), target, i64::from(button)),
                ctx,
            )?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 2) {
            let _ = self.call_hook(name, label, (self.entity_handle(), target), ctx)?;
        } else if let Some(name) = hook.pick(ae_name, plain_name, 1) {
            let _ = self.call_hook(name, label, (target,), ctx)?;
        }
        Ok(())
    }

    fn dispatch_ui_value_changed(
        &mut self,
        entity_bits: u64,
        property: &str,
        value: &UiScriptValue,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().ui_value_changed;
        if let Some(name) = hook.pick("ae_on_ui_value_changed", "on_ui_value_changed", 4) {
            let target = EntityHandle::new(entity_bits);
            let prop = property.to_owned();
            let dyn_val = ui_value_to_dynamic(value);
            let _ = self.call_hook(
                name,
                "UiValueChanged",
                (self.entity_handle(), target, prop, dyn_val),
                ctx,
            )?;
        } else if let Some(name) = hook.pick("ae_on_ui_value_changed", "on_ui_value_changed", 3) {
            let target = EntityHandle::new(entity_bits);
            let prop = property.to_owned();
            let dyn_val = ui_value_to_dynamic(value);
            let _ = self.call_hook(name, "UiValueChanged", (target, prop, dyn_val), ctx)?;
        }
        Ok(())
    }

    fn dispatch_ui_submit(
        &mut self,
        entity_bits: u64,
        text: &str,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().ui_submit;
        if let Some(name) = hook.pick("ae_on_ui_submit", "on_ui_submit", 3) {
            let target = EntityHandle::new(entity_bits);
            let txt = text.to_owned();
            let _ = self.call_hook(name, "UiSubmit", (self.entity_handle(), target, txt), ctx)?;
        } else if let Some(name) = hook.pick("ae_on_ui_submit", "on_ui_submit", 2) {
            let target = EntityHandle::new(entity_bits);
            let txt = text.to_owned();
            let _ = self.call_hook(name, "UiSubmit", (target, txt), ctx)?;
        }
        Ok(())
    }

    fn dispatch_ui_focus(
        &mut self,
        entity_bits: u64,
        focused: bool,
        player_index: u8,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().ui_focus;
        if let Some(name) = hook.pick("ae_on_ui_focus", "on_ui_focus", 4) {
            let target = EntityHandle::new(entity_bits);
            let p = i64::from(player_index);
            let _ = self.call_hook(
                name,
                "UiFocus",
                (self.entity_handle(), target, focused, p),
                ctx,
            )?;
        } else if let Some(name) = hook.pick("ae_on_ui_focus", "on_ui_focus", 2) {
            let target = EntityHandle::new(entity_bits);
            let _ = self.call_hook(name, "UiFocus", (target, focused), ctx)?;
        }
        Ok(())
    }

    fn dispatch_ui_screen_transition(
        &mut self,
        route: &str,
        entered: bool,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().ui_screen_transition;
        if let Some(name) = hook.pick("ae_on_ui_screen_transition", "on_ui_screen_transition", 3) {
            let r = route.to_owned();
            let _ = self.call_hook(
                name,
                "UiScreenTransition",
                (self.entity_handle(), r, entered),
                ctx,
            )?;
        } else if let Some(name) =
            hook.pick("ae_on_ui_screen_transition", "on_ui_screen_transition", 2)
        {
            let r = route.to_owned();
            let _ = self.call_hook(name, "UiScreenTransition", (r, entered), ctx)?;
        }
        Ok(())
    }

    fn dispatch_ui_drag(
        &mut self,
        source_bits: u64,
        target_bits: u64,
        kind: UiScriptDragKind,
        payload_key: &str,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().ui_drag;
        let kind_label = match kind {
            UiScriptDragKind::Start => "start",
            UiScriptDragKind::Over => "over",
            UiScriptDragKind::Drop => "drop",
            UiScriptDragKind::Cancel => "cancel",
        };
        if let Some(name) = hook.pick("ae_on_ui_drag", "on_ui_drag", 5) {
            let src = EntityHandle::new(source_bits);
            let dst = EntityHandle::new(target_bits);
            let kind_str = kind_label.to_owned();
            let key = payload_key.to_owned();
            let _ = self.call_hook(
                name,
                "UiDrag",
                (self.entity_handle(), src, dst, kind_str, key),
                ctx,
            )?;
        } else if let Some(name) = hook.pick("ae_on_ui_drag", "on_ui_drag", 4) {
            let src = EntityHandle::new(source_bits);
            let dst = EntityHandle::new(target_bits);
            let kind_str = kind_label.to_owned();
            let key = payload_key.to_owned();
            let _ = self.call_hook(name, "UiDrag", (src, dst, kind_str, key), ctx)?;
        }
        Ok(())
    }

    fn dispatch_ui_action(
        &mut self,
        entity_bits: u64,
        action_name: &str,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().ui_action;
        if let Some(name) = hook.pick("ae_on_ui_action", "on_ui_action", 3) {
            let target = EntityHandle::new(entity_bits);
            let act = action_name.to_owned();
            let _ = self.call_hook(name, "UiAction", (self.entity_handle(), target, act), ctx)?;
        } else if let Some(name) = hook.pick("ae_on_ui_action", "on_ui_action", 2) {
            let target = EntityHandle::new(entity_bits);
            let act = action_name.to_owned();
            let _ = self.call_hook(name, "UiAction", (target, act), ctx)?;
        }
        Ok(())
    }

    fn dispatch_ui_list_bind(
        &mut self,
        list_entity_bits: u64,
        item_entity_bits: u64,
        data_index: usize,
        data_key: &str,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        let hook = self.hooks().ui_list_bind;
        if let Some(name) = hook.pick("ae_on_ui_list_bind", "on_ui_list_bind", 5) {
            let list_ent = EntityHandle::new(list_entity_bits);
            let item_ent = EntityHandle::new(item_entity_bits);
            let idx = i64::try_from(data_index).unwrap_or(i64::MAX);
            let key = data_key.to_owned();
            let _ = self.call_hook(
                name,
                "UiListBind",
                (self.entity_handle(), list_ent, item_ent, idx, key),
                ctx,
            )?;
        } else if let Some(name) = hook.pick("ae_on_ui_list_bind", "on_ui_list_bind", 4) {
            let list_ent = EntityHandle::new(list_entity_bits);
            let item_ent = EntityHandle::new(item_entity_bits);
            let idx = i64::try_from(data_index).unwrap_or(i64::MAX);
            let key = data_key.to_owned();
            let _ = self.call_hook(name, "UiListBind", (list_ent, item_ent, idx, key), ctx)?;
        }
        Ok(())
    }
}

fn ui_value_to_dynamic(v: &UiScriptValue) -> Dynamic {
    match v {
        UiScriptValue::Bool(b) => Dynamic::from(*b),
        UiScriptValue::Int(i) => Dynamic::from(*i),
        UiScriptValue::Float(f) => Dynamic::from(f64::from(*f)),
        UiScriptValue::Vec2([x, y]) => Dynamic::from(vec![
            Dynamic::from(f64::from(*x)),
            Dynamic::from(f64::from(*y)),
        ]),
        UiScriptValue::Vec3([x, y, z]) => Dynamic::from(vec![
            Dynamic::from(f64::from(*x)),
            Dynamic::from(f64::from(*y)),
            Dynamic::from(f64::from(*z)),
        ]),
        UiScriptValue::Color([r, g, b, a]) => Dynamic::from(vec![
            Dynamic::from(f64::from(*r)),
            Dynamic::from(f64::from(*g)),
            Dynamic::from(f64::from(*b)),
            Dynamic::from(f64::from(*a)),
        ]),
        UiScriptValue::Text(s) => Dynamic::from(s.clone()),
    }
}
