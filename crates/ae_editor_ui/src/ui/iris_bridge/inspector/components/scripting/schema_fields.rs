// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Script Attachment Schema & Property Override Renderers
//!
//! Renders ungrouped and collapsible `@group` reflected [`ScriptPropertyDescriptor`] editors
//! via stateless value-bound [`UiScope`] controls inside [`UiScope::on_any_change`], triggering
//! Edit-time `on_validate` declaratively with zero trailing `.clicked()`/`.changed()` checks.

use super::entity_picker::draw_entity_guid_selector;
use crate::ui::scripting_types::ScriptInspectorAction;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{EntityGuid, ScriptAttachment, ScriptPropertyValue};
use ae_scripting::{ScriptPropertyDescriptor, ScriptPropertyKind};
use irisui::prelude::*;
use irisui::widgets::declarative::{PropertySliderOptions, hash_label_with_seed};
use irisui::workbench::ActionBus;
use std::collections::BTreeMap;

/// Shared rendering context passed cleanly into attachment schema editors.
pub(super) struct SchemaEditContext<'a> {
    pub world: &'a ae_ecs::World,
    pub entity: ae_ecs::Entity,
    pub attachment_id: u64,
    pub is_editing: bool,
    pub action_bus: Option<&'a mut ActionBus<EngineUiAction>>,
}

/// Renders reflected property overrides (ungrouped + `@group` sections) and triggers
/// Edit-time `on_validate` whenever any override inside the block changes.
pub(super) fn draw_attachment_property_schema(
    scope: &mut UiScope<'_>,
    ctx: &mut SchemaEditContext<'_>,
    attachment: &mut ScriptAttachment,
    descriptors: &[ScriptPropertyDescriptor],
) {
    if descriptors.is_empty() {
        return;
    }

    scope.on_any_change_with(
        ctx,
        |s, ui_ctx| {
            descriptors
                .iter()
                .filter(|d| d.group.as_deref().unwrap_or("").is_empty())
                .for_each(|desc| render_schema_row(s, ui_ctx, &mut attachment.overrides, desc));

            descriptors.iter().enumerate().for_each(|(idx, desc)| {
                render_group_at_first_seen(
                    s,
                    ui_ctx,
                    &mut attachment.overrides,
                    descriptors,
                    idx,
                    desc,
                );
            });
        },
        |ui_ctx| emit_validate_if_editing(ui_ctx),
    );
}

fn render_group_at_first_seen(
    scope: &mut UiScope<'_>,
    ctx: &mut SchemaEditContext<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    descriptors: &[ScriptPropertyDescriptor],
    idx: usize,
    desc: &ScriptPropertyDescriptor,
) {
    desc.group
        .as_deref()
        .filter(|g| !g.is_empty())
        .filter(|g| {
            !descriptors[..idx]
                .iter()
                .any(|p| p.group.as_deref() == Some(*g))
        })
        .into_iter()
        .for_each(|group_name| {
            scope.collapsing_section(
                hash_label_with_seed(ctx.attachment_id, group_name),
                None,
                group_name,
                true,
                |grp_scope| {
                    descriptors
                        .iter()
                        .filter(|item| item.group.as_deref() == Some(group_name))
                        .for_each(|item| render_schema_row(grp_scope, ctx, overrides, item));
                },
            );
        });
}

fn render_schema_row(
    scope: &mut UiScope<'_>,
    ctx: &mut SchemaEditContext<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    scope.with_id(&desc.name, |prop_scope| {
        draw_typed_override_widget(prop_scope, ctx, overrides, desc);
    });
}

fn emit_validate_if_editing(ctx: &mut SchemaEditContext<'_>) {
    if !ctx.is_editing {
        return;
    }
    ActionBus::emit_opt(
        &mut ctx.action_bus,
        EngineUiAction::ScriptInspector(ScriptInspectorAction::ValidateAttachment {
            entity: ctx.entity,
            attachment_id: ctx.attachment_id,
        }),
    );
}

fn current_or_default<'a>(
    overrides: &'a BTreeMap<String, ScriptPropertyValue>,
    desc: &'a ScriptPropertyDescriptor,
) -> &'a ScriptPropertyValue {
    overrides
        .get(&desc.name)
        .filter(|v| v.same_variant_kind(&desc.default_value))
        .unwrap_or(&desc.default_value)
}

fn draw_typed_override_widget(
    scope: &mut UiScope<'_>,
    ctx: &mut SchemaEditContext<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    match &desc.kind {
        ScriptPropertyKind::Bool => draw_bool_override(scope, overrides, desc),
        ScriptPropertyKind::Int => draw_int_override(scope, overrides, desc),
        ScriptPropertyKind::Float => draw_float_override(scope, overrides, desc),
        ScriptPropertyKind::Vec3 => draw_vec3_override(scope, overrides, desc),
        ScriptPropertyKind::ColorRgba => draw_color_override(scope, overrides, desc),
        ScriptPropertyKind::Enum { variants } => {
            draw_enum_override(scope, overrides, desc, variants);
        }
        ScriptPropertyKind::EntityGuid => {
            draw_entity_guid_override(scope, ctx.world, overrides, desc);
        }
        ScriptPropertyKind::AssetPath => draw_asset_path_override(scope, ctx, overrides, desc),
    }
}

fn draw_bool_override(
    scope: &mut UiScope<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    scope.prop_toggle(
        &desc.name,
        matches!(
            current_or_default(overrides, desc),
            ScriptPropertyValue::Bool(true)
        ),
        || {
            overrides.insert(
                desc.name.clone(),
                ScriptPropertyValue::Bool(!matches!(
                    current_or_default(overrides, desc),
                    ScriptPropertyValue::Bool(true)
                )),
            );
        },
    );
}

fn draw_int_override(
    scope: &mut UiScope<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    scope.prop_i64_val(
        &desc.name,
        match current_or_default(overrides, desc) {
            ScriptPropertyValue::Int(v) => *v,
            _ => 0,
        },
        match desc.range {
            Some([min, max]) => (min.round() as i64)..=(max.round() as i64),
            None => -10_000_000..=10_000_000,
        },
        |next| {
            overrides.insert(desc.name.clone(), ScriptPropertyValue::Int(next));
        },
    );
}

fn draw_float_override(
    scope: &mut UiScope<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    match (
        current_or_default(overrides, desc),
        desc.range,
        desc.step.unwrap_or(0.05),
    ) {
        (value, Some([a, b]), step) => scope.prop_slider_val(
            &desc.name,
            match value {
                ScriptPropertyValue::Float(v) => *v,
                _ => 0.0,
            },
            PropertySliderOptions::new(a.min(b), a.max(b), step),
            |next| {
                overrides.insert(desc.name.clone(), ScriptPropertyValue::Float(next));
            },
        ),
        (value, None, step) => scope.prop_f32_val(
            &desc.name,
            match value {
                ScriptPropertyValue::Float(v) => *v,
                _ => 0.0,
            },
            -100_000.0..=100_000.0,
            step,
            |next| {
                overrides.insert(desc.name.clone(), ScriptPropertyValue::Float(next));
            },
        ),
    }
}

fn draw_vec3_override(
    scope: &mut UiScope<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    scope.prop_vec3_val(
        &desc.name,
        match current_or_default(overrides, desc) {
            ScriptPropertyValue::Vec3(v) => *v,
            _ => [0.0; 3],
        },
        desc.step.unwrap_or(0.1),
        |next| {
            overrides.insert(desc.name.clone(), ScriptPropertyValue::Vec3(next));
        },
    );
}

fn draw_color_override(
    scope: &mut UiScope<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    scope.prop_color_rgba_val(
        &desc.name,
        match current_or_default(overrides, desc) {
            ScriptPropertyValue::ColorRgba(c) => *c,
            _ => [1.0, 1.0, 1.0, 1.0],
        },
        |next| {
            overrides.insert(desc.name.clone(), ScriptPropertyValue::ColorRgba(next));
        },
    );
}

fn draw_enum_override(
    scope: &mut UiScope<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
    variants: &[String],
) {
    scope.prop_combobox_select(
        &desc.name,
        match current_or_default(overrides, desc) {
            ScriptPropertyValue::Enum { selected } => {
                (*selected as usize).min(variants.len().saturating_sub(1))
            }
            _ => 0usize,
        },
        variants,
        |idx| {
            overrides.insert(
                desc.name.clone(),
                ScriptPropertyValue::Enum {
                    selected: u32::try_from(idx).unwrap_or(0),
                },
            );
        },
    );
}

fn draw_entity_guid_override(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    draw_entity_guid_selector(
        scope,
        world,
        &desc.name,
        match current_or_default(overrides, desc) {
            ScriptPropertyValue::EntityGuid(g) => *g,
            _ => EntityGuid::NIL,
        },
        |next_guid| {
            overrides.insert(
                desc.name.clone(),
                ScriptPropertyValue::EntityGuid(next_guid),
            );
        },
    );
}

fn draw_asset_path_override(
    scope: &mut UiScope<'_>,
    ctx: &mut SchemaEditContext<'_>,
    overrides: &mut BTreeMap<String, ScriptPropertyValue>,
    desc: &ScriptPropertyDescriptor,
) {
    scope
        .asset_slot_row(
            AssetSlotConfig::untagged(
                &desc.name,
                match current_or_default(overrides, desc) {
                    ScriptPropertyValue::AssetPath(p) => p.as_str(),
                    _ => "",
                },
                "Select asset...",
            )
            .with_icon(crate::ui::iris_bridge::icons::ICON_FOLDER)
            .with_clearable(overrides.contains_key(&desc.name)),
        )
        .on_pick(|| {
            ActionBus::emit_opt(
                &mut ctx.action_bus,
                EngineUiAction::ScriptInspector(ScriptInspectorAction::PickAssetPathProperty {
                    entity: ctx.entity,
                    attachment_id: ctx.attachment_id,
                    prop_name: desc.name.clone(),
                }),
            );
        })
        .on_clear(|| {
            overrides.remove(&desc.name);
        });
}
