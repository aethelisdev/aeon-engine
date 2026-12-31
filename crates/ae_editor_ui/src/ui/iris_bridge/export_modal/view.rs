// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Root declarative layout for the detached `Export Project` window and modal wrapper.

use super::styles::{
    export_button_group_style, export_footer_actions_style, export_footer_style,
    export_progress_track_style, export_root_style, export_sidebar_style, export_split_style,
};
use super::tabs::{
    compact_button, render_packaging_and_budget_tab, render_target_and_worlds_tab,
    render_toolchain_and_report_tab,
};
use super::types::{
    EXPORT_MODAL_TAG, EXPORT_SIDEBAR_TABS, EXPORT_TAG_CONTENT_VIEW, EXPORT_TAG_SCROLLBAR_THUMB,
    EXPORT_TAG_SCROLLBAR_TRACK, ExportDialogState, ExportUiAction,
};
use crate::ui::iris_bridge::preferences::preferences_scroll_style;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::widgets::declarative::Button;
use irisui::workbench::ActionBus;

fn emit_footer_button(
    row: &mut UiScope<'_>,
    label: &str,
    tag_key: &str,
    primary: bool,
    disabled: bool,
    on_click: impl FnOnce(&mut UiScope<'_>),
) {
    if row
        .add(
            Button::new(label)
                .tag(UiTag::from_str(tag_key).raw())
                .height(30.0)
                .padding(Insets::new(4.0, 16.0, 4.0, 16.0))
                .fill(if disabled {
                    row.theme().panel_bg
                } else if primary {
                    row.theme().accent
                } else {
                    row.theme().button_idle_bg
                })
                .border_color(if primary && !disabled {
                    row.theme().accent
                } else {
                    row.theme().button_border
                })
                .text_color(if disabled {
                    row.theme().text_muted
                } else if primary {
                    Color::rgba(0.03, 0.07, 0.10, 1.0)
                } else {
                    row.theme().text_primary
                }),
        )
        .clicked()
        && !disabled
    {
        on_click(row);
    }
}

fn emit_start_export_if_valid(
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if state.is_running {
        return;
    }
    if state.scene_manifest.loaded
        && (!state.scene_manifest.scenes.is_empty()
            || !state.scene_manifest.entry_scene.trim().is_empty())
    {
        match state.scene_manifest.to_validated_manifest() {
            Ok(_) => {}
            Err(err) => {
                state.scene_manifest.status_message = err.clone();
                state.finish_error(&err);
                return;
            }
        }
    }
    match state.build_request() {
        Ok(req)
            if state.run_after_export && state.target != ae_export::ExportTarget::AndroidArm64 =>
        {
            action_bus.emit(EngineUiAction::Export(ExportUiAction::Start {
                req: Box::new(req),
                run_after: true,
            }));
        }
        Ok(req) => action_bus.emit(EngineUiAction::Export(ExportUiAction::Start {
            req: Box::new(req),
            run_after: false,
        })),
        Err(err) => state.finish_error(&err),
    }
}

fn render_active_tab(
    scroll_col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    match state.tab {
        0 => render_target_and_worlds_tab(scroll_col, state, action_bus),
        1 => render_packaging_and_budget_tab(scroll_col, state, action_bus),
        2 => render_toolchain_and_report_tab(scroll_col, state, action_bus),
        3 => super::scenes_tab::render_scenes_and_build_order_tab(scroll_col, state, action_bus),
        _ => {}
    }
    scroll_col.empty_box_passive_named("ExportScrollBottomSpacer", Style::new().height(20.0));
}

fn render_export_footer(
    footer: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
    on_close: impl FnOnce(&mut UiScope<'_>),
) {
    footer.container_passive_named(
        "ExportProgressTrack",
        export_progress_track_style(&footer.theme()),
        |track| {
            track.when(state.progress.clamp(0.0, 1.0) > 0.0, |inner| {
                inner.empty_box_passive_named(
                    "ExportProgressFill",
                    Style::new()
                        .height(6.0)
                        .flex_grow(state.progress.clamp(0.0, 1.0))
                        .min_width(0.0)
                        .border_radius(3.0)
                        .background(Color::rgba(0.16, 0.52, 0.92, 1.0)),
                );
                inner.empty_box_passive_named(
                    "ExportProgressSpacer",
                    Style::new()
                        .height(6.0)
                        .flex_grow((1.0 - state.progress.clamp(0.0, 1.0)).max(0.0))
                        .min_width(0.0),
                );
            });
        },
    );
    footer.label_desc("ExportStatusMessage", &state.status_message);
    footer.container_passive_named("ExportModalActions", export_footer_actions_style(), |bar| {
        bar.container_passive_named("ExportFooterLeft", export_button_group_style(), |left| {
            compact_button(left, "Open Output", "export.open_output", || {
                action_bus.emit(EngineUiAction::Export(ExportUiAction::OpenOutputDir));
            });
            compact_button(left, "Save Preset", "export.save_preset", || {
                action_bus.emit(EngineUiAction::Export(ExportUiAction::SavePreset));
            });
            compact_button(left, "Load Preset", "export.load_preset", || {
                action_bus.emit(EngineUiAction::Export(ExportUiAction::LoadPreset));
            });
        });
        bar.container_passive_named("ExportFooterRight", export_button_group_style(), |right| {
            right.when(state.is_running, |c| {
                compact_button(c, "Cancel", "export.cancel", || {
                    action_bus.emit(EngineUiAction::Export(ExportUiAction::Cancel));
                });
            });
            emit_footer_button(right, "Close", "export.close", false, false, |s| {
                on_close(s);
            });
            emit_footer_button(
                right,
                if state.is_running {
                    "Exporting..."
                } else if state.run_after_export
                    && state.target != ae_export::ExportTarget::AndroidArm64
                {
                    "Build & Run"
                } else {
                    "Export Project"
                },
                "export.start",
                true,
                state.is_running,
                |_| emit_start_export_if_valid(state, action_bus),
            );
        });
    });
}

/// Renders the declarative `Export Project` body onto `scope` inside either a detached OS
/// window or modal card. Invokes `on_close` when the user clicks `Close`.
pub fn render_export_project_body(
    root: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
    on_close: impl FnOnce(&mut UiScope<'_>),
) {
    if state.needs_env_refresh {
        state.needs_env_refresh = false;
        action_bus.emit(EngineUiAction::Export(ExportUiAction::RefreshEnvironment));
    }
    root.container_passive_named("ExportRoot", export_root_style(), |col| {
        col.container_passive_named("ExportSplit", export_split_style(), |split| {
            split.container_passive_named("ExportSidebar", export_sidebar_style(), |sb| {
                sb.sidebar_tabs(
                    &EXPORT_SIDEBAR_TABS,
                    &mut state.tab,
                    Some(EXPORT_TAG_CONTENT_VIEW),
                );
            });
            split.vertical_divider_fill_themed();
            ScrollAreaView::new("ExportContentArea")
                .tag(EXPORT_TAG_CONTENT_VIEW)
                .padding(Insets::new(14.0, 18.0, 14.0, 18.0))
                .gap(12.0)
                .scrollbar_tags(EXPORT_TAG_SCROLLBAR_TRACK, EXPORT_TAG_SCROLLBAR_THUMB)
                .scrollbar_style(preferences_scroll_style())
                .scroll_key(u64::from(state.tab))
                .show_scrolled(split, |scroll_col| {
                    render_active_tab(scroll_col, state, action_bus);
                });
        });
        col.divider(col.theme().card_border);
        col.container_passive_named(
            "ExportFooter",
            export_footer_style(&col.theme()),
            |footer| {
                render_export_footer(footer, state, action_bus, on_close);
            },
        );
    });
}

/// Renders the `Export Project...` modal when [`EXPORT_MODAL_TAG`] is active in `UiScope`.
pub fn render_export_project_modal(
    scope: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.modal_tagged(
        EXPORT_MODAL_TAG.raw(),
        ("Export Project", 800.0, 600.0),
        |card| {
            render_export_project_body(card, state, action_bus, |inner| {
                inner.close_modal(EXPORT_MODAL_TAG.raw());
            });
        },
    );
}
