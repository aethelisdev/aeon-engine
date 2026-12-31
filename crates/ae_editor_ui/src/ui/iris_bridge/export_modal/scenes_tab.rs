// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure declarative `Scenes & Build Order` tab view for the `Export Project` / Project Settings
//! window managing `aeon_project.json::scenes[]`, startup entry star, transition scene selector,
//! build index reordering, `preload_group`, `is_2d_hint`, missing-file warnings, and atomic
//! save/reload actions.
//!
//! Strictly free of imperative `let` statements, free of synchronous disk I/O inside render, and
//! kept flat at `<= 16` spaces indentation under `rustfmt`.

use super::styles::{
    EXPORT_LABEL_WIDTH, export_button_group_style, export_card_body_style, export_form_row_style,
    export_kv_row_style, export_label_style,
};
use super::tabs::compact_button;
use super::types::{ExportDialogState, ExportUiAction};
use crate::ui::iris_bridge::icons::{
    ICON_CHEVRON_DOWN, ICON_CHEVRON_UP, ICON_FOLDER_OPEN, ICON_STAR, ICON_TRASH, ICON_WARNING,
};
use crate::ui::types::EngineUiAction;
use ae_export::{ProjectSceneManifestState, SceneManifestEntryDraft};
use irisui::prelude::*;
use irisui::widgets::declarative::Button;
use irisui::workbench::ActionBus;
use std::fmt::Write as _;

const SCENE_DIM_HINT_LABELS: [&str; 3] = ["Auto", "2D", "3D"];

const fn dim_hint_to_idx(hint: Option<bool>) -> usize {
    match hint {
        None => 0,
        Some(true) => 1,
        Some(false) => 2,
    }
}

const fn idx_to_dim_hint(idx: usize) -> Option<bool> {
    match idx {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

enum SceneRowOp {
    Open(usize),
    SetEntry(usize),
    MoveUp(usize),
    MoveDown(usize),
    Remove(usize),
}

fn scene_row_tag(key: &'static str, idx: usize) -> u64 {
    UiTag::from_str(key).indexed(idx as u64).raw()
}

fn icon_action_style(disabled: bool, idle_bg: Color) -> Style {
    Style::new()
        .width(24.0)
        .height(24.0)
        .border_radius(4.0)
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .background(if disabled {
            Color::TRANSPARENT
        } else {
            idle_bg
        })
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
            icon_action_style(disabled, scope.theme().button_idle_bg),
            WidgetRole::Button,
            tag,
            |btn| btn.icon(uv, tint, 14.0),
        )
        .clicked()
        && !disabled
}

fn render_transition_pill(pills: &mut UiScope<'_>, state: &mut ExportDialogState, idx: usize) {
    pills.with_id(idx, |p| {
        p.add(
            Button::new(&state.scene_manifest.scenes[idx].name)
                .height(24.0)
                .padding(Insets::new(2.0, 8.0, 2.0, 8.0))
                .tag(scene_row_tag("scenes.transition_pick", idx)),
        )
        .on_click(|| {
            state.scene_manifest.transition_scene = state.scene_manifest.scenes[idx].path.clone();
        });
    });
}

fn render_transition_quick_row(row: &mut UiScope<'_>, state: &mut ExportDialogState) {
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
            .flex_wrap(FlexWrap::Wrap)
            .gap(6.0)
            .flex_grow(1.0)
            .min_width(0.0),
        |pills| {
            compact_button(pills, "None (Direct)", "scenes.transition_none", || {
                state.scene_manifest.transition_scene.clear();
            });
            for idx in 0..state.scene_manifest.scenes.len() {
                render_transition_pill(pills, state, idx);
            }
        },
    );
}

fn render_manifest_action_buttons(
    btns: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    compact_button(btns, "Add Discovered", "scenes.add_discovered", || {
        for w in &state.available_worlds {
            state
                .scene_manifest
                .add_discovered_path(&state.project_root, &w.path.to_string_lossy());
        }
    });
    compact_button(btns, "Reload", "scenes.reload", || {
        action_bus.emit(EngineUiAction::Export(ExportUiAction::ReloadSceneManifest));
    });
    compact_button(btns, "Save Manifest", "scenes.save", || {
        action_bus.emit(EngineUiAction::Export(ExportUiAction::SaveSceneManifest));
    });
}

fn render_manifest_action_bar(
    bar: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    bar.label_desc(
        "SceneManifestStatus",
        if state.scene_manifest.loaded {
            &state.scene_manifest.status_message
        } else {
            "Manifest not loaded yet. Click 'Reload' to read aeon_project.json."
        },
    );
    bar.container_passive_named(
        "SceneManifestActionBtns",
        export_button_group_style(),
        |btns| render_manifest_action_buttons(btns, state, action_bus),
    );
}

fn render_manifest_header_body(
    b: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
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
        render_transition_quick_row(row, state);
    });
    b.container_passive_named("SceneManifestActions", export_kv_row_style(), |bar| {
        render_manifest_action_bar(bar, state, action_bus);
    });
}

fn render_manifest_header_card(
    col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.titled_surface_card("Entry & Transition Scenes", |card| {
        card.container_passive_named("SceneManifestHeaderBody", export_card_body_style(), |b| {
            render_manifest_header_body(b, state, action_bus);
        });
    });
}

fn render_missing_badge(w: &mut UiScope<'_>) {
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
}

fn render_scene_row_primary(
    row: &mut UiScope<'_>,
    idx: usize,
    total: usize,
    is_entry: bool,
    entry: &mut SceneManifestEntryDraft,
    op: &mut Option<SceneRowOp>,
) {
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
        scene_row_tag("scenes.entry_star", idx),
        false,
    ) {
        *op = Some(SceneRowOp::SetEntry(idx));
    }
    row.text_input_with_width_tagged(
        "Alias",
        scene_row_tag("scenes.row_name", idx),
        115.0,
        &mut entry.name,
    );
    row.text_input_with_width_tagged(
        "Worlds/Scene.aeworld",
        scene_row_tag("scenes.row_path", idx),
        0.0,
        &mut entry.path,
    );
    row.when(!entry.exists_on_disk, render_missing_badge);
    if icon_action_btn(
        row,
        "SceneOpenBtn",
        ICON_FOLDER_OPEN,
        if entry.exists_on_disk {
            Color::rgba(0.32, 0.85, 0.98, 1.0)
        } else {
            row.theme().text_muted
        },
        scene_row_tag("scenes.row_open", idx),
        !entry.exists_on_disk,
    ) {
        *op = Some(SceneRowOp::Open(idx));
    }
    if icon_action_btn(
        row,
        "SceneMoveUpBtn",
        ICON_CHEVRON_UP,
        if idx == 0 {
            row.theme().text_muted
        } else {
            row.theme().text_primary
        },
        scene_row_tag("scenes.row_up", idx),
        idx == 0,
    ) {
        *op = Some(SceneRowOp::MoveUp(idx));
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
        scene_row_tag("scenes.row_down", idx),
        idx + 1 >= total,
    ) {
        *op = Some(SceneRowOp::MoveDown(idx));
    }
    if icon_action_btn(
        row,
        "SceneRemoveBtn",
        ICON_TRASH,
        Color::rgba(0.94, 0.35, 0.35, 1.0),
        scene_row_tag("scenes.row_remove", idx),
        false,
    ) {
        *op = Some(SceneRowOp::Remove(idx));
    }
}

fn render_scene_row_meta(row: &mut UiScope<'_>, idx: usize, entry: &mut SceneManifestEntryDraft) {
    row.label_styled_passive(
        "ScenePreloadLbl",
        "Preload",
        10.5,
        row.theme().text_muted,
        TextAlign::Left,
        Style::new().width(50.0).flex_shrink(0.0),
    );
    row.text_input_with_width_tagged(
        "Optional group tag",
        scene_row_tag("scenes.row_preload", idx),
        140.0,
        &mut entry.preload_group,
    );
    row.label_styled_passive(
        "SceneDimLbl",
        "Dim",
        10.5,
        row.theme().text_muted,
        TextAlign::Left,
        Style::new().width(30.0).flex_shrink(0.0),
    );
    row.prop_combobox_mapped_styled(
        "",
        dim_hint_to_idx(entry.is_2d_hint),
        &SCENE_DIM_HINT_LABELS,
        super::styles::export_combo_layout(),
        &mut entry.is_2d_hint,
        idx_to_dim_hint,
    );
}

fn render_scene_row_body(
    card: &mut UiScope<'_>,
    idx: usize,
    total: usize,
    is_entry: bool,
    entry: &mut SceneManifestEntryDraft,
    op: &mut Option<SceneRowOp>,
) {
    card.container_passive_named(
        "SceneBuildOrderPrimary",
        Style::new()
            .flex_row()
            .gap(6.0)
            .align_items(AlignItems::Center),
        |row| render_scene_row_primary(row, idx, total, is_entry, entry, op),
    );
    card.container_passive_named(
        "SceneBuildOrderMeta",
        Style::new()
            .flex_row()
            .gap(6.0)
            .padding_insets(Insets::new(0.0, 0.0, 0.0, 46.0))
            .align_items(AlignItems::Center),
        |meta| render_scene_row_meta(meta, idx, entry),
    );
}

fn render_scene_row_card(
    row_wrap: &mut UiScope<'_>,
    idx: usize,
    total: usize,
    is_entry: bool,
    entry: &mut SceneManifestEntryDraft,
    op: &mut Option<SceneRowOp>,
) {
    row_wrap.container_passive_named(
        "SceneBuildOrderRow",
        Style::new()
            .flex_col()
            .gap(4.0)
            .padding_insets(Insets::new(4.0, 6.0, 4.0, 6.0))
            .border_radius(4.0)
            .background(if is_entry {
                Color::rgba(0.0, 0.45, 0.55, 0.22)
            } else {
                row_wrap.theme().panel_bg
            }),
        |card| render_scene_row_body(card, idx, total, is_entry, entry, op),
    );
}

fn emit_open_scene_if_valid(
    manifest: &ProjectSceneManifestState,
    project_root: &std::path::Path,
    action_bus: &mut ActionBus<EngineUiAction>,
    idx: usize,
) {
    if !manifest
        .scenes
        .get(idx)
        .is_some_and(|s| s.exists_on_disk && !s.path.trim().is_empty())
    {
        return;
    }
    action_bus.emit(EngineUiAction::LoadSceneFromPath(
        project_root.join(manifest.scenes[idx].path.trim()),
    ));
}

fn apply_scene_row_op(
    manifest: &mut ProjectSceneManifestState,
    project_root: &std::path::Path,
    action_bus: &mut ActionBus<EngineUiAction>,
    op: SceneRowOp,
) {
    match op {
        SceneRowOp::Open(idx) => emit_open_scene_if_valid(manifest, project_root, action_bus, idx),
        SceneRowOp::SetEntry(idx) => manifest.set_entry_scene(idx),
        SceneRowOp::MoveUp(idx) => manifest.move_scene_up(idx),
        SceneRowOp::MoveDown(idx) => manifest.move_scene_down(idx),
        SceneRowOp::Remove(idx) => manifest.remove_scene(idx),
    }
}

fn render_indexed_scene_row(
    list: &mut UiScope<'_>,
    idx: usize,
    total: usize,
    is_entry: bool,
    entry: &mut SceneManifestEntryDraft,
    op: &mut Option<SceneRowOp>,
) {
    list.with_id(idx, |w| {
        render_scene_row_card(w, idx, total, is_entry, entry, op)
    });
}

fn render_scene_rows_list(
    list: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    list.when(state.scene_manifest.scenes.is_empty(), |empty| {
        empty.empty_notice(
            "SceneManifestEmpty",
            "No scenes registered yet. Click 'Add Discovered' to populate from project .aeworld files.",
        );
    });
    for idx in 0..state.scene_manifest.scenes.len() {
        state.scene_manifest.edit_row_and_apply(
            idx,
            &state.project_root,
            |total, is_entry, entry, op| {
                render_indexed_scene_row(list, idx, total, is_entry, entry, op)
            },
            |manifest, op| apply_scene_row_op(manifest, &state.project_root, action_bus, op),
        );
    }
}

/// Renders Tab 3: `Scenes & Build Order` managing `aeon_project.json::scenes[]`.
///
/// Never performs synchronous disk I/O during rendering; host refresh populates `loaded` state.
pub(super) fn render_scenes_and_build_order_tab(
    col: &mut UiScope<'_>,
    state: &mut ExportDialogState,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.section_heading(
        None,
        "Scenes & Build Order",
        "Register scenes in aeon_project.json, choose startup entry & transition scenes, and order build indices.",
    );
    render_manifest_header_card(col, state, action_bus);
    col.titled_surface_card("Build Order (aeon_project.json::scenes[])", |card| {
        card.container_passive_named("SceneBuildOrderList", export_card_body_style(), |list| {
            render_scene_rows_list(list, state, action_bus);
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_scene(idx: usize, exists: bool) -> SceneManifestEntryDraft {
        SceneManifestEntryDraft {
            name: format!("Level{idx}"),
            path: format!("Worlds/level_{idx}.aeworld"),
            preload_group: format!("grp_{idx}"),
            is_2d_hint: Some(idx % 2 == 0),
            exists_on_disk: exists,
        }
    }

    fn render_with_events(
        state: &mut ExportDialogState,
        events: &[(u64, InteractionEvent)],
    ) -> (UiTree, WidgetId, Vec<EngineUiAction>) {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::with_tagged_interactions(&mut tree, root, events, None);
            render_scenes_and_build_order_tab(&mut scope, state, &mut bus);
        }
        (tree, root, bus.drain().collect())
    }

    #[test]
    fn test_scenes_tab_renders_all_transition_pills_and_interactive_row_controls() {
        let mut state = ExportDialogState::default();
        state.scene_manifest.loaded = true;
        state.scene_manifest.entry_scene = "Worlds/level_0.aeworld".to_owned();
        state.scene_manifest.scenes = (0..8).map(|i| sample_scene(i, i != 1)).collect();

        let (tree, root, _) = render_with_events(&mut state, &[]);
        let mut rows = 0usize;
        let mut warnings = 0usize;
        let mut preload_labels = 0usize;
        let mut dim_labels = 0usize;
        let mut has_pill_7 = false;
        tree.traverse_depth_first(root, &mut |_id, node| {
            match node.name.as_deref() {
                Some("SceneBuildOrderRow") => rows += 1,
                Some("SceneMissingWarn") => warnings += 1,
                Some("ScenePreloadLbl") => preload_labels += 1,
                Some("SceneDimLbl") => dim_labels += 1,
                _ => {}
            }
            if node.text.as_deref() == Some("Level7") {
                has_pill_7 = true;
            }
        });
        assert_eq!(rows, 8);
        assert_eq!(warnings, 1);
        assert_eq!(preload_labels, 8);
        assert_eq!(dim_labels, 8);
        assert!(
            has_pill_7,
            "transition picker must not truncate at 6 scenes"
        );

        let left_click = || InteractionEvent::Click {
            button: MouseButton::Left,
        };
        // Click pill 7 -> sets transition_scene without 6-scene truncation.
        let _ = render_with_events(
            &mut state,
            &[(scene_row_tag("scenes.transition_pick", 7), left_click())],
        );
        assert_eq!(
            state.scene_manifest.transition_scene,
            "Worlds/level_7.aeworld"
        );

        // Click entry star on row 2 -> promotes entry_scene AND still draws trailing controls.
        let (tree_click, root_click, _) = render_with_events(
            &mut state,
            &[(scene_row_tag("scenes.entry_star", 2), left_click())],
        );
        assert_eq!(state.scene_manifest.entry_scene, "Worlds/level_2.aeworld");
        let mut remove_btns_on_click_frame = 0usize;
        tree_click.traverse_depth_first(root_click, &mut |_id, node| {
            if node.name.as_deref() == Some("SceneRemoveBtn") {
                remove_btns_on_click_frame += 1;
            }
        });
        assert_eq!(
            remove_btns_on_click_frame, 8,
            "clicking star must not drop trailing widgets on click frame"
        );

        // Move row 2 up to index 1.
        let _ = render_with_events(
            &mut state,
            &[(scene_row_tag("scenes.row_up", 2), left_click())],
        );
        assert_eq!(state.scene_manifest.scenes[1].name, "Level2");

        // Move row 1 down back to index 2.
        let _ = render_with_events(
            &mut state,
            &[(scene_row_tag("scenes.row_down", 1), left_click())],
        );
        assert_eq!(state.scene_manifest.scenes[2].name, "Level2");

        // Remove row 0.
        let _ = render_with_events(
            &mut state,
            &[(scene_row_tag("scenes.row_remove", 0), left_click())],
        );
        assert_eq!(state.scene_manifest.scenes.len(), 7);

        // Open (on existing row 1), Save, and Reload emit host actions.
        let (_, _, actions) = render_with_events(
            &mut state,
            &[
                (scene_row_tag("scenes.row_open", 1), left_click()),
                (UiTag::from_str("scenes.save").raw(), left_click()),
                (UiTag::from_str("scenes.reload").raw(), left_click()),
            ],
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            EngineUiAction::LoadSceneFromPath(p) if p.ends_with("Worlds/level_2.aeworld")
        )));
        assert!(
            actions
                .iter()
                .any(|a| matches!(a, EngineUiAction::Export(ExportUiAction::SaveSceneManifest)))
        );
        assert!(actions.iter().any(|a| matches!(
            a,
            EngineUiAction::Export(ExportUiAction::ReloadSceneManifest)
        )));
    }

    #[test]
    fn test_scenes_tab_unloaded_renders_without_disk_io_and_prompts_reload() {
        let mut state = ExportDialogState {
            project_root: std::path::PathBuf::from("/nonexistent_aeon_test_dir_12345"),
            ..Default::default()
        };
        let (tree, root, _) = render_with_events(&mut state, &[]);
        assert!(!state.scene_manifest.loaded);
        let mut saw_prompt = false;
        tree.traverse_depth_first(root, &mut |_id, node| {
            if node
                .text
                .as_deref()
                .is_some_and(|t| t.contains("not loaded yet"))
            {
                saw_prompt = true;
            }
        });
        assert!(saw_prompt);
    }
}
