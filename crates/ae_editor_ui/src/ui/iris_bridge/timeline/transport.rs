// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animation Timeline Studio Transport Toolbar
//!
//! Connects engine animation playback controls (Play/Pause, Stop, Step, Loop, Speed presets,
//! Clip badge, and Time readout) directly to `ActionBus<EngineUiAction>` with zero intermediate
//! `let` statements and zero heap `format!` allocations.

use super::types::{
    TIMELINE_TAG_CLIP_BADGE, TIMELINE_TAG_LOOP, TIMELINE_TAG_PLAY_PAUSE, TIMELINE_TAG_STEP_BACK,
    TIMELINE_TAG_STEP_FWD, TIMELINE_TAG_STOP, TIMELINE_TAG_TAB_CURVE, TIMELINE_TAG_TAB_DOPE,
    TIMELINE_TAG_TAB_SPRITE2D, TIMELINE_TAG_TIME_READOUT, TIMELINE_TAG_TIME_READOUT_TEXT,
    TIMELINE_TAG_TOGGLE_RM_GIZMO, TimelinePanelState, TimelineViewMode, emit_player_mutation,
    timeline_tag,
};
use crate::ui::iris_bridge::icons::{
    ICON_PAUSE, ICON_PLAY, ICON_SKIP_START, ICON_STEP_FORWARD, ICON_STOP,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::fmt::Write;

/// Height of the transport controls bar in logical pixels.
pub const TRANSPORT_TOOLBAR_HEIGHT: f32 = 36.0;

/// Playback speed multiplier presets paired with display labels and deterministic tags.
pub const SPEED_PRESETS: &[(f32, &str, u64)] = &[
    (0.25, "0.25x", UiTag::from_str("timeline.speed.025").raw()),
    (0.5, "0.5x", UiTag::from_str("timeline.speed.050").raw()),
    (1.0, "1x", UiTag::from_str("timeline.speed.100").raw()),
    (2.0, "2x", UiTag::from_str("timeline.speed.200").raw()),
];

/// Builds the playback transport controls toolbar at the top of the animation timeline panel.
pub fn build_transport_toolbar(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    player: &ae_animation::AnimationPlayer,
    duration: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.container_named(
        "TimelineTransportToolbar",
        Style::new()
            .height(TRANSPORT_TOOLBAR_HEIGHT)
            .flex_row()
            .align_items(AlignItems::Center)
            .gap(6.0)
            .padding_insets(Insets::new(0.0, 8.0, 0.0, 8.0))
            .background(scope.theme().toolbar_bg)
            .border(1.0, scope.theme().divider)
            .clip_children(true),
        |row| {
            render_transport_icon_button(
                row,
                "TimelineStepBackBtn",
                ICON_SKIP_START,
                TIMELINE_TAG_STEP_BACK,
                false,
                row.theme().button_idle_bg,
                row.theme().button_border,
            )
            .on_click(|| {
                emit_player_mutation(entity, player, action_bus, |p| {
                    p.current_time = (p.current_time - (1.0 / 30.0)).clamp(0.0, duration);
                });
            });

            render_transport_icon_button(
                row,
                "TimelinePlayPauseBtn",
                if player.state == ae_animation::AnimationState::Playing {
                    ICON_PAUSE
                } else {
                    ICON_PLAY
                },
                TIMELINE_TAG_PLAY_PAUSE,
                player.state == ae_animation::AnimationState::Playing,
                Color::rgba(
                    row.theme().success.r,
                    row.theme().success.g,
                    row.theme().success.b,
                    0.22,
                ),
                row.theme().success,
            )
            .on_click(|| {
                emit_player_mutation(entity, player, action_bus, |p| {
                    p.state = if p.state == ae_animation::AnimationState::Playing {
                        ae_animation::AnimationState::Paused
                    } else {
                        ae_animation::AnimationState::Playing
                    };
                });
            });

            render_transport_icon_button(
                row,
                "TimelineStopBtn",
                ICON_STOP,
                TIMELINE_TAG_STOP,
                false,
                row.theme().button_idle_bg,
                row.theme().button_border,
            )
            .on_click(|| {
                emit_player_mutation(entity, player, action_bus, |p| {
                    p.state = ae_animation::AnimationState::Stopped;
                    p.current_time = 0.0;
                });
            });

            render_transport_icon_button(
                row,
                "TimelineStepFwdBtn",
                ICON_STEP_FORWARD,
                TIMELINE_TAG_STEP_FWD,
                false,
                row.theme().button_idle_bg,
                row.theme().button_border,
            )
            .on_click(|| {
                emit_player_mutation(entity, player, action_bus, |p| {
                    p.current_time = (p.current_time + (1.0 / 30.0)).clamp(0.0, duration);
                });
            });

            row.vertical_divider(18.0, row.theme().divider);

            render_loop_pill(row, player.looping, TIMELINE_TAG_LOOP).on_click(|| {
                emit_player_mutation(entity, player, action_bus, |p| {
                    p.looping = !p.looping;
                });
            });

            row.vertical_divider(18.0, row.theme().divider);

            SPEED_PRESETS.iter().for_each(|&(preset, label, tag)| {
                row.add(
                    Button::new(label)
                        .small()
                        .active((preset - player.speed).abs() < 0.05)
                        .tag(tag),
                )
                .on_click(|| {
                    emit_player_mutation(entity, player, action_bus, |p| {
                        p.speed = preset;
                    });
                });
            });

            row.spacer();

            render_clip_badge(row, player.current_clip.as_ref().map(|c| c.name.as_str()));
            render_time_readout(row, player.current_time, duration, 30.0);
        },
    );
}

fn render_transport_icon_button(
    scope: &mut UiScope<'_>,
    name: &'static str,
    icon_uv: [f32; 4],
    tag: u64,
    is_active: bool,
    active_bg: Color,
    active_border: Color,
) -> WidgetResponse {
    scope
        .container_tagged(
            name,
            transport_button_style(scope, is_active, active_bg, active_border),
            WidgetRole::Button,
            tag,
            |btn| {
                btn.icon(
                    icon_uv,
                    if is_active {
                        btn.theme().text_primary
                    } else {
                        btn.theme().text_secondary
                    },
                    12.0,
                );
            },
        )
        .response
}

#[inline]
fn transport_button_style(
    scope: &UiScope<'_>,
    is_active: bool,
    active_bg: Color,
    active_border: Color,
) -> Style {
    Style::new()
        .width(26.0)
        .height(24.0)
        .background(if is_active {
            active_bg
        } else {
            scope.theme().button_idle_bg
        })
        .border(
            1.0,
            if is_active {
                active_border
            } else {
                scope.theme().button_border
            },
        )
        .border_radius(4.0)
        .flex_row()
        .align_items(AlignItems::Center)
        .justify_content(JustifyContent::Center)
        .flex_shrink(0.0)
}

/// Renders a fixed-size transport icon button (`26x24px`) with explicit active colors and tag.
pub fn render_transport_button(
    scope: &mut UiScope<'_>,
    name: &'static str,
    glyph: &str,
    tag: u64,
    is_active: bool,
    active_bg: Color,
    active_border: Color,
) -> WidgetResponse {
    scope
        .container_tagged(
            name,
            transport_button_style(scope, is_active, active_bg, active_border),
            WidgetRole::Button,
            tag,
            |btn| {
                btn.label_custom(
                    glyph,
                    12.0,
                    if is_active {
                        btn.theme().text_primary
                    } else {
                        btn.theme().text_secondary
                    },
                    TextAlign::Center,
                );
            },
        )
        .response
}

/// Renders the interactive playback looping toggle pill button (`48x24px`).
pub fn render_loop_pill(scope: &mut UiScope<'_>, is_looping: bool, tag: u64) -> WidgetResponse {
    scope
        .container_tagged(
            "TimelineLoopBtn",
            Style::new()
                .width(48.0)
                .height(24.0)
                .background(if is_looping {
                    Color::rgba(
                        scope.theme().accent.r,
                        scope.theme().accent.g,
                        scope.theme().accent.b,
                        0.20,
                    )
                } else {
                    scope.theme().button_idle_bg
                })
                .border(
                    1.0,
                    if is_looping {
                        scope.theme().accent
                    } else {
                        scope.theme().button_border
                    },
                )
                .border_radius(4.0)
                .flex_row()
                .align_items(AlignItems::Center)
                .justify_content(JustifyContent::Center)
                .flex_shrink(0.0),
            WidgetRole::Button,
            tag,
            |btn| {
                btn.label_custom(
                    "Loop",
                    10.5,
                    if is_looping {
                        btn.theme().accent
                    } else {
                        btn.theme().text_secondary
                    },
                    TextAlign::Center,
                );
            },
        )
        .response
}

/// Renders the active animation clip name badge using zero-heap [`StackString`] formatting.
pub fn render_clip_badge(scope: &mut UiScope<'_>, clip_name: Option<&str>) {
    scope.badge_fmt::<64, _>(
        BadgePillSpec::new(
            "TimelineClipBadge",
            TIMELINE_TAG_CLIP_BADGE,
            scope.theme().card_bg,
            scope.theme().card_border,
            scope.theme().text_secondary,
        )
        .typography(10.0, 6.2),
        |buf| {
            match clip_name {
                Some(name) if !name.is_empty() => write!(buf, "Clip: {name}").ok(),
                _ => write!(buf, "No Clip").ok(),
            };
        },
    );
}

/// Renders the current playback timestamp, duration, and frame counter pill as a live volatile text badge.
pub fn render_time_readout(scope: &mut UiScope<'_>, current_time: f32, duration: f32, fps: f32) {
    scope.badge_live_fmt::<48, _>(
        BadgePillSpec::new(
            "TimelineTimeReadout",
            TIMELINE_TAG_TIME_READOUT,
            scope.theme().scrollbar_track,
            scope.theme().card_border,
            scope.theme().accent,
        )
        .min_width(146.0)
        .typography(10.5, 6.5),
        TIMELINE_TAG_TIME_READOUT_TEXT,
        |buf| {
            write!(
                buf,
                "{current_time:.2}s / {duration:.2}s  (F {})",
                (current_time * fps.max(1.0)).round() as i32
            )
            .ok();
        },
    );
}

/// Updates the transport time readout pill text in place at 60 FPS during `InPlaceRefresh`.
pub fn update_time_readout_live(
    scope: &mut UiScope<'_>,
    current_time: f32,
    duration: f32,
    fps: f32,
) -> bool {
    scope.update_live_text_fmt::<48, _>(TIMELINE_TAG_TIME_READOUT_TEXT, |buf| {
        write!(
            buf,
            "{current_time:.2}s / {duration:.2}s  (F {})",
            (current_time * fps.max(1.0)).round() as i32
        )
        .ok();
    })
}

/// Renders the Faz 9 Studio mode tabs (`Dope Sheet`, `F-Curve`, `2D Sprite`) and quick authoring
/// controls (`+ Curve`, `+ EventWin`, `+ Sync`, `+ Warp`, `RM Gizmo`) cleanly without `let`.
pub fn build_studio_sub_toolbar(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    duration: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_named(
        "TimelineStudioSubToolbar",
        Style::new()
            .height(30.0)
            .flex_row()
            .align_items(AlignItems::Center)
            .gap(5.0)
            .padding_insets(Insets::new(0.0, 8.0, 0.0, 8.0))
            .background(scope.theme().toolbar_bg)
            .border(1.0, scope.theme().divider)
            .clip_children(true),
        |row| {
            [
                (
                    TimelineViewMode::DopeSheet,
                    "Dope Sheet",
                    TIMELINE_TAG_TAB_DOPE,
                ),
                (TimelineViewMode::FCurve, "F-Curve", TIMELINE_TAG_TAB_CURVE),
                (
                    TimelineViewMode::Sprite2D,
                    "2D Sprite",
                    TIMELINE_TAG_TAB_SPRITE2D,
                ),
            ]
            .iter()
            .for_each(|&(mode, label, tag)| {
                row.add(
                    ToolbarButton::new(label)
                        .active(state.view_mode == mode)
                        .tag(tag),
                )
                .on_click(|| {
                    state.view_mode = mode;
                    state.bump_revision();
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
            });

            row.vertical_divider(16.0, row.theme().divider);

            row.add(ToolbarButton::new("+ Curve").tag(timeline_tag("timeline.sub.add_curve", 1)))
                .on_click(|| {
                    state.add_float_curve(action_bus);
                    state.view_mode = TimelineViewMode::FCurve;
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
            row.add(ToolbarButton::new("+ EventWin").tag(timeline_tag("timeline.sub.add_ewin", 1)))
                .on_click(|| {
                    state.add_event_window(action_bus);
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
            row.add(ToolbarButton::new("+ Sync").tag(timeline_tag("timeline.sub.add_sync", 1)))
                .on_click(|| {
                    state.add_sync_marker(action_bus);
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
            row.add(ToolbarButton::new("+ Warp").tag(timeline_tag("timeline.sub.add_warp", 1)))
                .on_click(|| {
                    state.add_warp_window(action_bus);
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });

            row.spacer();

            row.add(
                ToolbarButton::new("RM Gizmo")
                    .active(state.root_motion_preview)
                    .tag(TIMELINE_TAG_TOGGLE_RM_GIZMO),
            )
            .on_click(|| {
                state.root_motion_preview = !state.root_motion_preview;
                state.bump_revision();
                state.emit_clip_sync(action_bus);
                state.emit_rm_gizmo_sync(action_bus, duration);
                notifier.tag_redraw(PanelId::AnimationTimeline);
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui::widgets::panel::PanelBuilder;

    #[test]
    fn test_transport_toolbar_emits_badges_and_play_action() {
        let mut tree = UiTree::new();
        let root = PanelBuilder::new(&mut tree).build();
        let _ = tree.set_root(root);
        let entity = ae_ecs::World::new().spawn(());
        let player = ae_animation::AnimationPlayer {
            current_clip: Some(ae_animation::AnimationClip::new("RunCycle", 2.0)),
            ..Default::default()
        };
        let mut bus = ActionBus::<EngineUiAction>::new();

        build_transport_toolbar(
            &mut UiScope::new(&mut tree, root),
            entity,
            &player,
            2.0,
            &mut bus,
        );

        assert!(tree.find_node_by_tag(TIMELINE_TAG_PLAY_PAUSE).is_some());
        assert!(tree.find_node_by_tag(TIMELINE_TAG_CLIP_BADGE).is_some());
        assert!(tree.find_node_by_tag(TIMELINE_TAG_TIME_READOUT).is_some());

        let mut tree_click = UiTree::new();
        tree_click.event_state.frame_clicked_tag = Some(TIMELINE_TAG_PLAY_PAUSE);
        let root_click = PanelBuilder::new(&mut tree_click).build();
        let _ = tree_click.set_root(root_click);
        build_transport_toolbar(
            &mut UiScope::new(&mut tree_click, root_click),
            entity,
            &player,
            2.0,
            &mut bus,
        );
        assert_eq!(bus.len(), 1);
    }
}
