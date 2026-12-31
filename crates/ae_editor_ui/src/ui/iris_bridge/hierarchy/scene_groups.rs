// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Play-mode multi-scene Hierarchy grouping view displaying collapsible per-scene sections
//! (highlighting the `ACTIVE` scene), a fallback `Unlisted` section for orphan handles, and a
//! dedicated `Persistent` section for [`ae_plugin_api::PersistAcrossScenes`] /
//! [`ae_plugin_api::SceneHandle::PERSISTENT`] entities.
//!
//! Performs a single `world.iter()` pass per frame reusing [`SceneGroupsScratch`], shares filter,
//! color, row content, and context menu helpers with [`super::rows`], supports zero-allocation
//! Unicode case-insensitive search, preserves parent/child tree indentation within each group,
//! stays strictly free of imperative `let` statements, and keeps nesting `<= 16` spaces.

use super::rows::{
    HIERARCHY_ROW_EVEN_BG, HIERARCHY_ROW_HEIGHT, HIERARCHY_ROW_ODD_BG, HIERARCHY_ROW_SELECTED_BG,
    entity_matches_filter, render_hierarchy_row_contents, render_row_context_menu,
};
use super::types::{
    HIERARCHY_TAG_SCROLLBAR_THUMB, HIERARCHY_TAG_SCROLLBAR_TRACK, HIERARCHY_TAG_VIEWPORT,
    HierarchyFilter, SceneGroupsScratch, make_row_tag,
};
use crate::ui::iris_bridge::icons::{
    ICON_ARROW_RIGHT, ICON_CHEVRON_DOWN, ICON_LAYERS, ICON_PIN, ICON_STAR,
};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{PersistAcrossScenes, SceneHandle, SceneMembership};
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::collections::BTreeSet;
use std::fmt::Write as _;

const PERSISTENT_GROUP_KEY: u64 = SceneHandle::PERSISTENT.0;
const UNLISTED_GROUP_KEY: u64 = u64::MAX;
const MAX_TREE_DEPTH: usize = 64;

fn scene_group_header_tag(key: u64) -> u64 {
    UiTag::from_str("ae.hierarchy.scene_group")
        .indexed(key)
        .raw()
}

fn entity_is_persistent(ent_ref: &ae_ecs::EntityRef<'_>) -> bool {
    ent_ref.has::<PersistAcrossScenes>()
        || ent_ref
            .get_copied::<SceneMembership>()
            .is_some_and(|m| m.scene == SceneHandle::PERSISTENT)
}

/// Returns `true` when `world` contains at least one entity marked persistent across scenes.
#[must_use]
pub fn has_persistent_entities(world: &ae_ecs::World) -> bool {
    world.iter().any(|er| entity_is_persistent(&er))
}

/// Returns `true` when the Hierarchy panel should display Play-mode scene group headers.
///
/// Never activates when `loaded_scenes` is empty so normal entities can never disappear.
#[inline]
#[must_use]
pub fn should_group_by_scene(
    is_editing: bool,
    world: &ae_ecs::World,
    loaded_scenes: &[ae_scripting::SceneSummary],
) -> bool {
    !is_editing
        && !loaded_scenes.is_empty()
        && (loaded_scenes.len() > 1 || has_persistent_entities(world))
}

fn char_matches_unicode_ci(a: char, b: char) -> bool {
    a.to_lowercase()
        .filter(|&c| c != '\u{307}')
        .eq(b.to_lowercase().filter(|&c| c != '\u{307}'))
}

fn unicode_ci_starts_with(haystack: &str, needle: &str) -> bool {
    needle.chars().count() <= haystack.chars().count()
        && haystack
            .chars()
            .zip(needle.chars())
            .all(|(h, n)| char_matches_unicode_ci(h, n))
}

fn unicode_ci_contains(haystack: &str, needle: &str) -> bool {
    needle.is_empty()
        || haystack
            .char_indices()
            .any(|(byte_idx, _)| unicode_ci_starts_with(&haystack[byte_idx..], needle))
}

fn entity_matches_group_filter(
    ent_ref: &ae_ecs::EntityRef<'_>,
    filter: HierarchyFilter,
    query_trimmed: &str,
) -> bool {
    !ent_ref.has::<ae_ui::PauseMenuUiTag>()
        && entity_matches_filter(filter, ent_ref)
        && (query_trimmed.is_empty()
            || ent_ref
                .inspect::<ae_plugin_api::Name, _>(|n| unicode_ci_contains(&n.0, query_trimmed))
                .unwrap_or(false))
}

fn insert_entity_into_bucket(
    er: &ae_ecs::EntityRef<'_>,
    loaded_scenes: &[ae_scripting::SceneSummary],
    scratch: &mut SceneGroupsScratch,
) {
    if entity_is_persistent(er) {
        scratch.persistent.push(er.entity());
        return;
    }
    match er.get_copied::<SceneMembership>() {
        Some(m) => match loaded_scenes.iter().position(|s| s.handle == m.scene) {
            Some(idx) => scratch.buckets[idx].push(er.entity()),
            None => scratch.unlisted.push(er.entity()),
        },
        None => scratch.buckets[loaded_scenes.iter().position(|s| s.is_active).unwrap_or(0)]
            .push(er.entity()),
    }
}

fn populate_groups_single_pass(
    world: &ae_ecs::World,
    loaded_scenes: &[ae_scripting::SceneSummary],
    filter: HierarchyFilter,
    query_trimmed: &str,
    scratch: &mut SceneGroupsScratch,
) -> usize {
    scratch.persistent.clear();
    scratch.unlisted.clear();
    scratch.next_row_idx = 0;
    if scratch.buckets.len() < loaded_scenes.len() {
        scratch.buckets.resize_with(loaded_scenes.len(), Vec::new);
    }
    scratch.buckets.iter_mut().for_each(Vec::clear);
    world.iter().for_each(|er| {
        if entity_matches_group_filter(&er, filter, query_trimmed) {
            insert_entity_into_bucket(&er, loaded_scenes, scratch);
        }
    });
    scratch.total_matched = scratch.persistent.len()
        + scratch.unlisted.len()
        + scratch
            .buckets
            .iter()
            .take(loaded_scenes.len())
            .map(Vec::len)
            .sum::<usize>();
    scratch.total_matched
}

fn entity_parent_in_group(
    world: &ae_ecs::World,
    group_entities: &[ae_ecs::Entity],
    entity: ae_ecs::Entity,
) -> Option<ae_ecs::Entity> {
    world
        .get_copied::<ae_plugin_api::Parent>(entity)
        .ok()
        .map(|p| p.0)
        .filter(|p| group_entities.contains(p))
}

fn push_dfs_subtree(
    world: &ae_ecs::World,
    group_entities: &[ae_ecs::Entity],
    entity: ae_ecs::Entity,
    depth: usize,
    visited: &mut Vec<u64>,
    out: &mut Vec<(ae_ecs::Entity, usize)>,
) {
    if depth >= MAX_TREE_DEPTH || visited.contains(&entity.to_bits().get()) {
        return;
    }
    visited.push(entity.to_bits().get());
    out.push((entity, depth));
    for &candidate in group_entities {
        if entity_parent_in_group(world, group_entities, candidate) == Some(entity) {
            push_dfs_subtree(world, group_entities, candidate, depth + 1, visited, out);
        }
    }
}

fn fill_group_dfs_rows(
    world: &ae_ecs::World,
    group_entities: &[ae_ecs::Entity],
    visited: &mut Vec<u64>,
    out: &mut Vec<(ae_ecs::Entity, usize)>,
) {
    visited.clear();
    out.clear();
    for &entity in group_entities {
        if entity_parent_in_group(world, group_entities, entity).is_none() {
            push_dfs_subtree(world, group_entities, entity, 0, visited, out);
        }
    }
    // Emit any remaining members belonging to a parent cycle so nothing is ever hidden.
    for &entity in group_entities {
        push_dfs_subtree(world, group_entities, entity, 0, visited, out);
    }
}

struct GroupHeaderSpec<'a> {
    key: u64,
    name: &'static str,
    icon_uv: [f32; 4],
    accent: Color,
    title: &'a str,
    count: usize,
    badge: Option<&'static str>,
    is_collapsed: bool,
}

fn render_active_badge(hdr: &mut UiScope<'_>, accent: Color, text: &'static str) {
    hdr.container_passive_named(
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
}

fn render_header_contents(hdr: &mut UiScope<'_>, spec: &GroupHeaderSpec<'_>) {
    hdr.icon(
        if spec.is_collapsed {
            ICON_ARROW_RIGHT
        } else {
            ICON_CHEVRON_DOWN
        },
        spec.accent,
        12.0,
    );
    hdr.icon(spec.icon_uv, spec.accent, 14.0);
    hdr.colored_label(spec.accent, spec.title);
    hdr.when_some(spec.badge, |b, text| {
        render_active_badge(b, spec.accent, text);
    });
    hdr.empty_box_passive_named("SceneGroupSpacer", Style::new().flex_grow(1.0));
    hdr.text_colored_fmt::<16, _>(hdr.theme().text_muted, |b| {
        _ = write!(b, "({})", spec.count);
    });
}

fn group_header_style(accent: Color) -> Style {
    Style::new()
        .flex_row()
        .height(22.0)
        .gap(6.0)
        .padding_insets(Insets::new(0.0, 8.0, 0.0, 8.0))
        .align_items(AlignItems::Center)
        .background(Color::rgba(accent.r, accent.g, accent.b, 0.14))
}

fn entity_row_style(depth: usize, row_idx: usize, is_selected: bool) -> Style {
    Style::new()
        .flex_row()
        .height(HIERARCHY_ROW_HEIGHT)
        .gap(4.0)
        .padding_insets(Insets::new(0.0, 6.0, 0.0, 18.0 + (depth as f32) * 14.0))
        .align_items(AlignItems::Center)
        .background(if is_selected {
            HIERARCHY_ROW_SELECTED_BG
        } else if row_idx % 2 == 0 {
            HIERARCHY_ROW_EVEN_BG
        } else {
            HIERARCHY_ROW_ODD_BG
        })
}

fn render_group_header(
    scope: &mut UiScope<'_>,
    spec: &GroupHeaderSpec<'_>,
    collapsed: &mut BTreeSet<u64>,
) {
    if scope
        .container_tagged_resp(
            spec.name,
            group_header_style(spec.accent),
            WidgetRole::Button,
            scene_group_header_tag(spec.key),
            |hdr| render_header_contents(hdr, spec),
        )
        .clicked()
        && !collapsed.remove(&spec.key)
    {
        collapsed.insert(spec.key);
    }
}

fn handle_entity_row_resp(
    body: &mut UiScope<'_>,
    resp: WidgetResponse,
    entity: ae_ecs::Entity,
    row_idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    if resp.clicked() || resp.secondary_clicked() {
        action_bus.emit(EngineUiAction::SelectEntity(Some(entity)));
    }
    body.context_menu_for_tag(
        UiTag(make_row_tag(row_idx)),
        resp.secondary_clicked(),
        resp.pointer_pos,
        |menu| render_row_context_menu(menu, entity, action_bus),
    );
}

fn render_one_entity_row(
    body: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    depth: usize,
    row_idx: usize,
    is_selected: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    Some(body.container_tagged_resp(
        "HierarchyEntityRow",
        entity_row_style(depth, row_idx, is_selected),
        WidgetRole::Default,
        make_row_tag(row_idx),
        |row_s| {
            render_hierarchy_row_contents(row_s, world, entity, row_idx, is_selected, action_bus)
        },
    ))
    .into_iter()
    .for_each(|resp| handle_entity_row_resp(body, resp, entity, row_idx, action_bus));
}

fn render_group_rows(
    grp: &mut UiScope<'_>,
    world: &ae_ecs::World,
    rows: &[(ae_ecs::Entity, usize)],
    selected_entity: Option<ae_ecs::Entity>,
    next_row_idx: &mut usize,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    for &(entity, depth) in rows {
        render_one_entity_row(
            grp,
            world,
            entity,
            depth,
            *next_row_idx,
            selected_entity == Some(entity),
            action_bus,
        );
        *next_row_idx = next_row_idx.wrapping_add(1);
    }
}

struct GroupDrawCtx<'a> {
    world: &'a ae_ecs::World,
    selected_entity: Option<ae_ecs::Entity>,
    collapsed: &'a mut BTreeSet<u64>,
    visited: &'a mut Vec<u64>,
    tree_rows: &'a mut Vec<(ae_ecs::Entity, usize)>,
    next_row_idx: &'a mut usize,
}

fn render_collapsible_group(
    col: &mut UiScope<'_>,
    spec: GroupHeaderSpec<'_>,
    entities: &[ae_ecs::Entity],
    ctx: &mut GroupDrawCtx<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    col.with_id(spec.key, |grp| {
        render_group_header(grp, &spec, ctx.collapsed);
        if spec.is_collapsed {
            return;
        }
        fill_group_dfs_rows(ctx.world, entities, ctx.visited, ctx.tree_rows);
        render_group_rows(
            grp,
            ctx.world,
            ctx.tree_rows,
            ctx.selected_entity,
            ctx.next_row_idx,
            action_bus,
        );
    });
}

fn scene_header_spec<'a>(
    scene: &'a ae_scripting::SceneSummary,
    count: usize,
    is_collapsed: bool,
) -> GroupHeaderSpec<'a> {
    GroupHeaderSpec {
        key: scene.handle.0,
        name: if scene.is_active {
            "HierarchySceneGroupActive"
        } else {
            "HierarchySceneGroup"
        },
        icon_uv: if scene.is_active {
            ICON_STAR
        } else {
            ICON_LAYERS
        },
        accent: if scene.is_active {
            Color::rgba(0.0, 0.90, 1.0, 1.0)
        } else {
            Color::rgba(0.72, 0.78, 0.90, 1.0)
        },
        title: scene.name.as_str(),
        count,
        badge: scene.is_active.then_some("ACTIVE"),
        is_collapsed,
    }
}

fn render_all_groups(
    col: &mut UiScope<'_>,
    world: &ae_ecs::World,
    loaded_scenes: &[ae_scripting::SceneSummary],
    selected_entity: Option<ae_ecs::Entity>,
    collapsed: &mut BTreeSet<u64>,
    scratch: &mut SceneGroupsScratch,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    for (idx, scene) in loaded_scenes.iter().enumerate() {
        render_collapsible_group(
            col,
            scene_header_spec(
                scene,
                scratch.buckets[idx].len(),
                collapsed.contains(&scene.handle.0),
            ),
            &scratch.buckets[idx],
            &mut GroupDrawCtx {
                world,
                selected_entity,
                collapsed,
                visited: &mut scratch.dfs_stack,
                tree_rows: &mut scratch.tree_rows,
                next_row_idx: &mut scratch.next_row_idx,
            },
            action_bus,
        );
    }
    if !scratch.unlisted.is_empty() {
        render_collapsible_group(
            col,
            GroupHeaderSpec {
                key: UNLISTED_GROUP_KEY,
                name: "HierarchySceneGroupUnlisted",
                icon_uv: ICON_LAYERS,
                accent: Color::rgba(0.85, 0.62, 0.45, 1.0),
                title: "Unlisted",
                count: scratch.unlisted.len(),
                badge: None,
                is_collapsed: collapsed.contains(&UNLISTED_GROUP_KEY),
            },
            &scratch.unlisted,
            &mut GroupDrawCtx {
                world,
                selected_entity,
                collapsed,
                visited: &mut scratch.dfs_stack,
                tree_rows: &mut scratch.tree_rows,
                next_row_idx: &mut scratch.next_row_idx,
            },
            action_bus,
        );
    }
    if !scratch.persistent.is_empty() {
        render_collapsible_group(
            col,
            GroupHeaderSpec {
                key: PERSISTENT_GROUP_KEY,
                name: "HierarchySceneGroupPersistent",
                icon_uv: ICON_PIN,
                accent: Color::rgba(0.98, 0.72, 0.16, 1.0),
                title: "Persistent",
                count: scratch.persistent.len(),
                badge: None,
                is_collapsed: collapsed.contains(&PERSISTENT_GROUP_KEY),
            },
            &scratch.persistent,
            &mut GroupDrawCtx {
                world,
                selected_entity,
                collapsed,
                visited: &mut scratch.dfs_stack,
                tree_rows: &mut scratch.tree_rows,
                next_row_idx: &mut scratch.next_row_idx,
            },
            action_bus,
        );
    }
}

/// Parameters controlling Play-mode grouped Hierarchy rendering.
pub struct GroupedHierarchyParams<'a> {
    /// Loaded runtime scene summaries ordered by handle.
    pub loaded_scenes: &'a [ae_scripting::SceneSummary],
    /// Current search bar query string.
    pub search_query: &'a str,
    /// Active domain filter (`All` / `Scene` / `Ui`).
    pub filter: HierarchyFilter,
    /// Currently selected entity, if any.
    pub selected_entity: Option<ae_ecs::Entity>,
    /// Set of collapsed scene group keys owned by `HierarchyPanelState`.
    pub collapsed: &'a mut BTreeSet<u64>,
    /// Reused single-pass grouping scratch buffers owned by `HierarchyPanelState`.
    pub scratch: &'a mut SceneGroupsScratch,
}

/// Renders the Play-mode grouped Hierarchy body (`Active` scene highlighted + secondary scenes +
/// `Unlisted` + `Persistent`) and returns the exact filtered entity count for the footer.
pub fn build_grouped_hierarchy_rows(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    params: GroupedHierarchyParams<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
) -> usize {
    populate_groups_single_pass(
        world,
        params.loaded_scenes,
        params.filter,
        params.search_query.trim(),
        params.scratch,
    );
    scope.scroll_area(
        "HierarchyGroupedScroll",
        HIERARCHY_TAG_VIEWPORT.raw(),
        Some((
            HIERARCHY_TAG_SCROLLBAR_TRACK.raw(),
            HIERARCHY_TAG_SCROLLBAR_THUMB.raw(),
        )),
        |col| {
            render_all_groups(
                col,
                world,
                params.loaded_scenes,
                params.selected_entity,
                params.collapsed,
                params.scratch,
                action_bus,
            );
        },
    );
    params.scratch.total_matched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_scenes() -> Vec<ae_scripting::SceneSummary> {
        vec![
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
        ]
    }

    #[test]
    fn test_grouped_hierarchy_empty_loaded_scenes_never_hides_entities() {
        let mut world = ae_ecs::World::new();
        let _gm = world.spawn((
            ae_plugin_api::Name("GameManager".to_owned()),
            PersistAcrossScenes::default(),
        ));
        let _hero = world.spawn((ae_plugin_api::Name("Hero".to_owned()),));
        assert!(!should_group_by_scene(false, &world, &[]));
        assert!(should_group_by_scene(false, &world, &sample_scenes()));
        assert!(!should_group_by_scene(true, &world, &sample_scenes()));
    }

    #[test]
    fn test_grouped_hierarchy_sections_filters_turkish_search_and_collapse() {
        let mut world = ae_ecs::World::new();
        let _gm = world.spawn((
            ae_plugin_api::Name("ŞehirYöneticisi".to_owned()),
            PersistAcrossScenes::default(),
            SceneMembership {
                scene: SceneHandle::PERSISTENT,
            },
        ));
        let hero = world.spawn((
            ae_plugin_api::Name("İstanbulKahraman".to_owned()),
            SceneMembership {
                scene: SceneHandle(2),
            },
        ));
        let _weapon = world.spawn((
            ae_plugin_api::Name("Kılıç".to_owned()),
            ae_plugin_api::Parent(hero),
            SceneMembership {
                scene: SceneHandle(2),
            },
        ));
        let _hud = world.spawn((
            ae_plugin_api::Name("HudOverlay".to_owned()),
            ae_plugin_api::UiCanvas::default(),
            SceneMembership {
                scene: SceneHandle(3),
            },
        ));
        let _orphan = world.spawn((
            ae_plugin_api::Name("Orphan".to_owned()),
            SceneMembership {
                scene: SceneHandle(99),
            },
        ));
        let _hidden_pause = world.spawn((
            ae_plugin_api::Name("Pause".to_owned()),
            ae_ui::PauseMenuUiTag,
            SceneMembership {
                scene: SceneHandle(2),
            },
        ));

        let scenes = sample_scenes();
        let mut collapsed = BTreeSet::new();
        let mut scratch = SceneGroupsScratch::default();
        let mut bus = ActionBus::new();

        // Populate once before first draw (matches how frame loop warms scratch).
        let total =
            populate_groups_single_pass(&world, &scenes, HierarchyFilter::All, "", &mut scratch);
        assert_eq!(
            total, 5,
            "PauseMenuUiTag must be excluded from footer count"
        );

        // Full tree renders active + secondary + unlisted + persistent + 5 rows.
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tree, root);
            let _ = build_grouped_hierarchy_rows(
                &mut scope,
                &world,
                GroupedHierarchyParams {
                    loaded_scenes: &scenes,
                    search_query: "",
                    filter: HierarchyFilter::All,
                    selected_entity: None,
                    collapsed: &mut collapsed,
                    scratch: &mut scratch,
                },
                &mut bus,
            );
        }
        let mut active_hdr = 0usize;
        let mut secondary_hdr = 0usize;
        let mut unlisted_hdr = 0usize;
        let mut persistent_hdr = 0usize;
        let mut rows = 0usize;
        tree.traverse_depth_first(root, &mut |_id, node| match node.name.as_deref() {
            Some("HierarchySceneGroupActive") => active_hdr += 1,
            Some("HierarchySceneGroup") => secondary_hdr += 1,
            Some("HierarchySceneGroupUnlisted") => unlisted_hdr += 1,
            Some("HierarchySceneGroupPersistent") => persistent_hdr += 1,
            Some("HierarchyEntityRow") => rows += 1,
            _ => {}
        });
        assert_eq!(
            (active_hdr, secondary_hdr, unlisted_hdr, persistent_hdr),
            (1, 1, 1, 1)
        );
        assert_eq!(rows, 5);

        // Turkish Unicode case-insensitive search ("şehir" matches "ŞehirYöneticisi", "istanbul" matches "İstanbulKahraman").
        let turk_city = populate_groups_single_pass(
            &world,
            &scenes,
            HierarchyFilter::All,
            "şehir",
            &mut scratch,
        );
        assert_eq!(turk_city, 1);
        let turk_ist = populate_groups_single_pass(
            &world,
            &scenes,
            HierarchyFilter::All,
            "istanbul",
            &mut scratch,
        );
        assert_eq!(turk_ist, 1);
        let ui_only =
            populate_groups_single_pass(&world, &scenes, HierarchyFilter::Ui, "", &mut scratch);
        assert_eq!(ui_only, 1);

        // Clicking header toggles collapse state.
        let left_click = || InteractionEvent::Click {
            button: MouseButton::Left,
        };
        let events = [(scene_group_header_tag(2), left_click())];
        let _ =
            populate_groups_single_pass(&world, &scenes, HierarchyFilter::All, "", &mut scratch);
        let mut tree2 = UiTree::new();
        let root2 = tree2.create_root().expect("root2");
        {
            let mut scope = UiScope::with_tagged_interactions(&mut tree2, root2, &events, None);
            let _ = build_grouped_hierarchy_rows(
                &mut scope,
                &world,
                GroupedHierarchyParams {
                    loaded_scenes: &scenes,
                    search_query: "",
                    filter: HierarchyFilter::All,
                    selected_entity: None,
                    collapsed: &mut collapsed,
                    scratch: &mut scratch,
                },
                &mut bus,
            );
        }
        assert!(
            collapsed.contains(&2),
            "clicking scene header must collapse group"
        );

        // Re-render while collapsed -> Episode1's 2 rows are hidden.
        let mut tree3 = UiTree::new();
        let root3 = tree3.create_root().expect("root3");
        {
            let mut scope = UiScope::new(&mut tree3, root3);
            let _ = build_grouped_hierarchy_rows(
                &mut scope,
                &world,
                GroupedHierarchyParams {
                    loaded_scenes: &scenes,
                    search_query: "",
                    filter: HierarchyFilter::All,
                    selected_entity: None,
                    collapsed: &mut collapsed,
                    scratch: &mut scratch,
                },
                &mut bus,
            );
        }
        let mut collapsed_rows = 0usize;
        tree3.traverse_depth_first(root3, &mut |_id, node| {
            if node.name.as_deref() == Some("HierarchyEntityRow") {
                collapsed_rows += 1;
            }
        });
        assert_eq!(collapsed_rows, 3);

        // Clicking first visible row (HudOverlay in group 3) selects it.
        let row_events = [(make_row_tag(0), left_click())];
        let mut tree4 = UiTree::new();
        let root4 = tree4.create_root().expect("root4");
        {
            let mut scope = UiScope::with_tagged_interactions(&mut tree4, root4, &row_events, None);
            let _ = build_grouped_hierarchy_rows(
                &mut scope,
                &world,
                GroupedHierarchyParams {
                    loaded_scenes: &scenes,
                    search_query: "",
                    filter: HierarchyFilter::All,
                    selected_entity: None,
                    collapsed: &mut collapsed,
                    scratch: &mut scratch,
                },
                &mut bus,
            );
        }
        assert!(
            bus.drain()
                .any(|a| matches!(a, EngineUiAction::SelectEntity(Some(_))))
        );
    }
}
