// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Internal composition subtrees, thumb positioning, device-aware glyph synchronization, and
//! interactive rebind workflows for [`UiVirtualJoystick`], [`UiActionBar`], and
//! [`UiKeybindWidget`].

use crate::registry_builtin::BuiltinWidget;
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Parent, UiActionBar, UiAnchor, UiButton, UiDirtyFlags, UiElement, UiKeybindWidget,
    UiLayoutGroup, UiLayoutType, UiPanel, UiText, UiVirtualJoystick,
};
use ae_ui_core::contract::trait_def::UiWidgetAdapter;
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::input_glyphs::{
    UiInputDeviceFamily, UiInputGlyphEntry, UiInputGlyphSet, render_rich_text_with_action_prompts,
};
use ae_ui_core::rich_text::parse_rich_text;
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};
use ae_ui_reactive::style::UiStyleRef;
use serde::{Deserialize, Serialize};

const PAINT_ONLY: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const LAYOUT_AND_PAINT: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};

/// Spawned internal hierarchy for a composite [`UiVirtualJoystick`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiVirtualJoystickSubtree {
    /// Outer touch capture & visual ring (`UiPanel`, `.joystick-base`).
    pub base_panel: Entity,
    /// Movable center thumb handle (`UiPanel`, `.joystick-knob`).
    pub knob_panel: Entity,
}

/// Spawned internal hierarchy for a composite [`UiActionBar`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiActionBarSubtree {
    /// Horizontal strip container (`UiPanel`, `.action-bar-strip`).
    pub bar_panel: Entity,
    /// Individual prompt buttons per [`UiActionBarSlot`](ae_plugin_api::UiActionBarSlot)
    /// (`UiButton`, `.action-bar-slot`).
    pub slot_buttons: Vec<Entity>,
}

/// Spawned internal hierarchy for a composite [`UiKeybindWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiKeybindSubtree {
    /// Action display name label (`UiText`, `.keybind-label`).
    pub action_label: Entity,
    /// Interactive button displaying current binding or `"Press key..."` (`UiButton`, `.keybind-button`).
    pub rebind_button: Entity,
}

/// Spawns `UiVirtualJoystick` base ring + movable thumb knob with selector classes.
pub fn spawn_joystick_subtree(
    world: &mut World,
    entity: Entity,
) -> Option<UiVirtualJoystickSubtree> {
    let stick = world.get_cloned::<UiVirtualJoystick>(entity).ok()?;
    ensure_host_style(world, entity, "UiVirtualJoystick", "joystick-root");

    let diameter = stick.base_radius_px.max(16.0) * 2.0;
    let base_panel = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.5, 0.5],
            ..UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [diameter, diameter])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("joystick-base"),
    ));
    let knob_panel = world.spawn((
        Parent(base_panel),
        UiElement {
            pivot: [0.5, 0.5],
            ..UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [36.0, 36.0])
        },
        UiPanel::default(),
        UiStyleRef::new("UiPanel").with_class("joystick-knob"),
    ));

    let sub = UiVirtualJoystickSubtree {
        base_panel,
        knob_panel,
    };
    let _ = world.insert_one(entity, sub);
    let _ = sync_joystick_subtree(world, entity, None);
    Some(sub)
}

/// Positions `knob_panel` from `UiVirtualJoystick::normalized_axis * base_radius_px`.
pub fn sync_joystick_subtree(
    world: &mut World,
    entity: Entity,
    dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok(stick) = world.get_cloned::<UiVirtualJoystick>(entity) else {
        return false;
    };
    let Ok(sub) = world.get_copied::<UiVirtualJoystickSubtree>(entity) else {
        return false;
    };
    let r = stick.base_radius_px.max(0.0);
    if let Ok(el) = world.get_mut::<UiElement>(sub.knob_panel) {
        el.anchored_position = [stick.normalized_axis[0] * r, stick.normalized_axis[1] * r];
    }
    if let Some(t) = dirty {
        let _ = t.mark_dirty(
            world,
            sub.knob_panel,
            PAINT_ONLY,
            DirtyReason::TransformChanged,
        );
    }
    true
}

/// Spawns `UiActionBar` horizontal strip and prompt buttons (`.action-bar-slot`).
pub fn spawn_action_bar_subtree(
    world: &mut World,
    entity: Entity,
    device: UiInputDeviceFamily,
    glyph_set: &UiInputGlyphSet,
) -> Option<UiActionBarSubtree> {
    let bar = world.get_cloned::<UiActionBar>(entity).ok()?;
    ensure_host_style(world, entity, "UiActionBar", "action-bar-root");

    let bar_panel = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [480.0, 36.0])
        },
        UiPanel::default(),
        UiLayoutGroup {
            layout_type: UiLayoutType::Horizontal,
            spacing: 8.0,
            padding: [4.0; 4],
        },
        UiStyleRef::new("UiPanel").with_class("action-bar-strip"),
    ));

    let slot_buttons = bar
        .slots
        .iter()
        .map(|slot| {
            let mut btn = UiButton::new(&slot.label);
            btn.is_enabled = slot.is_enabled && bar.is_enabled;
            world.spawn((
                Parent(bar_panel),
                UiElement {
                    pivot: [0.0, 0.0],
                    ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [130.0, 28.0])
                },
                btn,
                UiStyleRef::new("UiButton").with_class("action-bar-slot"),
            ))
        })
        .collect();

    let sub = UiActionBarSubtree {
        bar_panel,
        slot_buttons,
    };
    let _ = world.insert_one(entity, sub.clone());
    let _ = sync_action_bar_with_glyphs(world, entity, device, glyph_set, None);
    Some(sub)
}

/// Re-resolves every slot on [`UiActionBar`] via `[action:{action_name}]` Rich Text glyph mapping
/// for `device` and updates `.action-bar-slot` button captions + cooldown enablement.
pub fn sync_action_bar_with_glyphs(
    world: &mut World,
    entity: Entity,
    device: UiInputDeviceFamily,
    glyph_set: &UiInputGlyphSet,
    mut dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let Ok(mut bar) = world.get_cloned::<UiActionBar>(entity) else {
        return false;
    };
    let mut rendered_slots = Vec::with_capacity(bar.slots.len());
    for slot in &mut bar.slots {
        let markup = format!("[action:{}] {}", slot.action_name, slot.label);
        let parsed = parse_rich_text(&markup);
        let resolved = render_rich_text_with_action_prompts(&parsed, glyph_set, device);
        slot.resolved_prompt = resolved.clone();
        let ready = slot.is_enabled && bar.is_enabled && slot.cooldown_remaining_sec <= 0.0;
        rendered_slots.push((resolved, ready));
    }
    if let Ok(dst) = world.get_mut::<UiActionBar>(entity) {
        *dst = bar;
    }

    if let Ok(sub) = world.get_cloned::<UiActionBarSubtree>(entity) {
        for (idx, (prompt_text, ready)) in rendered_slots.into_iter().enumerate() {
            if let Some(&btn_ent) = sub.slot_buttons.get(idx) {
                if let Ok(btn) = world.get_mut::<UiButton>(btn_ent) {
                    btn.text = prompt_text;
                    btn.is_enabled = ready;
                }
                if let Some(t) = dirty.as_deref_mut() {
                    let _ =
                        t.mark_dirty(world, btn_ent, LAYOUT_AND_PAINT, DirtyReason::TextChanged);
                }
            }
        }
    }
    true
}

/// Spawns `UiKeybindWidget` label + interactive capture button (`.keybind-label`, `.keybind-button`).
pub fn spawn_keybind_subtree(
    world: &mut World,
    entity: Entity,
    device: UiInputDeviceFamily,
) -> Option<UiKeybindSubtree> {
    let kb = world.get_cloned::<UiKeybindWidget>(entity).ok()?;
    ensure_host_style(world, entity, "UiKeybindWidget", "keybind-root");

    let action_label = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [140.0, 28.0])
        },
        UiText::new(&kb.display_label, 14.0),
        UiStyleRef::new("UiText").with_class("keybind-label"),
    ));
    let initial_cap = if device.is_gamepad() {
        &kb.bound_gamepad_label
    } else {
        &kb.bound_keyboard_label
    };
    let rebind_button = world.spawn((
        Parent(entity),
        UiElement {
            pivot: [0.0, 0.0],
            ..UiElement::from_anchor(UiAnchor::TopLeft, [148.0, 0.0], [120.0, 28.0])
        },
        UiButton::new(initial_cap),
        UiStyleRef::new("UiButton").with_class("keybind-button"),
    ));

    let sub = UiKeybindSubtree {
        action_label,
        rebind_button,
    };
    let _ = world.insert_one(entity, sub);
    Some(sub)
}

/// Puts [`UiKeybindWidget`] into listening mode and updates `.keybind-button` caption to `"Press key..."`.
pub fn begin_keybind_listen(
    world: &mut World,
    entity: Entity,
    dirty: Option<&mut UiDirtyTracker>,
) -> bool {
    let entered = if let Ok(kb) = world.get_mut::<UiKeybindWidget>(entity) {
        kb.begin_listening()
    } else {
        return false;
    };
    if !entered {
        return false;
    }
    if let Ok(sub) = world.get_copied::<UiKeybindSubtree>(entity) {
        if let Ok(btn) = world.get_mut::<UiButton>(sub.rebind_button) {
            btn.text = "Press key...".to_string();
        }
        if let Some(t) = dirty {
            let _ = t.mark_dirty(
                world,
                sub.rebind_button,
                LAYOUT_AND_PAINT,
                DirtyReason::TextChanged,
            );
        }
    }
    true
}

/// Borrowed input payload describing a captured keybind assignment for [`commit_keybind_capture`].
///
/// Groups target input family, glyph asset reference, and user-facing label into a cohesive
/// descriptor so interactive rebind helpers remain concise and extensible.
#[derive(Debug, Clone, Copy)]
pub struct KeybindCapture<'a> {
    /// Device family whose binding slot is being updated (`KeyboardMouse` vs gamepad).
    pub device: UiInputDeviceFamily,
    /// Glyph asset key stored inside `UiInputGlyphSet` alongside the display token.
    pub asset_key: &'a str,
    /// Captured key or button display label (e.g., `"F"`, `"RightShoulder"`).
    pub captured_label: &'a str,
}

/// Completes interactive rebinding for `UiKeybindWidget`: updates `UiKeybindWidget`, writes the
/// new glyph badge into `glyph_set` for `capture.device`, refreshes `.keybind-button`, and emits
/// `ValueChanged`.
pub fn commit_keybind_capture(
    world: &mut World,
    entity: Entity,
    capture: KeybindCapture<'_>,
    glyph_set: &mut UiInputGlyphSet,
    dirty: Option<&mut UiDirtyTracker>,
    events: &mut Vec<UiActionEvent>,
) -> bool {
    let is_gamepad = capture.device.is_gamepad();
    let (applied, action_name) = if let Ok(kb) = world.get_mut::<UiKeybindWidget>(entity) {
        let ok = kb.apply_binding(is_gamepad, capture.captured_label);
        (ok, kb.action_name.clone())
    } else {
        return false;
    };
    if !applied {
        return false;
    }

    glyph_set.bind(
        capture.device,
        action_name,
        UiInputGlyphEntry::new(capture.asset_key, format!("[{}]", capture.captured_label)),
    );

    if let Ok(sub) = world.get_copied::<UiKeybindSubtree>(entity) {
        if let Ok(btn) = world.get_mut::<UiButton>(sub.rebind_button) {
            btn.text = capture.captured_label.to_string();
        }
        if let Some(t) = dirty {
            let _ = t.mark_dirty(
                world,
                sub.rebind_button,
                LAYOUT_AND_PAINT,
                DirtyReason::TextChanged,
            );
        }
    }

    let prop = if is_gamepad {
        "bound_gamepad_label"
    } else {
        "bound_keyboard_label"
    };
    let guid = world.get_copied::<EntityGuid>(entity).ok();
    events.push(UiActionEvent::new(
        guid,
        UiActionTrigger::ValueChanged {
            widget_type: BuiltinWidget::<UiKeybindWidget>::static_type_name().to_string(),
            property: prop.to_string(),
        },
    ));
    true
}

fn ensure_host_style(world: &mut World, entity: Entity, element_type: &str, class: &str) {
    if !world.has::<UiStyleRef>(entity) {
        let _ = world.insert_one(entity, UiStyleRef::new(element_type).with_class(class));
    }
}
