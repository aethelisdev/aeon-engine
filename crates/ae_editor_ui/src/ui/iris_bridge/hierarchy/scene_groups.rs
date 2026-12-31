// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Play-mode multi-scene Hierarchy grouping view displaying collapsible per-scene sections
//! (highlighting the `ACTIVE` scene) and a dedicated `Persistent` section for
//! [`ae_plugin_api::PersistAcrossScenes`] / [`ae_plugin_api::SceneHandle::PERSISTENT`] entities.
//!
//! Strictly free of imperative `let` statements in production UI code and reuses
//! [`super::rows::render_hierarchy_row_contents`] so row icons, labels, and visibility toggles
//! share one single implementation.

use super::rows::{HIERARCHY_ROW_HEIGHT, render_hierarchy_row_contents};
use super::types::{
    HIERARCHY_TAG_SCROLLBAR_THUMB, HIERARCHY_TAG_SCROLLBAR_TRACK, HIERARCHY_TAG_VIEWPORT,
    HierarchyFilter, make_row_tag,
};
use crate::ui::iris_bridge::icons::{ICON_LAYERS, ICON_PIN, ICON_STAR};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{PersistAcrossScenes, SceneHandle, SceneMembership};
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::fmt::Write as _;

/// Returns `true` when `world` contains at least one entity marked persistent across scenes.
#[must_use]
pub fn has_persistent_entities(world: &ae_ecs::World) -> bool {
    world.iter().any(|er| {
        er.has::<PersistAcrossScenes>()
            || er
                .get_copied::<SceneMembership>()
                .is_some_and(|m| m.scene == SceneHandle::PERSISTENT)
    })
}

/// Returns `true` when the Hierarchy panel should display Play-mode scene group headers.
#[inline]
#[must_use]
pub fn should_group_by_scene(
    is_editing: bool,
    world: &ae_ecs::World,
    loaded_scenes: &[ae_scripting::SceneSummary],
) -> bool {
    !is_editing && (loaded_scenes.len() > 1 || has_persistent_entities(world))
}

fn entity_is_persistent(ent_ref: &ae_ecs::EntityRef<'_>) -> bool {
    ent_ref.has::<PersistAcrossScenes>()
        || ent_ref
            .get_copied::<SceneMembership>()
            .is_some_and(|m| m.scene == SceneHandle::PERSISTENT)
}

fn ascii_ci_contains(haystack: &str, needle: &str) -> bool {
    needle.is_empty()
        || haystack
            .as_bytes()
            .windows(needle.len())
            .any(|w| w.eq_ignore_ascii_case(needle.as_bytes()))
}

fn entity_matches_group_filter(
    ent_ref: &ae_ecs::EntityRef<'_>,
    filter: HierarchyFilter,
    query_trimmed: &str,
) -> bool {
    if ent_ref.has::<ae_ui::PauseMenuUiTag>() {
        return false;
    }
    match filter {
        HierarchyFilter::All => {}
        HierarchyFilter::Scene => {
            if ent_ref.has::<ae_plugin_api::UiCanvas>() || ent_ref.has::<ae_plugin_api::UiElement>()
            {
                return false;
            }
        }
        HierarchyFilter::Ui => {
            if !ent_ref.has::<ae_plugin_api::UiCanvas>()
                && !ent_ref.has::<ae_plugin_api::UiElement>()
            {
                return false;
            }
        }
    }
    query_trimmed.is_empty()
        || ent_ref
            .inspect::<ae_plugin_api::Name, _>(|n| ascii_ci_contains(&n.0, query_trimmed))
            .unwrap_or(false)
}

fn collect_scene_group_entities(
    world: &ae_ecs::World,
    handle: SceneHandle,
    filter: HierarchyFilter,
    search_query: &str,
    fallback_active: bool,
) -> Vec<ae_ecs::Entity> {
    world
        .iter()
        .filter(|er| {
            !entity_is_persistent(er)
                && match er.get_copied::<SceneMembership>() {
                    Some(m) => m.scene == handle,
                    None => fallback_active,
                }
                && entity_matches_group_filter(er, filter, search_query.trim())
        })
        .map(|er| er.entity())
        .collect()
}

fn collect_persistent_entities(
    world: &ae_ecs::World,
    filter: HierarchyFilter,
    search_query: &str,
) -> Vec<ae_ecs::Entity> {
    world
        .iter()
        .filter(|er| {
            entity_is_persistent(er) && entity_matches_group_filter(er, filter, search_query.trim())
        })
        .map(|er| er.entity())
        .collect()
}

fn render_group_header(
    scope: &mut UiScope<'_>,
    name: &'static str,
    icon_uv: [f32; 4],
    accent: Color,
    title: &str,
    count: usize,
    badge: Option<&'static str>,
) {
    scope.container_passive_named(
        name,
        Style::new()
            .flex_row()
            .height(22.0)
            .gap(6.0)
            .padding_insets(Insets::new(0.0, 8.0, 0.0, 8.0))
            .align_items(AlignItems::Center)
            .background(Color::rgba(accent.r, accent.g, accent.b, 0.14)),
        |hdr| {
            hdr.icon(icon_uv, accent, 14.0);
            hdr.colored_label(accent, title);
            hdr.when_some(badge, |b, text| {
                b.container_passive_named(
                    "SceneGroupActiveBadge",
                    Style::new()
                        .padding_insets(Insets::new(1.0, 5.0, 1.0, 5.0))
                        .border_radius(3.0)
                        .background(Color::rgba(accent.r, accent.g, accent.b, 0.28)),
                    |pill| {
                        pill.label_styled_passive(
                            "SceneGroupActiveBadgeTxt",
                            text,
                            9.5,
                            accent,
                            TextAlign::Center,
                            Style::new().flex_shrink(0.0),
                        );
                    },
                );
            });
            hdr.empty_box_passive_named("SceneGroupSpacer", Style::new().flex_grow(1.0));
            hdr.text_colored_fmt::<16, _>(hdr.theme().text_muted, |b| {
                _ = write!(b, "({count})");
            });
        },
    );
}

fn render_group_entity_rows(
    body: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entities: &[ae_ecs::Entity],
    selected_entity: Option<ae_ecs::Entity>,
    row_offset: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    for (local_idx, &entity) in entities.iter().enumerate() {
        if body
            .container_tagged_resp(
                "HierarchyEntityRow",
                Style::new()
                    .flex_row()
                    .height(HIERARCHY_ROW_HEIGHT)
                    .gap(4.0)
                    .padding_insets(Insets::new(0.0, 6.0, 0.0, 18.0))
                    .align_items(AlignItems::Center)
                    .background(if selected_entity == Some(entity) {
                        Color::rgba(0.0, 0.45, 0.55, 0.35)
                    } else if local_idx % 2 == 0 {
                        Color::rgba(0.045, 0.050, 0.065, 0.70)
                    } else {
                        Color::rgba(0.080, 0.090, 0.120, 0.90)
                    }),
                WidgetRole::Default,
                make_row_tag(row_offset + local_idx),
                |row_s| {
                    render_hierarchy_row_contents(
                        row_s,
                        world,
                        entity,
                        row_offset + local_idx,
                        selected_entity == Some(entity),
                        action_bus,
                    );
                },
            )
            .clicked()
        {
            action_bus.emit(EngineUiAction::SelectEntity(Some(entity)));
        }
    }
}

fn render_scene_group_body(
    grp: &mut UiScope<'_>,
    world: &ae_ecs::World,
    scene: &ae_scripting::SceneSummary,
    entities: &[ae_ecs::Entity],
    selected_entity: Option<ae_ecs::Entity>,
    row_offset: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_group_header(
        grp,
        if scene.is_active {
            "HierarchySceneGroupActive"
        } else {
            "HierarchySceneGroup"
        },
        if scene.is_active {
            ICON_STAR
        } else {
            ICON_LAYERS
        },
        if scene.is_active {
            Color::rgba(0.0, 0.90, 1.0, 1.0)
        } else {
            Color::rgba(0.72, 0.78, 0.90, 1.0)
        },
        scene.name.as_str(),
        entities.len(),
        scene.is_active.then_some("ACTIVE"),
    );
    render_group_entity_rows(
        grp,
        world,
        entities,
        selected_entity,
        row_offset,
        action_bus,
    );
}

fn render_persistent_group_body(
    grp: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entities: &[ae_ecs::Entity],
    selected_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_group_header(
        grp,
        "HierarchySceneGroupPersistent",
        ICON_PIN,
        Color::rgba(0.98, 0.72, 0.16, 1.0),
        "Persistent",
        entities.len(),
        None,
    );
    render_group_entity_rows(grp, world, entities, selected_entity, 900_000, action_bus);
}

#[derive(Clone, Copy)]
struct SceneGroupViewCtx<'a> {
    world: &'a ae_ecs::World,
    filter: HierarchyFilter,
    search_query: &'a str,
    selected_entity: Option<ae_ecs::Entity>,
}

fn render_one_scene_group(
    col: &mut UiScope<'_>,
    ctx: SceneGroupViewCtx<'_>,
    scene: &ae_scripting::SceneSummary,
    row_offset: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.with_id(scene.handle.0, |grp| {
        render_scene_group_body(
            grp,
            ctx.world,
            scene,
            &collect_scene_group_entities(
                ctx.world,
                scene.handle,
                ctx.filter,
                ctx.search_query,
                scene.is_active,
            ),
            ctx.selected_entity,
            row_offset,
            action_bus,
        );
    });
}

/// Renders the Play-mode grouped Hierarchy body (`Active` scene highlighted + other loaded scenes
/// + `Persistent` section) and returns total displayed entity row count.
pub fn build_grouped_hierarchy_rows(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    loaded_scenes: &[ae_scripting::SceneSummary],
    search_query: &str,
    filter: HierarchyFilter,
    selected_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
) -> usize {
    scope.scroll_area(
        "HierarchyGroupedScroll",
        HIERARCHY_TAG_VIEWPORT.raw(),
        Some((
            HIERARCHY_TAG_SCROLLBAR_TRACK.raw(),
            HIERARCHY_TAG_SCROLLBAR_THUMB.raw(),
        )),
        |col| {
            for (scene_idx, scene) in loaded_scenes.iter().enumerate() {
                render_one_scene_group(
                    col,
                    SceneGroupViewCtx {
                        world,
                        filter,
                        search_query,
                        selected_entity,
                    },
                    scene,
                    scene_idx.saturating_mul(10_000),
                    action_bus,
                );
            }
            col.when(has_persistent_entities(world), |p| {
                render_persistent_group_body(
                    p,
                    world,
                    &collect_persistent_entities(world, filter, search_query),
                    selected_entity,
                    action_bus,
                );
            });
        },
    );
    world.len() as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_grouped_hierarchy_renders_active_secondary_and_persistent_sections() {
        let mut world = ae_ecs::World::new();
        let _gm = world.spawn((
            ae_plugin_api::Name("GameManager".to_owned()),
            PersistAcrossScenes::default(),
            SceneMembership {
                scene: SceneHandle::PERSISTENT,
            },
        ));
        let _hero = world.spawn((
            ae_plugin_api::Name("Hero".to_owned()),
            SceneMembership {
                scene: SceneHandle(2),
            },
        ));
        let _hud = world.spawn((
            ae_plugin_api::Name("HudOverlay".to_owned()),
            SceneMembership {
                scene: SceneHandle(3),
            },
        ));
        let scenes = vec![
            ae_scripting::SceneSummary {
                handle: SceneHandle(2),
                name: "Episode1".to_owned(),
                path: "Worlds/ep1.aeworld".to_owned(),
                is_2d: false,
                is_active: true,
                entity_count: 1,
            },
            ae_scripting::SceneSummary {
                handle: SceneHandle(3),
                name: "HudScene".to_owned(),
                path: "Worlds/hud.aeworld".to_owned(),
                is_2d: true,
                is_active: false,
                entity_count: 1,
            },
        ];

        assert!(!should_group_by_scene(true, &world, &scenes));
        assert!(should_group_by_scene(false, &world, &scenes));

        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut tree, root);
            let _ = build_grouped_hierarchy_rows(
                &mut scope,
                &world,
                &scenes,
                "",
                HierarchyFilter::All,
                None,
                &mut bus,
            );
        }

        let mut active_hdr = 0usize;
        let mut secondary_hdr = 0usize;
        let mut persistent_hdr = 0usize;
        let mut rows = 0usize;
        tree.traverse_depth_first(root, &mut |_id, node| match node.name.as_deref() {
            Some("HierarchySceneGroupActive") => active_hdr += 1,
            Some("HierarchySceneGroup") => secondary_hdr += 1,
            Some("HierarchySceneGroupPersistent") => persistent_hdr += 1,
            Some("HierarchyEntityRow") => rows += 1,
            _ => {}
        });
        assert_eq!(active_hdr, 1);
        assert_eq!(secondary_hdr, 1);
        assert_eq!(persistent_hdr, 1);
        assert_eq!(rows, 3);
    }
}
