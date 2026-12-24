// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! [`UiWidget`] implementations and hierarchy group resolution for [`UiToggleGroup`] and
//! [`UiRadioOption`].

use crate::registry_builtin::BuiltinWidget;
use ae_ecs::{Entity, World};
use ae_plugin_api::{EntityGuid, Parent, UiDirtyFlags, UiRadioOption, UiToggleGroup};
use ae_ui_core::contract::semantics::{UiSemanticRole, UiSemantics, UiWidgetContext};
use ae_ui_core::contract::style_resolved::UiResolvedWidgetStyle;
use ae_ui_core::contract::trait_def::UiWidgetAdapter;
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind, UiPropertyValue,
    UiReflectionError, get_prop_from_table, set_prop_in_table,
};

const LAYOUT_AND_PAINT_FLAGS: UiDirtyFlags = UiDirtyFlags {
    layout_dirty: true,
    paint_dirty: true,
    ..UiDirtyFlags::clean()
};
const MAX_ANCESTOR_HOPS: usize = 64;

const TOGGLE_GROUP_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("label", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("allow_switch_off", UiPropertyKind::Bool).with_category("Behavior"),
    UiPropertyDescriptor::new("multi_select", UiPropertyKind::Bool).with_category("Behavior"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
];

const TOGGLE_GROUP_ACCESSORS: &[UiPropertyAccessor<UiToggleGroup>] = &[
    UiPropertyAccessor {
        name: "label",
        getter: |w| UiPropertyValue::Text(w.label.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.label = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "allow_switch_off",
        getter: |w| UiPropertyValue::Bool(w.allow_switch_off),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.allow_switch_off = *b;
            }
        },
    },
    UiPropertyAccessor {
        name: "multi_select",
        getter: |w| UiPropertyValue::Bool(w.multi_select),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.multi_select = *b;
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
];

impl UiWidgetAdapter<UiToggleGroup> for BuiltinWidget<UiToggleGroup> {
    fn static_type_name() -> &'static str {
        "UiToggleGroup"
    }

    fn semantics(widget: &UiToggleGroup, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        UiSemantics::new(UiSemanticRole::Group)
            .with_label(&widget.label)
            .with_disabled(!widget.is_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiToggleGroup, resolved: &UiResolvedWidgetStyle) {
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        TOGGLE_GROUP_PROPS
    }

    fn get_prop(widget: &UiToggleGroup, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(
            Self::static_type_name(),
            widget,
            TOGGLE_GROUP_ACCESSORS,
            name,
        )
    }

    fn set_prop(
        widget: &mut UiToggleGroup,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            TOGGLE_GROUP_PROPS,
            TOGGLE_GROUP_ACCESSORS,
            name,
            value,
        )
    }
}

const RADIO_OPTION_PROPS: &[UiPropertyDescriptor] = &[
    UiPropertyDescriptor::new("value", UiPropertyKind::Text).with_category("Content"),
    UiPropertyDescriptor::new("label", UiPropertyKind::Text)
        .with_category("Content")
        .with_dirty(LAYOUT_AND_PAINT_FLAGS, DirtyReason::TextChanged),
    UiPropertyDescriptor::new("is_selected", UiPropertyKind::Bool).with_category("Value"),
    UiPropertyDescriptor::new("is_enabled", UiPropertyKind::Bool).with_category("Interaction"),
    UiPropertyDescriptor::new("normal_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("selected_color", UiPropertyKind::Color).with_category("Appearance"),
    UiPropertyDescriptor::new("check_color", UiPropertyKind::Color).with_category("Appearance"),
];

const RADIO_OPTION_ACCESSORS: &[UiPropertyAccessor<UiRadioOption>] = &[
    UiPropertyAccessor {
        name: "value",
        getter: |w| UiPropertyValue::Text(w.value.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.value = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "label",
        getter: |w| UiPropertyValue::Text(w.label.clone()),
        setter: |w, val| {
            if let UiPropertyValue::Text(s) = val {
                w.label = s.clone();
            }
        },
    },
    UiPropertyAccessor {
        name: "is_selected",
        getter: |w| UiPropertyValue::Bool(w.is_selected),
        setter: |w, val| {
            if let UiPropertyValue::Bool(b) = val {
                w.is_selected = *b;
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
        name: "normal_color",
        getter: |w| UiPropertyValue::Color(w.normal_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.normal_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "selected_color",
        getter: |w| UiPropertyValue::Color(w.selected_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.selected_color = *c;
            }
        },
    },
    UiPropertyAccessor {
        name: "check_color",
        getter: |w| UiPropertyValue::Color(w.check_color),
        setter: |w, val| {
            if let UiPropertyValue::Color(c) = val {
                w.check_color = *c;
            }
        },
    },
];

impl UiWidgetAdapter<UiRadioOption> for BuiltinWidget<UiRadioOption> {
    fn static_type_name() -> &'static str {
        "UiRadioOption"
    }

    fn semantics(widget: &UiRadioOption, ctx: &UiWidgetContext<'_>) -> UiSemantics {
        let group_info = resolve_option_group_entity(ctx.world, ctx.entity, widget.group_guid)
            .and_then(|ge| {
                ctx.world
                    .inspect::<UiToggleGroup, _>(ge, |g| {
                        (g.multi_select, g.allow_switch_off, g.is_enabled)
                    })
                    .ok()
            });

        let (role, group_enabled) = match group_info {
            Some((multi, allow_off, enabled)) => {
                let role = if !multi && !allow_off {
                    UiSemanticRole::RadioButton
                } else {
                    UiSemanticRole::ToggleSwitch
                };
                (role, enabled)
            }
            None => (UiSemanticRole::RadioButton, true),
        };

        UiSemantics::new(role)
            .with_label(&widget.label)
            .with_value(&widget.value)
            .with_checked(widget.is_selected)
            .with_disabled(!widget.is_enabled || !group_enabled || !ctx.interactable)
    }

    fn apply_style(widget: &mut UiRadioOption, resolved: &UiResolvedWidgetStyle) {
        if let Some(bg) = resolved.background_color {
            widget.normal_color = bg;
        }
        if let Some(fg) = resolved.foreground_color {
            widget.check_color = fg;
        }
        if let Some(disabled) = resolved.disabled {
            widget.is_enabled = !disabled;
        }
    }

    fn list_descriptors() -> &'static [UiPropertyDescriptor] {
        RADIO_OPTION_PROPS
    }

    fn get_prop(widget: &UiRadioOption, name: &str) -> Result<UiPropertyValue, UiReflectionError> {
        get_prop_from_table(
            Self::static_type_name(),
            widget,
            RADIO_OPTION_ACCESSORS,
            name,
        )
    }

    fn set_prop(
        widget: &mut UiRadioOption,
        name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        set_prop_in_table(
            Self::static_type_name(),
            widget,
            RADIO_OPTION_PROPS,
            RADIO_OPTION_ACCESSORS,
            name,
            value,
        )
    }
}

/// Resolves the controlling [`UiToggleGroup`] entity for an option (`explicit` GUID override or
/// nearest ancestor holding `UiToggleGroup`).
#[must_use]
pub fn resolve_option_group_entity(
    world: &World,
    option_entity: Entity,
    explicit_guid: Option<EntityGuid>,
) -> Option<Entity> {
    if let Some(target_guid) = explicit_guid {
        return world
            .query::<(Entity, &EntityGuid, &UiToggleGroup)>()
            .iter()
            .find_map(|(ent, guid, _)| (*guid == target_guid).then_some(ent));
    }

    let mut cursor = world.get_copied::<Parent>(option_entity).ok().map(|p| p.0);
    let mut hops = 0usize;
    while let Some(curr) = cursor {
        if world.has::<UiToggleGroup>(curr) {
            return Some(curr);
        }
        hops += 1;
        if hops >= MAX_ANCESTOR_HOPS {
            break;
        }
        cursor = world.get_copied::<Parent>(curr).ok().map(|p| p.0);
    }
    None
}
