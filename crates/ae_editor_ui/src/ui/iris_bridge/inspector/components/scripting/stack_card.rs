// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative `ScriptStack` Inspector Component Card
//!
//! Renders the [`ScriptStack`] component card using [`UiScope::editable_list`] for reorder/remove,
//! execution order & parallel toggles, `Faulted` reset/reload/source jump banners, reflected
//! schema overrides, and Play-Paused live [`ae_scripting::ScriptStateSnapshot`] editors.

use super::paused_fields::draw_paused_snapshot_section;
use super::schema_fields::{SchemaEditContext, draw_attachment_property_schema};
use crate::ui::iris_bridge::inspector::component_edit::emit_component_modify;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::{SectionDesc, draw_component_section_with};
use crate::ui::scripting_types::ScriptInspectorAction;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{EntityScriptAttachmentSnapshot, ScriptRuntimeStatus};
use irisui::prelude::*;
use irisui::widgets::declarative::{EditableListRow, hash_label_with_seed};
use irisui::workbench::ActionBus;
use std::fmt::Write;

/// Context bundle passed into [`draw_script_stack_card`].
pub struct ScriptStackUiContext<'a> {
    /// Active ECS world containing the inspected entity.
    pub world: &'a ae_ecs::World,
    /// Currently selected entity in the Scene Inspector.
    pub entity: ae_ecs::Entity,
    /// `true` when editor is in Edit mode (triggers edit-time `on_validate`).
    pub is_editing: bool,
    /// `true` when Play simulation is paused via the top menu bar.
    pub is_play_paused: bool,
    /// Live attachment schema, fault status, and paused snapshot state for `entity`.
    pub snapshots: &'a [EntityScriptAttachmentSnapshot],
    /// Optional action bus collecting UI-triggered scripting commands.
    pub action_bus: Option<&'a mut ActionBus<EngineUiAction>>,
}

impl ScriptStackUiContext<'_> {
    #[inline]
    fn emit(&mut self, action: EngineUiAction) {
        ActionBus::emit_opt(&mut self.action_bus, action);
    }
}

#[inline]
const fn language_badge(language: ScriptLanguageKind) -> (&'static str, Color) {
    match language {
        ScriptLanguageKind::Wasm => ("WASM", Color::rgba(0.18, 0.72, 0.96, 1.0)),
        ScriptLanguageKind::Rhai => ("Rhai", Color::rgba(0.95, 0.58, 0.18, 1.0)),
    }
}

#[inline]
fn status_badge_info(status: &ScriptRuntimeStatus, reloads: u32) -> (&'static str, Color) {
    match status {
        ScriptRuntimeStatus::Idle if reloads > 0 => {
            ("Idle (Reloaded)", Color::rgba(0.28, 0.75, 0.92, 1.0))
        }
        ScriptRuntimeStatus::Idle => ("Idle", Color::rgba(0.54, 0.58, 0.66, 1.0)),
        ScriptRuntimeStatus::Running if reloads > 0 => {
            ("Running (Reloaded)", Color::rgba(0.32, 0.85, 0.48, 1.0))
        }
        ScriptRuntimeStatus::Running => ("Running", Color::rgba(0.32, 0.85, 0.48, 1.0)),
        ScriptRuntimeStatus::Faulted { .. } => ("Faulted", Color::rgba(0.94, 0.28, 0.28, 1.0)),
    }
}

fn draw_script_stack_body(
    card: &mut UiScope<'_>,
    stack: &mut ScriptStack,
    ui_ctx: &mut ScriptStackUiContext<'_>,
) {
    render_stack_toolbar(card, stack.entries.len(), ui_ctx);
    card.when(stack.entries.is_empty(), |empty| {
        empty.label_desc(
            "EmptyScriptStackDesc",
            "No scripts attached. Click '+ Attach Script' to bind a .wasm or .rhai file.",
        );
    });
    card.editable_list(
        &mut stack.entries,
        |_, entry| entry.attachment_id,
        |entry_scope, entry, row| {
            render_single_attachment(entry_scope, entry, row, ui_ctx);
        },
    );
}

/// Renders the declarative [`ScriptStack`] component card for `ctx.entity` if attached.
pub fn draw_script_stack_card(scope: &mut UiScope<'_>, ctx: &mut ScriptStackUiContext<'_>) {
    ctx.world
        .inspect::<ScriptStack, _>(ctx.entity, |current| {
            scope.edit_snapshot_with(
                ctx,
                current,
                |s, ui_ctx, stack| {
                    draw_component_section_with(
                        s,
                        &mut (ui_ctx, stack),
                        SectionDesc::new(
                            "ScriptStackCard",
                            "ScriptStack",
                            "Script Stack",
                            "📜",
                            Color::rgba(0.0, 0.78, 0.96, 1.0),
                        ),
                        |card, (c, st)| draw_script_stack_body(card, st, c),
                        |(_, st)| **st = ScriptStack::default(),
                    );
                },
                |ui_ctx, _, updated| {
                    ui_ctx
                        .action_bus
                        .as_deref_mut()
                        .into_iter()
                        .for_each(|bus| {
                            emit_component_modify(ui_ctx.entity, "ScriptStack", &updated, bus);
                        });
                },
            );
        })
        .ok();
}

fn render_stack_toolbar(card: &mut UiScope<'_>, count: usize, ctx: &mut ScriptStackUiContext<'_>) {
    card.row(|top| {
        top.button("+ Attach Script").on_click(|| {
            ctx.emit(EngineUiAction::ScriptInspector(
                ScriptInspectorAction::PickAndAttachScript { entity: ctx.entity },
            ));
        });
        top.spacer();
        top.badge_fmt::<24, _>(
            BadgePillSpec::new(
                "ScriptCountBadge",
                0,
                top.theme().card_header_bg,
                top.theme().card_border,
                top.theme().text_primary,
            ),
            |b| {
                b.write_fmt(format_args!("{count} script(s)")).ok();
            },
        );
    });
}

fn render_single_attachment(
    scope: &mut UiScope<'_>,
    entry: &mut ScriptAttachment,
    row: &mut EditableListRow,
    ctx: &mut ScriptStackUiContext<'_>,
) {
    scope.bind(
        if entry.script_path.is_empty() {
            "<Unassigned Script>".to_owned()
        } else {
            entry.script_path.clone()
        },
        |b_scope, header_title| {
            b_scope.collapsing_section(
                hash_label_with_seed(entry.attachment_id, "script_entry"),
                &header_title,
                true,
                |sec| render_attachment_body(sec, entry, row, ctx),
            );
        },
    );
}

fn render_attachment_body(
    sec: &mut UiScope<'_>,
    entry: &mut ScriptAttachment,
    row: &mut EditableListRow,
    ctx: &mut ScriptStackUiContext<'_>,
) {
    render_attachment_body_with_snapshot(
        sec,
        entry,
        row,
        ctx.snapshots
            .iter()
            .find(|s| s.attachment_id == entry.attachment_id),
        ctx,
    );
}

fn render_attachment_body_with_snapshot(
    sec: &mut UiScope<'_>,
    entry: &mut ScriptAttachment,
    row: &mut EditableListRow,
    snapshot: Option<&EntityScriptAttachmentSnapshot>,
    ctx: &mut ScriptStackUiContext<'_>,
) {
    render_attachment_header_controls(sec, entry, snapshot, row, ctx);
    render_attachment_fault_banner(sec, entry, snapshot, ctx);
    render_attachment_execution_fields(sec, entry, ctx);
    sec.when_some(snapshot, |snap_scope, snap| {
        render_attachment_runtime_sections(snap_scope, entry, snap, ctx);
    });
}

fn render_attachment_runtime_sections(
    body: &mut UiScope<'_>,
    entry: &mut ScriptAttachment,
    snap: &EntityScriptAttachmentSnapshot,
    ctx: &mut ScriptStackUiContext<'_>,
) {
    draw_attachment_property_schema(
        body,
        &mut SchemaEditContext {
            world: ctx.world,
            entity: ctx.entity,
            attachment_id: entry.attachment_id,
            is_editing: ctx.is_editing,
            action_bus: ctx.action_bus.as_deref_mut(),
        },
        entry,
        &snap.properties,
    );
    if !ctx.is_editing && ctx.is_play_paused {
        draw_paused_snapshot_section(
            body,
            ctx.world,
            ctx.entity,
            entry.attachment_id,
            &snap.paused_fields,
            &mut ctx.action_bus,
        );
    }
}

fn render_attachment_header_controls(
    sec: &mut UiScope<'_>,
    entry: &mut ScriptAttachment,
    snapshot: Option<&EntityScriptAttachmentSnapshot>,
    row: &mut EditableListRow,
    ctx: &mut ScriptStackUiContext<'_>,
) {
    sec.row(|r| {
        r.checkbox_val("", entry.enabled).on_click(|| {
            entry.enabled = !entry.enabled;
            if ctx.is_editing {
                ctx.emit(EngineUiAction::ScriptInspector(
                    ScriptInspectorAction::ValidateAttachment {
                        entity: ctx.entity,
                        attachment_id: entry.attachment_id,
                    },
                ));
            }
        });
        r.with_id(entry.attachment_id, |b_scope| {
            b_scope.status_pill(
                "ScriptLangPill",
                "ScriptLangText",
                language_badge(entry.language).0,
                language_badge(entry.language).1,
            );
            b_scope.when_some(snapshot, |s_scope, snap| {
                s_scope.status_pill(
                    "ScriptStatusPill",
                    "ScriptStatusText",
                    status_badge_info(&snap.status, snap.reload_count).0,
                    status_badge_info(&snap.status, snap.reload_count).1,
                );
            });
        });
        r.spacer();
        row.reorder_and_remove_buttons(r);
    });
}

fn render_attachment_execution_fields(
    sec: &mut UiScope<'_>,
    entry: &mut ScriptAttachment,
    ctx: &mut ScriptStackUiContext<'_>,
) {
    fields::prop_text(sec, "Path", &mut entry.script_path, "Scripts/...");
    fields::prop_i32(sec, "Order", &mut entry.execution_order, -10_000..=10_000);
    sec.row(|exec_row| {
        exec_row.prop_checkbox("Parallel Worker", &mut entry.parallel);
        exec_row.spacer();
        exec_row.when(!entry.script_path.is_empty(), |btn_scope| {
            btn_scope.button("⟳ Reload").on_click(|| {
                ctx.emit(EngineUiAction::ScriptInspector(
                    ScriptInspectorAction::ReloadAttachment {
                        entity: ctx.entity,
                        attachment_id: entry.attachment_id,
                    },
                ));
            });
            btn_scope.button("↗ Edit").on_click(|| {
                ctx.emit(EngineUiAction::OpenScriptAtLine {
                    path: entry.script_path.clone(),
                    line: Some(1),
                });
            });
        });
    });
}

fn render_attachment_fault_banner(
    sec: &mut UiScope<'_>,
    entry: &ScriptAttachment,
    snapshot: Option<&EntityScriptAttachmentSnapshot>,
    ctx: &mut ScriptStackUiContext<'_>,
) {
    sec.when_some(
        snapshot.and_then(|s| match &s.status {
            ScriptRuntimeStatus::Faulted {
                message,
                file,
                line,
            } => Some((message.as_str(), file.as_deref(), *line)),
            _ => None,
        }),
        |fault_scope, (message, file, line)| {
            fault_scope.container_named(
                "ScriptFaultBanner",
                Style::new()
                    .flex_col()
                    .background(Color::rgba(0.28, 0.08, 0.09, 0.90))
                    .border(1.0, Color::rgba(0.92, 0.28, 0.28, 0.95))
                    .border_radius(4.0)
                    .padding(6.0)
                    .gap(4.0),
                |banner| {
                    banner.text_colored(message, Color::rgba(1.0, 0.72, 0.72, 1.0));
                    render_fault_banner_actions(banner, entry.attachment_id, file, line, ctx);
                },
            );
        },
    );
}

fn render_fault_banner_actions(
    banner: &mut UiScope<'_>,
    attachment_id: u64,
    file: Option<&str>,
    line: Option<u32>,
    ctx: &mut ScriptStackUiContext<'_>,
) {
    banner.row(|actions| {
        actions.button("↻ Reset Fault").on_click(|| {
            ctx.emit(EngineUiAction::ScriptInspector(
                ScriptInspectorAction::ResetFault {
                    entity: ctx.entity,
                    attachment_id,
                },
            ));
        });
        actions.button("⟳ Reload Script").on_click(|| {
            ctx.emit(EngineUiAction::ScriptInspector(
                ScriptInspectorAction::ReloadAttachment {
                    entity: ctx.entity,
                    attachment_id,
                },
            ));
        });
        actions.when_some(file, |open_scope, src_file| {
            open_scope.button("↗ Open Fault").on_click(|| {
                ctx.emit(EngineUiAction::OpenScriptAtLine {
                    path: src_file.to_owned(),
                    line,
                });
            });
        });
    });
}
