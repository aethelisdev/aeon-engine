// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative `Scenes & Build Order` tab view for the `Export Project` / Project Settings
//! window managing `aeon_project.json::scenes[]`, startup entry star, transition scene selector,
//! build index reordering, missing-file warnings, and atomic save/reload actions.
//!
//! Strictly free of imperative `let` statements in production UI code.

use super::styles::{
    EXPORT_LABEL_WIDTH, export_button_group_style, export_card_body_style, export_form_row_style,
    export_kv_row_style, export_label_style,
};
use super::tabs::compact_button;
use super::types::{ExportDialogState, ExportUiAction};
use crate::ui::iris_bridge::icons::{
    ICON_CHEVRON_DOWN, ICON_CHEVRON_UP, ICON_STAR, ICON_TRASH, ICON_WARNING,
};
use crate::ui::types::EngineUiAction;
use ae_export::{ProjectSceneManifestState, SceneManifestEntryDraft};
use irisui::prelude::*;
use irisui::widgets::declarative::Button;
use irisui::workbench::ActionBus;
use std::fmt::Write as _;

enum SceneRowOp {
    SetEntry(usize),
    MoveUp(usize),
    MoveDown(usize),
    Remove(usize),
}

fn icon_action_btn(
    scope: &mut UiScope<'_>,
    name: &'static str,
    uv: [f32; 4],
    tint: Color,
    tag: u64,
    disabled: bool,
) -> bool {
    scope
        .container_tagged_resp(
            name,
            Style::new()
                .width(24.0)
                .height(24.0)
                .border_radius(4.0)
                .align_items(AlignItems::Center)
                .justify_content(JustifyContent::Center)
                .background(if disabled {
                    Color::TRANSPARENT
                } else {
                    scope.theme().button_idle_bg
                }),
            WidgetRole::Button,
            tag,
            |btn| {
                btn.icon(uv, tint, 14.0);
            },
        )
        .clicked()
        && !disabled
}

fn render_manifest_header_card(
    col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.titled_surface_card("Entry & Transition Scenes", |card| {
        card.container_passive_named("SceneManifestHeaderBody", export_card_body_style(), |b| {
            b.prop_text_styled(
                "Entry Scene",
                &mut state.scene_manifest.entry_scene,
                Some(EXPORT_LABEL_WIDTH),
                "Worlds/MainWorld/world.aeworld",
            );
            b.prop_text_styled(
                "Transition Scene",
                &mut state.scene_manifest.transition_scene,
                Some(EXPORT_LABEL_WIDTH),
                "Optional (e.g. Worlds/Loading.aeworld)",
            );
            b.container_passive_named("SceneManifestQuickRow", export_form_row_style(), |row| {
                row.label_styled_passive(
                    "QuickPickLbl",
                    "Set Transition",
                    11.5,
                    row.theme().text_secondary,
                    TextAlign::Left,
                    export_label_style(),
                );
                row.container_passive_named(
                    "SceneTransitionPills",
                    Style::new()
                        .flex_row()
                        .gap(6.0)
                        .flex_grow(1.0)
                        .min_width(0.0),
                    |pills| {
                        compact_button(pills, "None (Direct)", "scenes.transition_none", || {
                            state.scene_manifest.transition_scene.clear();
                        });
                        for idx in 0..state.scene_manifest.scenes.len().min(6) {
                            pills.with_id(idx, |p| {
                                if p.add(
                                    Button::new(&state.scene_manifest.scenes[idx].name)
                                        .height(24.0)
                                        .padding(Insets::new(2.0, 8.0, 2.0, 8.0))
                                        .tag(
                                            UiTag::from_str("scenes.transition_pick")
                                                .raw()
                                                .wrapping_add(idx as u64 + 1),
                                        ),
                                )
                                .clicked()
                                {
                                    state.scene_manifest.transition_scene =
                                        state.scene_manifest.scenes[idx].path.clone();
                                }
                            });
                        }
                    },
                );
            });
            b.container_passive_named("SceneManifestActions", export_kv_row_style(), |bar| {
                bar.label_desc("SceneManifestStatus", &state.scene_manifest.status_message);
                bar.container_passive_named(
                    "SceneManifestActionBtns",
                    export_button_group_style(),
                    |btns| {
                        compact_button(btns, "Add Discovered", "scenes.add_discovered", || {
                            for w in &state.available_worlds {
                                state.scene_manifest.add_discovered_path(
                                    &state.project_root,
                                    &w.path.to_string_lossy(),
                                );
                            }
                        });
                        compact_button(btns, "Reload", "scenes.reload", || {
                            action_bus
                                .emit(EngineUiAction::Export(ExportUiAction::ReloadSceneManifest));
                        });
                        compact_button(btns, "Save Manifest", "scenes.save", || {
                            action_bus
                                .emit(EngineUiAction::Export(ExportUiAction::SaveSceneManifest));
                        });
                    },
                );
            });
        });
    });
}

fn render_scene_row(
    list: &mut UiScope<'_>,
    idx: usize,
    total: usize,
    is_entry: bool,
    entry: &mut SceneManifestEntryDraft,
) -> Option<SceneRowOp> {
    list.with_id(idx, |row_wrap| {
        row_wrap.container_passive_named(
            "SceneBuildOrderRow",
            Style::new()
                .flex_row()
                .gap(6.0)
                .padding_insets(Insets::new(4.0, 6.0, 4.0, 6.0))
                .border_radius(4.0)
                .align_items(AlignItems::Center)
                .background(if is_entry {
                    Color::rgba(0.0, 0.45, 0.55, 0.22)
                } else {
                    row_wrap.theme().panel_bg
                }),
            |row| {
                row.text_colored_fmt::<16, _>(row.theme().text_muted, |b| {
                    _ = write!(b, "[{idx}]");
                });
                if icon_action_btn(
                    row,
                    "SceneEntryStarBtn",
                    ICON_STAR,
                    if is_entry {
                        Color::rgba(1.0, 0.82, 0.22, 1.0)
                    } else {
                        row.theme().text_muted
                    },
                    UiTag::from_str("scenes.entry_star")
                        .raw()
                        .wrapping_add(idx as u64 + 1),
                    false,
                ) {
                    return Some(SceneRowOp::SetEntry(idx));
                }
                row.text_input_with_width_tagged(
                    "Alias",
                    UiTag::from_str("scenes.row_name")
                        .raw()
                        .wrapping_add(idx as u64 + 1),
                    115.0,
                    &mut entry.name,
                );
                row.text_input_with_width_tagged(
                    "Worlds/Scene.aeworld",
                    UiTag::from_str("scenes.row_path")
                        .raw()
                        .wrapping_add(idx as u64 + 1),
                    0.0,
                    &mut entry.path,
                );
                row.when(!entry.exists_on_disk, |w| {
                    w.container_passive_named(
                        "SceneMissingWarn",
                        Style::new()
                            .flex_row()
                            .gap(3.0)
                            .align_items(AlignItems::Center),
                        |badge| {
                            badge.icon(ICON_WARNING, Color::rgba(0.98, 0.65, 0.16, 1.0), 14.0);
                            badge.colored_label(Color::rgba(0.98, 0.65, 0.16, 1.0), "Missing");
                        },
                    );
                });
                if icon_action_btn(
                    row,
                    "SceneMoveUpBtn",
                    ICON_CHEVRON_UP,
                    if idx == 0 {
                        row.theme().text_muted
                    } else {
                        row.theme().text_primary
                    },
                    UiTag::from_str("scenes.row_up")
                        .raw()
                        .wrapping_add(idx as u64 + 1),
                    idx == 0,
                ) {
                    return Some(SceneRowOp::MoveUp(idx));
                }
                if icon_action_btn(
                    row,
                    "SceneMoveDownBtn",
                    ICON_CHEVRON_DOWN,
                    if idx + 1 >= total {
                        row.theme().text_muted
                    } else {
                        row.theme().text_primary
                    },
                    UiTag::from_str("scenes.row_down")
                        .raw()
                        .wrapping_add(idx as u64 + 1),
                    idx + 1 >= total,
                ) {
                    return Some(SceneRowOp::MoveDown(idx));
                }
                if icon_action_btn(
                    row,
                    "SceneRemoveBtn",
                    ICON_TRASH,
                    Color::rgba(0.94, 0.35, 0.35, 1.0),
                    UiTag::from_str("scenes.row_remove")
                        .raw()
                        .wrapping_add(idx as u64 + 1),
                    false,
                ) {
                    return Some(SceneRowOp::Remove(idx));
                }
                None
            },
        )
    })
    .inner
}

fn apply_scene_row_op(manifest: &mut ProjectSceneManifestState, op: SceneRowOp) {
    match op {
        SceneRowOp::SetEntry(idx) => manifest.set_entry_scene(idx),
        SceneRowOp::MoveUp(idx) => manifest.move_scene_up(idx),
        SceneRowOp::MoveDown(idx) => manifest.move_scene_down(idx),
        SceneRowOp::Remove(idx) => manifest.remove_scene(idx),
    }
}

/// Renders Tab 3: `Scenes & Build Order` managing `aeon_project.json::scenes[]`.
pub(super) fn render_scenes_and_build_order_tab(
    col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if !state.scene_manifest.loaded {
        state
            .scene_manifest
            .load_from_project_root(&state.project_root);
    }
    col.section_heading(
        None,
        "Scenes & Build Order",
        "Register scenes in aeon_project.json, choose startup entry & transition scenes, and order build indices.",
    );
    render_manifest_header_card(col, state, action_bus);
    col.titled_surface_card("Build Order (aeon_project.json::scenes[])", |card| {
        card.container_passive_named("SceneBuildOrderList", export_card_body_style(), |list| {
            list.when(state.scene_manifest.scenes.is_empty(), |empty| {
                empty.empty_notice(
                    "SceneManifestEmpty",
                    "No scenes registered yet. Click 'Add Discovered' to populate from project .aeworld files.",
                );
            });
            for idx in 0..state.scene_manifest.scenes.len() {
                state.scene_manifest.edit_row_and_apply(
                    idx,
                    |total, is_entry, entry| render_scene_row(list, idx, total, is_entry, entry),
                    apply_scene_row_op,
                );
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_export::SceneManifestEntryDraft;

    #[test]
    fn test_scenes_tab_renders_entry_star_missing_warning_and_reorder_controls() {
        let mut state = ExportDialogState::default();
        state.scene_manifest.loaded = true;
        state.scene_manifest.entry_scene = "Worlds/ep1.aeworld".to_owned();
        state.scene_manifest.scenes = vec![
            SceneManifestEntryDraft {
                name: "Episode1".to_owned(),
                path: "Worlds/ep1.aeworld".to_owned(),
                preload_group: String::new(),
                is_2d_hint: Some(true),
                exists_on_disk: true,
            },
            SceneManifestEntryDraft {
                name: "MissingLevel".to_owned(),
                path: "Worlds/missing.aeworld".to_owned(),
                preload_group: String::new(),
                is_2d_hint: None,
                exists_on_disk: false,
            },
        ];

        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut tree, root);
            render_scenes_and_build_order_tab(&mut scope, &mut state, &mut bus);
        }

        let mut rows = 0usize;
        let mut warnings = 0usize;
        tree.traverse_depth_first(root, &mut |_id, node| {
            if node.name.as_deref() == Some("SceneBuildOrderRow") {
                rows += 1;
            } else if node.name.as_deref() == Some("SceneMissingWarn") {
                warnings += 1;
            }
        });
        assert_eq!(rows, 2);
        assert_eq!(warnings, 1);
    }
}
