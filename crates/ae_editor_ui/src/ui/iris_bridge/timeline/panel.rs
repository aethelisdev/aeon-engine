// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animation Timeline Studio Root Panel Builder
//!
//! Orchestrates panel container instantiation, responsive empty-state placeholder cards,
//! and child transport, ruler, scrubber, and dope sheet lanes using 100% pure zero-`let`
//! declarative [`UiScope`] composition and direct [`ActionBus`] emission.

use super::curve_editor::build_fcurve_editor_view;
use super::lanes::{
    build_dope_sheet_lanes, build_shared_authoring_lanes, refresh_lanes_playhead_live,
};
use super::ruler::{build_ruler_and_scrubber, refresh_scrubber_live};
use super::sprite_strip::{build_sprite_2d_strip_view, build_timeline_selection_inspector};
use super::transport::{
    build_studio_sub_toolbar, build_transport_toolbar, update_time_readout_live,
};
use super::types::{
    TIMELINE_TAG_PANEL_ROOT, TimelineClipCache, TimelinePanelState, TimelineViewMode,
    studio_structural_hash, timeline_live_hash, timeline_structural_hash,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::panel_registry::EditorPanelContext;
use crate::ui::types::EngineUiAction;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

fn refresh_timeline_selected(
    scope: &mut UiScope<'_>,
    state: &TimelinePanelState,
    ctx: &mut EditorPanelContext<'_>,
) {
    ctx.data
        .editor_state
        .primary_selected()
        .and_then(|ent| {
            ctx.data
                .world
                .inspect::<ae_animation::AnimationPlayer, _>(ent, |player| {
                    refresh_timeline_with_player(scope, state, ctx, Some(ent), Some(player));
                })
                .ok()
        })
        .unwrap_or_else(|| {
            refresh_timeline_with_player(
                scope,
                state,
                ctx,
                ctx.data.editor_state.primary_selected(),
                None,
            );
        });
}

fn draw_studio_for_entity(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    world: &ae_ecs::World,
    selected_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) -> f32 {
    selected_entity
        .and_then(|ent| {
            world
                .inspect::<ae_animation::AnimationPlayer, _>(ent, |player| {
                    draw_studio_with_player(
                        scope,
                        state,
                        world,
                        Some(ent),
                        Some(player),
                        action_bus,
                        notifier,
                    )
                })
                .ok()
        })
        .unwrap_or_else(|| {
            draw_studio_with_player(
                scope,
                state,
                world,
                selected_entity,
                None,
                action_bus,
                notifier,
            )
        })
}

impl TimelinePanelState {
    /// Draws the Animation Timeline Studio panel directly using typed timeline state and workbench context.
    pub(crate) fn draw_panel(&mut self, scope: &mut UiScope<'_>, ctx: &mut EditorPanelContext<'_>) {
        build_timeline_studio_panel(
            scope,
            self,
            ctx.data.world,
            ctx.data.editor_state.primary_selected(),
            ctx.action_bus,
            ctx.notifier,
        );
    }

    /// Streams 60 FPS playhead, scrubber, and time readout updates in place during `InPlaceRefresh`
    /// via [`EditorPanelContext::sync_live_revision`], triggering granular rebuilds on structural edits.
    pub(crate) fn refresh_panel(
        &mut self,
        scope: &mut UiScope<'_>,
        ctx: &mut EditorPanelContext<'_>,
    ) {
        refresh_timeline_selected(scope, self, ctx);
    }
}

/// Builds the complete Faz 9 Timeline Studio docked panel across `DopeSheet`, `FCurve`, and
/// `Sprite2D` sub-views cleanly without production `let` statements.
pub fn build_timeline_studio_panel(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    world: &ae_ecs::World,
    selected_entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) -> f32 {
    state.selected_entity = selected_entity;
    state.clip_duration =
        draw_studio_for_entity(scope, state, world, selected_entity, action_bus, notifier);
    state.clip_duration
}

fn draw_studio_with_player(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    world: &ae_ecs::World,
    entity: Option<ae_ecs::Entity>,
    player: Option<&ae_animation::AnimationPlayer>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) -> f32 {
    scope.record_retained_revision(
        TIMELINE_TAG_PANEL_ROOT,
        studio_structural_hash(state, entity, player, has_entity_animator(world, entity)),
        timeline_live_hash(player),
    );
    match (entity, player) {
        (Some(ent), Some(p)) => build_studio_active_timeline(
            scope,
            state,
            ent,
            p,
            p.current_clip
                .as_ref()
                .map_or(state.clip_asset.duration_secs.max(0.1), |c| {
                    c.duration.max(0.1)
                }),
            action_bus,
            notifier,
        ),
        (ent_opt, None)
            if state.view_mode != TimelineViewMode::DopeSheet
                || has_entity_animator(world, ent_opt) =>
        {
            build_studio_authoring_fallback(
                scope,
                state,
                ent_opt,
                state.clip_asset.duration_secs.max(0.1),
                action_bus,
                notifier,
            )
        }
        (None, _) => {
            state.cache.sync(None);
            build_studio_sub_toolbar(
                scope,
                state,
                state.clip_asset.duration_secs.max(0.1),
                action_bus,
                notifier,
            );
            render_empty_placeholder(scope);
            0.0
        }
        (Some(ent), None) => {
            state.cache.sync(None);
            build_studio_sub_toolbar(
                scope,
                state,
                state.clip_asset.duration_secs.max(0.1),
                action_bus,
                notifier,
            );
            render_missing_player_card(scope, ent, action_bus);
            0.0
        }
    }
}

fn has_entity_animator(world: &ae_ecs::World, entity: Option<ae_ecs::Entity>) -> bool {
    entity.is_some_and(|e| world.get_cloned::<ae_plugin_api::Animator>(e).is_ok())
}

struct ActiveTimelinePlayer<'a> {
    entity: ae_ecs::Entity,
    player: &'a ae_animation::AnimationPlayer,
}

fn build_studio_active_timeline(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    entity: ae_ecs::Entity,
    player: &ae_animation::AnimationPlayer,
    duration: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) -> f32 {
    build_transport_toolbar(scope, entity, player, duration, action_bus);
    build_studio_sub_toolbar(scope, state, duration, action_bus, notifier);
    render_studio_split_body(
        scope,
        state,
        Some(ActiveTimelinePlayer { entity, player }),
        duration,
        (player.current_time / duration.max(0.05)).clamp(0.0, 1.0),
        action_bus,
        notifier,
    );
    duration
}

fn build_studio_authoring_fallback(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    entity: Option<ae_ecs::Entity>,
    duration: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) -> f32 {
    build_studio_sub_toolbar(scope, state, duration, action_bus, notifier);
    scope.when_some(entity, |attach_scope, ent| {
        attach_scope.row(|r| {
            r.add(
                Button::new("Attach AnimationPlayer")
                    .icon(crate::ui::iris_bridge::icons::ICON_PLUS, 12.0)
                    .small(),
            )
            .on_click(|| {
                action_bus.emit(EngineUiAction::AddComponent(ent, "AnimationPlayer"));
            });
        });
    });
    render_studio_split_body(
        scope,
        state,
        None,
        duration,
        (state.edit_scrub_time / duration.max(0.05)).clamp(0.0, 1.0),
        action_bus,
        notifier,
    );
    duration
}

fn render_studio_split_body(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    active_player: Option<ActiveTimelinePlayer<'_>>,
    duration: f32,
    playhead_norm: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_named(
        "TimelineStudioSplitBody",
        Style::new()
            .flex_row()
            .flex_grow(1.0)
            .min_height(0.0)
            .min_width(0.0),
        |split| {
            split.container_named(
                "TimelineStudioMainArea",
                Style::new()
                    .flex_col()
                    .flex_grow(1.0)
                    .min_height(0.0)
                    .min_width(0.0),
                |main| {
                    main.when_some(active_player.as_ref(), |ruler_scope, active| {
                        build_ruler_and_scrubber(
                            ruler_scope,
                            active.entity,
                            active.player,
                            duration,
                            &mut state.cache,
                            action_bus,
                        );
                    });
                    match state.view_mode {
                        TimelineViewMode::DopeSheet => {
                            main.when_some(active_player.as_ref(), |lane_scope, active| {
                                build_dope_sheet_lanes(lane_scope, active.player, duration);
                            });
                            build_shared_authoring_lanes(
                                main,
                                state,
                                duration,
                                playhead_norm * duration,
                                notifier,
                            );
                        }
                        TimelineViewMode::FCurve => {
                            build_fcurve_editor_view(
                                main,
                                state,
                                playhead_norm,
                                action_bus,
                                notifier,
                            );
                        }
                        TimelineViewMode::Sprite2D => {
                            build_sprite_2d_strip_view(
                                main,
                                state,
                                playhead_norm,
                                action_bus,
                                notifier,
                            );
                        }
                    }
                },
            );
            build_timeline_selection_inspector(split, state, duration, action_bus, notifier);
        },
    );
}

fn refresh_timeline_with_player(
    scope: &mut UiScope<'_>,
    state: &TimelinePanelState,
    ctx: &mut EditorPanelContext<'_>,
    entity: Option<ae_ecs::Entity>,
    player: Option<&ae_animation::AnimationPlayer>,
) {
    ctx.sync_live_revision(
        scope,
        TIMELINE_TAG_PANEL_ROOT,
        PanelId::AnimationTimeline,
        studio_structural_hash(
            state,
            entity,
            player,
            has_entity_animator(ctx.data.world, entity),
        ),
        timeline_live_hash(player),
        |live_scope| {
            live_scope.when_some(player, |refresh_scope, p| {
                refresh_player_widgets(
                    refresh_scope,
                    p.current_time,
                    p.current_clip.as_ref().map_or(1.0, |c| c.duration.max(0.1)),
                );
            });
        },
    );
}

fn refresh_player_widgets(scope: &mut UiScope<'_>, current_time: f32, duration: f32) {
    update_time_readout_live(scope, current_time, duration, 30.0);
    refresh_scrubber_live(scope, duration, current_time);
    refresh_lanes_playhead_live(scope, duration, current_time);
}

/// Builds the complete Animation Timeline Studio docked panel via pure declarative [`UiScope`].
///
/// Emits centered empty-state cards when no entity or `AnimationPlayer` is active, or renders
/// the transport toolbar, adaptive time ruler scrubber, and dope sheet channel lanes.
/// Returns the resolved clip duration in seconds.
pub fn build_timeline_panel(
    scope: &mut UiScope<'_>,
    entity: Option<ae_ecs::Entity>,
    animation_player: Option<&ae_animation::AnimationPlayer>,
    cache: &mut TimelineClipCache,
    action_bus: &mut ActionBus<EngineUiAction>,
) -> f32 {
    scope.record_retained_revision(
        TIMELINE_TAG_PANEL_ROOT,
        timeline_structural_hash(entity, animation_player),
        timeline_live_hash(animation_player),
    );
    match (entity, animation_player) {
        (None, _) => {
            cache.sync(None);
            render_empty_placeholder(scope);
            0.0
        }
        (Some(entity), None) => {
            cache.sync(None);
            render_missing_player_card(scope, entity, action_bus);
            0.0
        }
        (Some(entity), Some(player)) => build_active_timeline(
            scope,
            entity,
            player,
            player
                .current_clip
                .as_ref()
                .map_or(1.0, |c| c.duration.max(0.1)),
            cache,
            action_bus,
        ),
    }
}

fn build_active_timeline(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    player: &ae_animation::AnimationPlayer,
    duration: f32,
    cache: &mut TimelineClipCache,
    action_bus: &mut ActionBus<EngineUiAction>,
) -> f32 {
    build_transport_toolbar(scope, entity, player, duration, action_bus);
    build_ruler_and_scrubber(scope, entity, player, duration, cache, action_bus);
    build_dope_sheet_lanes(scope, player, duration);
    duration
}

/// Renders a flex-centered empty-state information card when no animated entity is selected.
fn render_empty_placeholder(scope: &mut UiScope<'_>) {
    render_empty_placeholder_themed(scope, scope.theme());
}

fn render_empty_placeholder_themed(scope: &mut UiScope<'_>, theme: Theme) {
    scope.centered_fill(12.0, |center_col| {
        center_col.container_named(
            "TimelineEmptyCard",
            Style::new()
                .flex_col()
                .min_width(240.0)
                .max_width(520.0)
                .background(theme.card_bg)
                .border_radius(6.0)
                .border(1.0, theme.card_border)
                .align_items(AlignItems::Center)
                .padding_insets(Insets::new(14.0, 20.0, 14.0, 20.0))
                .gap(6.0),
            |card_scope| {
                card_scope.container(
                    Style::new()
                        .flex_row()
                        .align_items(AlignItems::Center)
                        .gap(6.0),
                    |hdr| {
                        hdr.icon(
                            crate::ui::iris_bridge::icons::ICON_ANIMATION,
                            theme.text_primary,
                            16.0,
                        );
                        hdr.colored_label(theme.text_primary, "Animation Timeline Studio");
                    },
                );
                card_scope.label_styled_passive_wrapped(
                    "TimelineEmptyMessage",
                    "No entity selected. Select an animated 3D model in the viewport or hierarchy.",
                    WrappedLabelDescriptor::new(11.0, theme.text_muted, Style::new())
                        .align(TextAlign::Center),
                );
            },
        );
    });
}

/// Renders a flex-centered prompt card with an action button to attach an `AnimationPlayer`.
fn render_missing_player_card(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_missing_player_card_themed(scope, entity, action_bus, scope.theme());
}

fn render_missing_player_card_themed(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
    theme: Theme,
) {
    scope.centered_fill(12.0, |center_col| {
        center_col.container_named(
            "TimelineMissingPlayerCard",
            Style::new()
                .flex_col()
                .min_width(240.0)
                .max_width(520.0)
                .background(theme.card_bg)
                .border_radius(6.0)
                .border(1.0, theme.card_border)
                .align_items(AlignItems::Center)
                .padding_insets(Insets::new(14.0, 20.0, 14.0, 20.0))
                .gap(8.0),
            |card_scope| {
                card_scope.label_styled_passive_wrapped(
                    "TimelineMissingPlayerMessage",
                    "Selected entity does not have an AnimationPlayer component.",
                    WrappedLabelDescriptor::new(11.5, theme.text_secondary, Style::new())
                        .align(TextAlign::Center),
                );
                card_scope
                    .add(
                        Button::new("Add AnimationPlayer")
                            .icon(crate::ui::iris_bridge::icons::ICON_PLUS, 12.0),
                    )
                    .on_click(|| {
                        action_bus.emit(EngineUiAction::AddComponent(entity, "AnimationPlayer"))
                    });
            },
        );
    });
}
