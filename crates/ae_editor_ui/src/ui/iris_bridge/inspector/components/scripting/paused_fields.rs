// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Paused Live Script Snapshot Field Editors
//!
//! Renders runtime [`ScriptPropertyValue`] fields exported by frozen script instances when Play
//! mode is paused, forwarding edits cleanly via [`ScriptInspectorAction::UpdatePausedField`].

use super::entity_picker::draw_entity_guid_selector;
use crate::ui::scripting_types::ScriptInspectorAction;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::ScriptPropertyValue;
use irisui::prelude::*;
use irisui::widgets::declarative::hash_label_with_seed;
use irisui::workbench::ActionBus;

/// Renders the `Live Snapshot (Paused)` collapsible section for frozen Play-mode script instances.
pub(super) fn draw_paused_snapshot_section(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    attachment_id: u64,
    fields: &[(String, ScriptPropertyValue)],
    bus: &mut Option<&mut ActionBus<EngineUiAction>>,
) {
    if fields.is_empty() {
        return;
    }
    scope.collapsing_section(
        hash_label_with_seed(attachment_id, "paused_snapshot"),
        None,
        "Live Snapshot (Paused)",
        true,
        |snap_scope| {
            fields.iter().for_each(|(name, val)| {
                snap_scope.with_id(name, |field_scope| {
                    draw_paused_field_row(
                        field_scope,
                        world,
                        entity,
                        attachment_id,
                        name,
                        val,
                        bus,
                    );
                });
            });
        },
    );
}

fn emit_paused(
    bus: &mut Option<&mut ActionBus<EngineUiAction>>,
    entity: ae_ecs::Entity,
    attachment_id: u64,
    field_name: &str,
    value: ScriptPropertyValue,
) {
    ActionBus::emit_opt(
        bus,
        EngineUiAction::ScriptInspector(ScriptInspectorAction::UpdatePausedField {
            entity,
            attachment_id,
            field_name: field_name.to_owned(),
            value,
        }),
    );
}

fn draw_paused_field_row(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    attachment_id: u64,
    name: &str,
    value: &ScriptPropertyValue,
    bus: &mut Option<&mut ActionBus<EngineUiAction>>,
) {
    match value {
        ScriptPropertyValue::Bool(v) => {
            scope.prop_toggle(name, *v, || {
                emit_paused(
                    bus,
                    entity,
                    attachment_id,
                    name,
                    ScriptPropertyValue::Bool(!*v),
                );
            });
        }
        ScriptPropertyValue::Int(v) => {
            scope.prop_i64_val(name, *v, -10_000_000..=10_000_000, |n| {
                emit_paused(
                    bus,
                    entity,
                    attachment_id,
                    name,
                    ScriptPropertyValue::Int(n),
                );
            });
        }
        ScriptPropertyValue::Float(v) => {
            scope.prop_f32_val(name, *v, -100_000.0..=100_000.0, 0.05, |n| {
                emit_paused(
                    bus,
                    entity,
                    attachment_id,
                    name,
                    ScriptPropertyValue::Float(n),
                );
            });
        }
        ScriptPropertyValue::Vec3(v) => {
            scope.prop_vec3_val(name, *v, 0.1, |n| {
                emit_paused(
                    bus,
                    entity,
                    attachment_id,
                    name,
                    ScriptPropertyValue::Vec3(n),
                );
            });
        }
        ScriptPropertyValue::ColorRgba(c) => {
            scope.prop_color_rgba_val(name, *c, |n| {
                emit_paused(
                    bus,
                    entity,
                    attachment_id,
                    name,
                    ScriptPropertyValue::ColorRgba(n),
                );
            });
        }
        ScriptPropertyValue::Enum { selected } => {
            scope.prop_i64_val(name, i64::from(*selected), 0..=1024, |n| {
                emit_paused(
                    bus,
                    entity,
                    attachment_id,
                    name,
                    ScriptPropertyValue::Enum {
                        selected: u32::try_from(n.max(0)).unwrap_or(0),
                    },
                );
            });
        }
        ScriptPropertyValue::EntityGuid(guid) => {
            draw_entity_guid_selector(scope, world, name, *guid, |next| {
                emit_paused(
                    bus,
                    entity,
                    attachment_id,
                    name,
                    ScriptPropertyValue::EntityGuid(next),
                );
            });
        }
        ScriptPropertyValue::AssetPath(path) => {
            scope.prop_text_val(name, path, |next| {
                emit_paused(
                    bus,
                    entity,
                    attachment_id,
                    name,
                    ScriptPropertyValue::AssetPath(next),
                );
            });
        }
    }
}
