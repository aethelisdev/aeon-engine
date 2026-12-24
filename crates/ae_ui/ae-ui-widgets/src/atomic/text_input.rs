// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Atomic [`UiTextInput`] widget contract (`semantics()`, reflection, cascade styling) and full
//! ECS bridge connecting `UiTextInput` to [`UiTextEditState`], IME composition, selection,
//! [`UiClipboard`], `is_password` masking, and `.aeuiaction` triggers.

use crate::registry_builtin::BuiltinWidget;
use ae_ecs::{Entity, World};
use ae_plugin_api::{EntityGuid, Parent, UiCanvasGroup, UiDirtyFlags, UiElement, UiTextInput};
use ae_ui_core::contract::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use ae_ui_core::contract::style_resolved::UiResolvedWidgetStyle;
use ae_ui_core::contract::trait_def::UiWidgetAdapter;
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};
use ae_ui_core::text_edit::{UiTextEditOutcome, UiTextEditState, UiTextInputCommand};
pub use ae_ui_core::text_edit::{format_text_input_display, text_edit_config_from_input};
use ae_ui_core::traits::{UiClipboard, UiFeedbackQueue};
use ae_ui_flow::action_graph::{UiActionEvent, UiActionTrigger};

const LAYOUT_AND_PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const MAX_ANCESTOR_HOPS: usize = 64;

const TEXT_INPUT_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("text", UiPropertyKind::Text)
        .with_category("Content")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("placeholder", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("is_focused", UiPropertyKind::Bool).with_category("State"),
    UiPropertyDescriptor::new("is_password", UiPropertyKind::Bool).with_category("Behavior"),
    UiPropertyDescriptor::new("multiline", UiPropertyKind::Bool)
        .with_category("Behavior")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("word_wrap", UiPropertyKind::Bool)
        .with_category("Behavior")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("read_only", UiPropertyKind::Bool).with_category("Behavior"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
    UiPropertyDescriptor::new("font_size", UiPropertyKind::Float)
        .with_category("Typography")
        .with_range(1.0, 256.0)
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("text_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("background_color", UiPropertyKind::Color)
        .with_category("Appearance"),
    UiPropertyDescriptor::new("border_color", UiPropertyKind::Color).with_category("Appearance"),
];

const TEXT_INPUT_ACCESSORS: &[UiPropertyAccessor<UiTextInput>] = &[
    UiPropertyAccessor {
        name: "text",
        getter: |w| UiPropertyValue::Text(w.text.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                let limited = match w.max_length {
                    Some(max_chars) => s.chars().take(max_chars).collect(),
                    None => s.clone(),
                };
                w.text = limited;
            }
        },
    },
    UiPropertyAccessor {
        name: "placeholder",
        getter: |w| UiPropertyValue::Text(w.placeholder.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.placeholder = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "is_focused",
        getter: |w| UiPropertyValue::Bool(w.is_focused),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_focused = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "is_password",
        getter: |w| UiPropertyValue::Bool(w.is_password),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_password = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "multiline",
        getter: |w| UiPropertyValue::Bool(w.multiline),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.multiline = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "word_wrap",
        getter: |w| UiPropertyValue::Bool(w.word_wrap),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.word_wrap = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "read_only",
        getter: |w| UiPropertyValue::Bool(w.read_only),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.read_only = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "is_enabled",
        getter: |w| UiPropertyValue::Bool(w.is_enabled),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_enabled = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "font_size",
        getter: |w| UiPropertyValue::Float(w.font_size),
        setter: |w, val| {
            if let UiPropertyValue::Float(v) = val {
                w.font_size = *v;
            }
        },
    },
    UiPropertyAccessor {
        name: "text_color",
        getter: |w| UiPropertyValue::Color(w.text_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.text_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "background_color",
        getter: |w| UiPropertyValue::Color(w.background_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.background_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "border_color",
        getter: |w| UiPropertyValue::Color(w.border_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.border_color = *c;
            }
        },
    },
];

impl UiWidgetAdapter<UiTextInput> for BuiltinWidget<UiTextInput> {
    fn static_type_name() -> &'static str {
        "UiTextInput"
    }

    fn semantics(widget: &UiTextInput, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        let protected_value = if widget.is_password {
            widget
                .password_mask_char
                .to_string()
                .repeat(widget.text.chars().count())
        } else {
            widget.text.clone()
        };
        UiSemantics::new(UiSemanticRole::TextInput)
            .with_label(&widget.placeholder)
            .with_value(protected_value)
            .with_disabled(!widget.is_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiTextInput, resolved: &UiResolvedWidgetStyle) {
        if let Some(fg) = resolved.foreground_color {
            widget.text_color = fg;
        }
        if let Some(bg) = resolved.background_color {
            widget.background_color = bg;
        }
        if let Some(border) = resolved.border_color {
            widget.border_color = border;
        }
        if let Some(fs) = resolved.font_size {
            widget.font_size = fs;
        }
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TEXT_INPUT_PROPS
    }

    fn get_prop(widget: &UiTextInput, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(Self::static_type_name(), widget, TEXT_INPUT_ACCESSORS, name)
    }

    fn set_prop(
        widget: &mut UiTextInput,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            TEXT_INPUT_PROPS,
            TEXT_INPUT_ACCESSORS,
            name,
            value,
        )
    }
}

/// Context passed to [`dispatch_text_input_command`] bundling ECS world, clipboard, and queues.
pub struct TextInputDispatchContext<'a> {
    /// Mutable UI ECS world owning `UiTextInput` and optional `UiTextEditState`.
    pub world: &'a mut World,
    /// Platform-injected clipboard backend (`arboard` on desktop, `MemoryClipboard` in tests).
    pub clipboard: &'a mut dyn UiClipboard,
    /// Optional dirty tracker invalidated when buffer or visual preedit mutates.
    pub dirty_tracker: Option<&'a mut UiDirtyTracker>,
    /// Queue collecting emitted `.aeuiaction` `ValueChanged` and `Submit` triggers.
    pub action_events: &'a mut Vec<UiActionEvent>,
    /// Audio/haptic queue collecting feedback events.
    pub feedback_queue: &'a mut UiFeedbackQueue,
    /// Initiating local player slot index.
    pub player_index: u8,
}

/// Executes [`UiTextInputCommand`] against `entity`'s [`UiTextInput`] + [`UiTextEditState`],
/// syncing text, caret/IME state, clipboard operations, dirty flags, and action events.
pub fn dispatch_text_input_command(
    entity: Entity,
    cmd: UiTextInputCommand,
    ctx: &mut TextInputDispatchContext<'_>,
) -> UiTextEditOutcome {
    if !can_edit_entity(ctx.world, entity) {
        return UiTextEditOutcome::default();
    }

    let Ok((cfg, live_text, needs_relayout)) = ctx.world.inspect::<UiTextInput, _>(entity, |i| {
        (
            text_edit_config_from_input(i),
            i.text.clone(),
            i.word_wrap || i.multiline,
        )
    }) else {
        return UiTextEditOutcome::default();
    };

    if !ctx.world.has::<UiTextEditState>(entity) {
        let _ = ctx
            .world
            .insert_one(entity, UiTextEditState::with_text(live_text));
    } else if let Ok(state) = ctx.world.get_mut::<UiTextEditState>(entity)
        && state.text != live_text
    {
        *state = UiTextEditState::with_text(live_text);
    }

    let (outcome, updated_text) = {
        let Ok(state) = ctx.world.get_mut::<UiTextEditState>(entity) else {
            return UiTextEditOutcome::default();
        };
        let out = state.step(cmd, &cfg, ctx.clipboard, ctx.feedback_queue);
        (out, state.text.clone())
    };

    if outcome.changed
        && let Ok(input) = ctx.world.get_mut::<UiTextInput>(entity)
    {
        input.text = updated_text;
    }

    if let Some(tracker) = ctx.dirty_tracker.as_deref_mut() {
        let flags = if outcome.changed && needs_relayout {
            LAYOUT_AND_PAINT_FLAGS
        } else {
            PAINT_FLAGS
        };
        let reason = if outcome.changed {
            DirtyReason::TextChanged
        } else {
            DirtyReason::StyleChanged
        };
        let _ = tracker.mark_dirty(ctx.world, entity, flags, reason);
    }

    let guid = ctx.world.get_copied::<EntityGuid>(entity).ok();
    if outcome.changed {
        ctx.action_events.push(UiActionEvent {
            source_guid: guid,
            trigger: UiActionTrigger::ValueChanged {
                widget_type: BuiltinWidget::<UiTextInput>::static_type_name().to_string(),
                property: "text".to_string(),
            },
            player_index: ctx.player_index,
        });
    }
    if outcome.submitted {
        ctx.action_events.push(UiActionEvent {
            source_guid: guid,
            trigger: UiActionTrigger::Submit,
            player_index: ctx.player_index,
        });
    }

    outcome
}

fn can_edit_entity(world: &World, entity: Entity) -> bool {
    let Ok(elem) = world.get_copied::<UiElement>(entity) else {
        return false;
    };
    if !elem.visible {
        return false;
    }
    if let Ok(enabled) = world.inspect::<UiTextInput, _>(entity, |i| i.is_enabled)
        && !enabled
    {
        return false;
    } else if !world.has::<UiTextInput>(entity) {
        return false;
    }

    let mut cursor = Some(entity);
    let mut hops = 0usize;
    while let Some(curr) = cursor {
        if let Ok(group) = world.get_copied::<UiCanvasGroup>(curr) {
            if !group.interactable {
                return false;
            }
            if group.ignore_parent_groups {
                break;
            }
        }
        hops += 1;
        if hops >= MAX_ANCESTOR_HOPS {
            break;
        }
        cursor = world.get_copied::<Parent>(curr).ok().map(|p| p.0);
    }
    true
}
