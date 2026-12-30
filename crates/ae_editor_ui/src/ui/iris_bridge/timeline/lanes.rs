// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animation Timeline Studio Dope Sheet Lanes
//!
//! Renders animation channel rows using [`UiScope::track_lane_fmt`] with zero-heap
//! `StackString` labels, zero temporary keyframe vectors, and zero `let` statements.

use super::types::{
    TIMELINE_SIDEBAR_WIDTH, TIMELINE_TAG_LANES_PLAYHEAD, TimelinePanelState, TimelineSelection,
    TimelineViewMode, timeline_tag,
};
use crate::ui::panel_layout::PanelId;
use ae_animation::clip::{Channel, TargetProperty};
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use std::fmt::Write;

/// Height of an individual animation channel track lane in logical pixels.
pub const CHANNEL_LANE_HEIGHT: f32 = 24.0;

/// Maximum number of channel track lanes rendered simultaneously.
pub const MAX_VISIBLE_LANES: usize = 16;

#[inline]
const fn channel_prop_meta(prop: TargetProperty) -> (&'static str, Color) {
    match prop {
        TargetProperty::Rotation => ("ROT", Color::rgba(0.0, 0.85, 1.0, 0.95)),
        TargetProperty::Translation => ("POS", Color::rgba(0.20, 0.88, 0.45, 0.95)),
        TargetProperty::Scale => ("SCL", Color::rgba(1.0, 0.65, 0.20, 0.95)),
    }
}

#[inline]
fn channel_marker_times(channel: &Channel) -> impl Iterator<Item = f32> + '_ {
    channel
        .vector_track
        .iter()
        .flat_map(|t| t.keyframes.iter().map(|k| k.time))
        .chain(
            channel
                .rotation_track
                .iter()
                .flat_map(|t| t.keyframes.iter().map(|k| k.time)),
        )
}

/// Builds the animation dope sheet channel lanes section below the time ruler and scrubber.
pub fn build_dope_sheet_lanes(
    scope: &mut UiScope<'_>,
    player: &ae_animation::AnimationPlayer,
    duration: f32,
) {
    scope.container_named(
        "TimelineDopeSheetSection",
        Style::new()
            .flex_col()
            .flex_grow(1.0)
            .clip_children(true)
            .padding_insets(Insets::new(2.0, 10.0, 6.0, 10.0))
            .gap(2.0),
        |section| {
            render_lanes_header(
                section,
                player.current_clip.as_ref().map_or(0, |c| c.channels.len()),
            );

            match player
                .current_clip
                .as_ref()
                .filter(|c| !c.channels.is_empty())
            {
                None => render_empty_lanes_placeholder(section),
                Some(clip) => {
                    section.track_lane_group(
                        TrackLaneGroupSpec::new(
                            TIMELINE_TAG_LANES_PLAYHEAD,
                            duration,
                            player.current_time,
                        )
                        .sidebar_width(TIMELINE_SIDEBAR_WIDTH)
                        .style(TimeRulerStyle::from_theme(&section.theme())),
                        |group| {
                            clip.channels
                                .iter()
                                .take(MAX_VISIBLE_LANES)
                                .enumerate()
                                .for_each(|(idx, channel)| {
                                    group.track_lane_fmt::<24, _, _>(
                                        TrackLaneSpec::new(
                                            channel_prop_meta(channel.target_property).0,
                                            channel_prop_meta(channel.target_property).1,
                                            "",
                                            duration,
                                            player.current_time.clamp(0.0, duration),
                                        )
                                        .row_index(idx)
                                        .height(CHANNEL_LANE_HEIGHT)
                                        .sidebar_width(TIMELINE_SIDEBAR_WIDTH)
                                        .style(TimeRulerStyle::from_theme(&group.theme()))
                                        .show_playhead(false),
                                        channel_marker_times(channel),
                                        |buf| {
                                            write!(buf, "Joint #{}", channel.joint_index).ok();
                                        },
                                    );
                                });
                        },
                    );
                }
            }
        },
    );
}

/// Updates the shared vertical dope-sheet playhead overlay line in place during `InPlaceRefresh`.
pub fn refresh_lanes_playhead_live(
    scope: &mut UiScope<'_>,
    duration: f32,
    current_time: f32,
) -> bool {
    scope.update_track_lane_playhead(
        TIMELINE_TAG_LANES_PLAYHEAD,
        duration,
        current_time,
        TimeRulerStyle::from_theme(&scope.theme()),
    )
}

fn render_lanes_header(scope: &mut UiScope<'_>, channel_count: usize) {
    scope.container_named(
        "TimelineLanesHeader",
        Style::new()
            .height(18.0)
            .flex_row()
            .align_items(AlignItems::Center)
            .justify_content(JustifyContent::SpaceBetween)
            .padding_insets(Insets::new(0.0, 6.0, 0.0, 6.0))
            .background(scope.theme().toolbar_bg)
            .border(1.0, scope.theme().card_border)
            .border_radius(3.0),
        |header| {
            header.container(
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .gap(5.0),
                |title| {
                    title.icon(
                        crate::ui::iris_bridge::icons::ICON_SPARKLE,
                        title.theme().text_secondary,
                        12.0,
                    );
                    title.colored_label(title.theme().text_secondary, "Dope Sheet Channels");
                },
            );
            header.text_colored_fmt::<32, _>(header.theme().text_muted, |buf| {
                write!(buf, "{channel_count} Active Channels").ok();
            });
        },
    );
}

fn render_empty_lanes_placeholder(scope: &mut UiScope<'_>) {
    scope.container_named(
        "TimelineEmptyLanesPlaceholder",
        Style::new()
            .height(CHANNEL_LANE_HEIGHT * 3.0 + 4.0)
            .flex_col()
            .justify_content(JustifyContent::Center)
            .align_items(AlignItems::Center)
            .gap(3.0)
            .background(scope.theme().panel_bg)
            .border(1.0, scope.theme().card_border)
            .border_radius(3.0),
        |holder| {
            holder.container(
                Style::new()
                    .flex_row()
                    .align_items(AlignItems::Center)
                    .gap(5.0),
                |title| {
                    title.icon(
                        crate::ui::iris_bridge::icons::ICON_SPARKLE,
                        title.theme().text_secondary,
                        12.0,
                    );
                    title.colored_label(
                        title.theme().text_secondary,
                        "Dope Sheet — No Recorded Channels in Active Clip",
                    );
                },
            );
            holder.colored_label(
                holder.theme().text_muted,
                "Keyframe markers and joint tracks will be displayed here during animation playback.",
            );
        },
    );
}

/// Renders custom `FloatCurve` lanes and shared `EventWindow` / `SyncMarker` / `MotionWarp` tracks
/// beneath the skeletal dope sheet cleanly without production `let` statements.
pub fn build_shared_authoring_lanes(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    duration: f32,
    playhead_time: f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_named(
        "TimelineSharedAuthoringLanes",
        Style::new()
            .flex_col()
            .padding_insets(Insets::new(2.0, 10.0, 6.0, 10.0))
            .gap(3.0),
        |section| {
            render_custom_curve_lanes(section, state, duration, playhead_time, notifier);
            render_event_windows_lane(section, state, notifier);
            render_sync_markers_lane(section, state, duration, playhead_time, notifier);
            render_warp_windows_lane(section, state, notifier);
        },
    );
}

fn render_custom_curve_lanes(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    duration: f32,
    playhead_time: f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    (0..state.clip_asset.float_curves.len()).for_each(|c_idx| {
        scope.with_id(c_idx as u64 + 400, |ls| {
            ls.row(|r| {
                r.add(
                    ToolbarButton::new("CRV")
                        .active(state.selected_curve_idx == c_idx)
                        .tag(timeline_tag("timeline.lane.curve_btn", c_idx as u64)),
                )
                .on_click(|| {
                    state.selected_curve_idx = c_idx;
                    state.selection = TimelineSelection::CurveKey {
                        curve_idx: c_idx,
                        key_idx: 0,
                    };
                    state.view_mode = TimelineViewMode::FCurve;
                    state.bump_revision();
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
                r.container_named("CurveTrackFlex", Style::new().flex_grow(1.0), |tr| {
                    tr.track_lane_from_iter(
                        TrackLaneSpec::new(
                            "FC",
                            tr.theme().accent,
                            state.clip_asset.float_curves[c_idx].name.as_str(),
                            duration,
                            playhead_time.clamp(0.0, duration),
                        )
                        .row_index(c_idx)
                        .height(CHANNEL_LANE_HEIGHT)
                        .sidebar_width(82.0)
                        .style(TimeRulerStyle::from_theme(&tr.theme()))
                        .show_playhead(true),
                        state.clip_asset.float_curves[c_idx]
                            .keys
                            .iter()
                            .map(|k| k.time_norm.clamp(0.0, 1.0) * duration),
                    );
                });
            });
        });
    });
}

fn render_event_windows_lane(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.row(|r| {
        r.badge_fmt::<24, _>(
            BadgePillSpec::new(
                "EWinLaneBadge",
                timeline_tag("timeline.lane.ewin_badge", 1),
                Color::rgba(0.10, 0.25, 0.18, 0.90),
                Color::rgba(0.25, 0.92, 0.58, 0.65),
                Color::rgba(0.75, 1.0, 0.85, 1.0),
            )
            .min_width(114.0),
            |buf| {
                write!(buf, "EWIN ({})", state.clip_asset.event_windows.len()).ok();
            },
        );
        (0..state.clip_asset.event_windows.len()).for_each(|idx| {
            r.with_id(idx as u64 + 600, |es| {
                es.add(
                    ToolbarButton::new(state.clip_asset.event_windows[idx].name.as_str())
                        .active(state.selection == TimelineSelection::EventWindow(idx))
                        .tag(timeline_tag("timeline.lane.ewin", idx as u64)),
                )
                .on_click(|| {
                    state.selection = TimelineSelection::EventWindow(idx);
                    state.bump_revision();
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
            });
        });
    });
}

fn render_sync_markers_lane(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    duration: f32,
    playhead_time: f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.track_lane_from_iter(
        TrackLaneSpec::new(
            "SYNC",
            scope.theme().accent,
            "SyncMarkers",
            duration,
            playhead_time.clamp(0.0, duration),
        )
        .height(CHANNEL_LANE_HEIGHT)
        .sidebar_width(TIMELINE_SIDEBAR_WIDTH)
        .style(TimeRulerStyle::from_theme(&scope.theme()))
        .show_playhead(true),
        state
            .clip_asset
            .sync_markers
            .iter()
            .map(|m| m.time_norm.clamp(0.0, 1.0) * duration),
    );
    scope.row(|r| {
        (0..state.clip_asset.sync_markers.len()).for_each(|idx| {
            r.with_id(idx as u64 + 750, |ss| {
                ss.add(
                    ToolbarButton::new(state.clip_asset.sync_markers[idx].name.as_str())
                        .active(state.selection == TimelineSelection::SyncMarker(idx))
                        .tag(timeline_tag("timeline.lane.sync", idx as u64)),
                )
                .on_click(|| {
                    state.selection = TimelineSelection::SyncMarker(idx);
                    state.bump_revision();
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
            });
        });
    });
}

fn render_warp_windows_lane(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.row(|r| {
        r.badge_fmt::<24, _>(
            BadgePillSpec::new(
                "WarpLaneBadge",
                timeline_tag("timeline.lane.warp_badge", 1),
                Color::rgba(0.28, 0.12, 0.24, 0.90),
                Color::rgba(0.95, 0.45, 0.80, 0.65),
                Color::rgba(1.0, 0.82, 0.95, 1.0),
            )
            .min_width(114.0),
            |buf| {
                write!(buf, "WARP ({})", state.clip_asset.warp_windows.len()).ok();
            },
        );
        (0..state.clip_asset.warp_windows.len()).for_each(|idx| {
            r.with_id(idx as u64 + 900, |ws| {
                ws.add(
                    ToolbarButton::new(state.clip_asset.warp_windows[idx].target_name.as_str())
                        .active(state.selection == TimelineSelection::WarpWindow(idx))
                        .tag(timeline_tag("timeline.lane.warp", idx as u64)),
                )
                .on_click(|| {
                    state.selection = TimelineSelection::WarpWindow(idx);
                    state.bump_revision();
                    notifier.tag_redraw(PanelId::AnimationTimeline);
                });
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui::widgets::panel::PanelBuilder;

    #[test]
    fn test_dope_sheet_lanes_empty_declarative_build() {
        let mut tree = UiTree::new();
        let root = PanelBuilder::new(&mut tree).build();
        let _ = tree.set_root(root);

        let player = ae_animation::AnimationPlayer::default();
        {
            let mut scope = UiScope::new(&mut tree, root);
            build_dope_sheet_lanes(&mut scope, &player, 5.0);
        }

        assert!(tree.node_named("TimelineEmptyLanesPlaceholder").is_some());
    }

    #[test]
    fn test_dope_sheet_lanes_with_channels_and_sidebar_clearance() {
        let mut tree = UiTree::new();
        let root = PanelBuilder::new(&mut tree).build();
        let _ = tree.set_root(root);

        let mut clip = ae_animation::AnimationClip::new("TestClip", 3.0);
        for i in 0..20 {
            clip.channels.push(ae_animation::clip::Channel {
                joint_index: i,
                target_property: TargetProperty::Rotation,
                vector_track: None,
                rotation_track: Some(ae_animation::clip::RotationTrack {
                    keyframes: vec![
                        ae_animation::clip::Keyframe {
                            time: 0.5,
                            value: Default::default(),
                        },
                        ae_animation::clip::Keyframe {
                            time: 2.0,
                            value: Default::default(),
                        },
                    ],
                    interpolation: ae_animation::clip::Interpolation::Linear,
                }),
            });
        }

        let player = ae_animation::AnimationPlayer {
            current_clip: Some(clip),
            ..Default::default()
        };

        {
            let mut scope = UiScope::new(&mut tree, root);
            build_dope_sheet_lanes(&mut scope, &player, 3.0);
            scope.finish_layout(Rect::new(0.0, 0.0, 800.0, 500.0));
        }

        let lane_count = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("TrackLaneRow"))
            .count();
        assert_eq!(lane_count, MAX_VISIBLE_LANES);

        let canvas = tree
            .node_named("TrackLaneCanvas")
            .expect("TrackLaneCanvas must be emitted");
        assert!(canvas.computed_rect.x >= TIMELINE_SIDEBAR_WIDTH);
    }
}
