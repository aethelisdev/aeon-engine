// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D `SpriteClip2D` Filmstrip Editor & Timeline Selection Inspector
//!
//! Renders the interactive 2D sprite frame filmstrip (`SpriteFrame2D` UV tiles, per-frame timings,
//! `Flip X`/`Y`, `SyncMarker2D` & `AnimEventWindowDef` alignment) and the unified right-hand
//! selection inspector for F-Curve keys (`Auto`/`Linear`/`Constant`/`Free`), event windows,
//! sync markers, motion-warping intervals, and Edit-mode 3D `RootMotion` trajectory scrubbing.

use super::types::{
    TIMELINE_TAG_TOGGLE_RM_GIZMO, TimelinePanelState, TimelineSelection, timeline_tag,
};
use crate::ui::iris_bridge::inspector::component_edit::emit_action_opt;
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use ae_animator::TangentMode;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;
use std::fmt::Write;

/// Renders the 2D `SpriteClip2D` frame filmstrip and 2D event/sync track summary cleanly.
pub fn build_sprite_2d_strip_view(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    playhead_norm: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "TimelineSprite2DView",
        Style::new()
            .flex_col()
            .flex_grow(1.0)
            .min_height(0.0)
            .min_width(0.0)
            .padding(8.0)
            .gap(6.0)
            .background(scope.theme().panel_bg),
        WidgetRole::Default,
        timeline_tag("timeline.sprite2d.root", 1),
        |panel| {
            render_sprite2d_controls(panel, state, action_bus, notifier);
            panel.divider_themed();
            render_sprite2d_filmstrip(panel, state, playhead_norm, notifier);
            panel.divider_themed();
            render_sprite2d_markers_summary(panel, state);
        },
    );
}

fn render_sprite2d_controls(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.row(|r| {
        r.heading(state.sprite_clip.name.as_str());
        r.empty_box(Style::new().flex_grow(1.0));
        r.prop_f32_val(
            "FPS",
            state.sprite_clip.default_fps,
            1.0..=60.0,
            0.5,
            |fps| {
                state.sprite_clip.default_fps = fps;
                state.bump_revision();
                state.emit_sprite_sync(action_bus);
                notifier.tag_redraw(PanelId::AnimationTimeline);
            },
        );
        r.prop_toggle("Loop", state.sprite_clip.looping, || {
            state.sprite_clip.looping = !state.sprite_clip.looping;
            state.bump_revision();
            state.emit_sprite_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        });
        r.add(ToolbarButton::new("+ Frame").tag(timeline_tag("timeline.sprite2d.add", 1)))
            .on_click(|| {
                state.add_sprite_frame(action_bus);
                notifier.tag_redraw(PanelId::AnimationTimeline);
            });
        r.add(ToolbarButton::new("- Frame").tag(timeline_tag("timeline.sprite2d.del", 1)))
            .on_click(|| {
                state.remove_selected_sprite_frame(action_bus);
                notifier.tag_redraw(PanelId::AnimationTimeline);
            });
        r.add(
            Button::new("Apply 2D Clip")
                .fill(Color::rgba(
                    r.theme().success.r,
                    r.theme().success.g,
                    r.theme().success.b,
                    0.22,
                ))
                .text_color(r.theme().success)
                .tag(timeline_tag("timeline.sprite2d.apply", 1)),
        )
        .on_click(|| {
            state.emit_sprite_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        });
    });
}

fn render_sprite2d_filmstrip(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    playhead_norm: f32,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    ScrollAreaView::new("TimelineSpriteFilmstripScroll")
        .scroll_key(timeline_tag("timeline.sprite2d.filmscroll", 1))
        .show_scrolled(scope, |scroll| {
            scroll.row(|r| {
                (0..state.sprite_clip.frames.len()).for_each(|idx| {
                    r.with_id(idx as u64 + 1, |fs| {
                        render_sprite_frame_card(
                            fs,
                            state,
                            idx,
                            active_sprite_frame_index(state, playhead_norm) == Some(idx),
                            notifier,
                        );
                    });
                });
            });
        });
}

fn active_sprite_frame_index(state: &TimelinePanelState, playhead_norm: f32) -> Option<usize> {
    if state.sprite_clip.frames.is_empty() {
        return None;
    }
    Some(
        ((playhead_norm.clamp(0.0, 0.9999) * state.sprite_clip.frames.len() as f32).floor()
            as usize)
            .min(state.sprite_clip.frames.len() - 1),
    )
}

fn render_sprite_frame_card(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    idx: usize,
    is_playhead: bool,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope
        .container_tagged(
            "SpriteFrameCard",
            Style::new()
                .width(104.0)
                .height(74.0)
                .flex_col()
                .padding(6.0)
                .gap(3.0)
                .border_radius(5.0)
                .flex_shrink(0.0)
                .background(if is_playhead {
                    Color::rgba(
                        scope.theme().success.r * 0.35,
                        scope.theme().success.g * 0.35,
                        scope.theme().success.b * 0.35,
                        0.92,
                    )
                } else {
                    scope.theme().card_bg
                })
                .border(
                    if state.selection == TimelineSelection::SpriteFrame(idx) || is_playhead {
                        1.5
                    } else {
                        1.0
                    },
                    if state.selection == TimelineSelection::SpriteFrame(idx) {
                        scope.theme().accent
                    } else if is_playhead {
                        scope.theme().success
                    } else {
                        scope.theme().card_border
                    },
                ),
            WidgetRole::Button,
            timeline_tag("timeline.sprite2d.frame", idx as u64),
            |card| {
                card.text_colored_fmt::<24, _>(card.theme().text_primary, |buf| {
                    write!(buf, "Frame #{idx}").ok();
                });
                card.text_colored_fmt::<32, _>(card.theme().text_muted, |buf| {
                    write!(
                        buf,
                        "UV [{:.2}..{:.2}]",
                        state.sprite_clip.frames[idx].uv_rect[0],
                        state.sprite_clip.frames[idx].uv_rect[2]
                    )
                    .ok();
                });
                card.text_colored_fmt::<24, _>(card.theme().accent, |buf| {
                    write!(
                        buf,
                        "{:.0}ms{}{}",
                        state.sprite_clip.frames[idx]
                            .duration_secs
                            .unwrap_or(1.0 / state.sprite_clip.default_fps.max(1.0))
                            * 1000.0,
                        if state.sprite_clip.frames[idx].flip_x {
                            " FX"
                        } else {
                            ""
                        },
                        if state.sprite_clip.frames[idx].flip_y {
                            " FY"
                        } else {
                            ""
                        },
                    )
                    .ok();
                });
            },
        )
        .response
        .on_click(|| {
            state.selection = TimelineSelection::SpriteFrame(idx);
            state.bump_revision();
            notifier.tag_redraw(PanelId::AnimationTimeline);
        });
}

fn render_sprite2d_markers_summary(scope: &mut UiScope<'_>, state: &TimelinePanelState) {
    scope.row(|r| {
        r.badge_fmt::<48, _>(
            BadgePillSpec::new(
                "SpriteSyncCount",
                timeline_tag("timeline.sprite2d.syncs", 1),
                Color::rgba(0.12, 0.22, 0.32, 0.85),
                Color::rgba(0.24, 0.75, 0.95, 0.65),
                Color::rgba(0.75, 0.92, 1.0, 1.0),
            ),
            |buf| {
                write!(
                    buf,
                    "{} SyncMarkers2D",
                    state.sprite_clip.sync_markers.len()
                )
                .ok();
            },
        );
        r.badge_fmt::<48, _>(
            BadgePillSpec::new(
                "SpriteWinCount",
                timeline_tag("timeline.sprite2d.wins", 1),
                Color::rgba(0.14, 0.28, 0.20, 0.85),
                Color::rgba(0.25, 0.88, 0.55, 0.65),
                Color::rgba(0.75, 1.0, 0.85, 1.0),
            ),
            |buf| {
                write!(
                    buf,
                    "{} EventWindows",
                    state.sprite_clip.event_windows.len()
                )
                .ok();
            },
        );
    });
}

/// Renders the focused right-hand property inspector for active curves, event windows, syncs,
/// motion warps, 2D frames, and Edit-mode 3D `RootMotion` gizmo scrubbing cleanly without `let`.
pub fn build_timeline_selection_inspector(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    duration: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.container_tagged(
        "TimelineSelectionInspector",
        Style::new()
            .width(248.0)
            .flex_col()
            .min_height(0.0)
            .padding(8.0)
            .gap(5.0)
            .background(scope.theme().panel_bg)
            .border(1.0, scope.theme().card_border),
        WidgetRole::Default,
        timeline_tag("timeline.inspector.root", 1),
        |panel| {
            panel.heading("Timeline Inspector");
            panel.divider_themed();

            ScrollAreaView::new("TimelineInspectorScroll")
                .scroll_key(timeline_tag("timeline.inspector.scroll", 1))
                .show_scrolled(panel, |body| {
                    match state.selection {
                        TimelineSelection::CurveKey { curve_idx, key_idx } => {
                            render_curve_key_inspector(
                                body, state, curve_idx, key_idx, action_bus, notifier,
                            );
                        }
                        TimelineSelection::EventWindow(idx) => {
                            render_event_window_inspector(body, state, idx, action_bus, notifier);
                        }
                        TimelineSelection::SyncMarker(idx) => {
                            render_sync_marker_inspector(body, state, idx, action_bus, notifier);
                        }
                        TimelineSelection::WarpWindow(idx) => {
                            render_warp_window_inspector(body, state, idx, action_bus, notifier);
                        }
                        TimelineSelection::SpriteFrame(idx) => {
                            render_sprite_frame_inspector(body, state, idx, action_bus, notifier);
                        }
                        TimelineSelection::None => {
                            body.card_description(
                                "Select a F-Curve key, EventWindow, SyncMarker, MotionWarp, or 2D Frame.",
                            );
                        }
                    }

                    body.divider_themed();
                    render_root_motion_preview_section(body, state, duration, action_bus, notifier);
                });
        },
    );
}

fn render_curve_key_inspector(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    curve_idx: usize,
    key_idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if curve_idx >= state.clip_asset.float_curves.len()
        || key_idx >= state.clip_asset.float_curves[curve_idx].keys.len()
    {
        scope.empty_notice("InvalidCurveKey", "Curve key no longer exists.");
        return;
    }

    scope.text_colored_fmt::<48, _>(Color::rgba(0.24, 0.85, 0.98, 1.0), |buf| {
        write!(
            buf,
            "{}  [Key #{}]",
            state.clip_asset.float_curves[curve_idx].name, key_idx
        )
        .ok();
    });

    scope.row(|r| {
        [
            (TangentMode::Auto, "Auto", 0u64),
            (TangentMode::Linear, "Linear", 1),
            (TangentMode::Constant, "Const", 2),
            (TangentMode::Free, "Free", 3),
        ]
        .iter()
        .for_each(|&(mode, lbl, tag_idx)| {
            r.add(
                ToolbarButton::new(lbl)
                    .active(
                        state.clip_asset.float_curves[curve_idx].keys[key_idx].tangent_mode == mode,
                    )
                    .tag(timeline_tag("timeline.insp.tan", tag_idx)),
            )
            .on_click(|| {
                state.set_selected_key_tangent(mode, action_bus);
                notifier.tag_redraw(PanelId::AnimationTimeline);
            });
        });
    });

    scope.on_any_change_with(
        state,
        |s, st| {
            s.property_slider(
                "Time (norm)",
                &mut st.clip_asset.float_curves[curve_idx].keys[key_idx].time_norm,
                0.0,
                1.0,
                0.01,
            );
            s.property_slider(
                "Value",
                &mut st.clip_asset.float_curves[curve_idx].keys[key_idx].value,
                -2.0,
                4.0,
                0.02,
            );
            s.property_slider(
                "In Tangent",
                &mut st.clip_asset.float_curves[curve_idx].keys[key_idx].in_tangent,
                -10.0,
                10.0,
                0.05,
            );
            s.property_slider(
                "Out Tangent",
                &mut st.clip_asset.float_curves[curve_idx].keys[key_idx].out_tangent,
                -10.0,
                10.0,
                0.05,
            );
        },
        |st| {
            st.clip_asset.float_curves[curve_idx]
                .keys
                .sort_by(|a, b| a.time_norm.total_cmp(&b.time_norm));
            st.bump_revision();
            st.emit_clip_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        },
    );
}

fn render_event_window_inspector(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if idx >= state.clip_asset.event_windows.len() {
        scope.empty_notice("InvalidEventWindow", "EventWindow removed.");
        return;
    }

    scope.text_colored_fmt::<48, _>(Color::rgba(0.25, 0.92, 0.58, 1.0), |buf| {
        write!(
            buf,
            "EventWin: {}",
            state.clip_asset.event_windows[idx].name
        )
        .ok();
    });
    scope.on_any_change_with(
        state,
        |s, st| {
            s.property_slider(
                "Start Norm",
                &mut st.clip_asset.event_windows[idx].start_norm,
                0.0,
                1.0,
                0.01,
            );
            s.property_slider(
                "End Norm",
                &mut st.clip_asset.event_windows[idx].end_norm,
                0.0,
                1.0,
                0.01,
            );
            s.prop_f32(
                "Float Payload",
                &mut st.clip_asset.event_windows[idx].float_val,
                -1000.0..=1000.0,
                0.05,
            );
            s.prop_i32(
                "Int Payload",
                &mut st.clip_asset.event_windows[idx].int_val,
                i32::MIN..=i32::MAX,
            );
        },
        |st| {
            if st.clip_asset.event_windows[idx].end_norm
                < st.clip_asset.event_windows[idx].start_norm
            {
                st.clip_asset.event_windows[idx].end_norm =
                    st.clip_asset.event_windows[idx].start_norm;
            }
            st.bump_revision();
            st.emit_clip_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        },
    );
    scope
        .add(ToolbarButton::new("Remove Window").tag(timeline_tag("timeline.ewin.remove", 1)))
        .on_click(|| {
            state.clip_asset.event_windows.remove(idx);
            state.selection = TimelineSelection::None;
            state.bump_revision();
            state.emit_clip_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        });
}

fn render_sync_marker_inspector(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if idx >= state.clip_asset.sync_markers.len() {
        scope.empty_notice("InvalidSyncMarker", "SyncMarker removed.");
        return;
    }

    scope.text_colored_fmt::<48, _>(Color::rgba(0.32, 0.85, 1.0, 1.0), |buf| {
        write!(
            buf,
            "SyncMarker: {}",
            state.clip_asset.sync_markers[idx].name
        )
        .ok();
    });
    scope.on_any_change_with(
        state,
        |s, st| {
            s.property_slider(
                "Time Norm",
                &mut st.clip_asset.sync_markers[idx].time_norm,
                0.0,
                1.0,
                0.01,
            );
        },
        |st| {
            st.bump_revision();
            st.emit_clip_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        },
    );
    scope
        .add(ToolbarButton::new("Cycle Side Tag (L/R)").tag(timeline_tag("timeline.sync.tag", 1)))
        .on_click(|| {
            state.clip_asset.sync_markers[idx].marker_tag =
                (state.clip_asset.sync_markers[idx].marker_tag + 1) % 4;
            state.bump_revision();
            state.emit_clip_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        });
}

fn render_warp_window_inspector(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if idx >= state.clip_asset.warp_windows.len() {
        scope.empty_notice("InvalidWarpWindow", "MotionWarp window removed.");
        return;
    }

    scope.text_colored_fmt::<48, _>(Color::rgba(0.95, 0.55, 0.85, 1.0), |buf| {
        write!(
            buf,
            "WarpTarget: {}",
            state.clip_asset.warp_windows[idx].target_name
        )
        .ok();
    });
    scope.on_any_change_with(
        state,
        |s, st| {
            s.property_slider(
                "Start Norm",
                &mut st.clip_asset.warp_windows[idx].start_norm,
                0.0,
                1.0,
                0.01,
            );
            s.property_slider(
                "End Norm",
                &mut st.clip_asset.warp_windows[idx].end_norm,
                0.0,
                1.0,
                0.01,
            );
            s.prop_checkbox(
                "Warp Translation",
                &mut st.clip_asset.warp_windows[idx].warp_translation,
            );
            s.prop_checkbox(
                "Warp Rotation",
                &mut st.clip_asset.warp_windows[idx].warp_rotation,
            );
        },
        |st| {
            if st.clip_asset.warp_windows[idx].end_norm < st.clip_asset.warp_windows[idx].start_norm
            {
                st.clip_asset.warp_windows[idx].end_norm =
                    st.clip_asset.warp_windows[idx].start_norm;
            }
            st.bump_revision();
            st.emit_clip_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        },
    );
}

fn render_sprite_frame_inspector(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    idx: usize,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    if idx >= state.sprite_clip.frames.len() {
        scope.empty_notice("InvalidSpriteFrame", "Frame removed.");
        return;
    }
    scope.text_colored_fmt::<32, _>(Color::rgba(0.95, 0.75, 0.25, 1.0), |buf| {
        write!(buf, "Sprite Frame #{idx}").ok();
    });
    scope.row(|r| {
        r.prop_toggle("Flip X", state.sprite_clip.frames[idx].flip_x, || {
            state.sprite_clip.frames[idx].flip_x = !state.sprite_clip.frames[idx].flip_x;
            state.bump_revision();
            state.emit_sprite_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        });
        r.prop_toggle("Flip Y", state.sprite_clip.frames[idx].flip_y, || {
            state.sprite_clip.frames[idx].flip_y = !state.sprite_clip.frames[idx].flip_y;
            state.bump_revision();
            state.emit_sprite_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        });
    });
    scope.prop_f32_val(
        "Frame Dur (s)",
        state.sprite_clip.frames[idx]
            .duration_secs
            .unwrap_or(1.0 / state.sprite_clip.default_fps.max(1.0)),
        0.01..=2.0,
        0.005,
        |next| {
            state.sprite_clip.frames[idx].duration_secs = Some(next.max(0.01));
            state.bump_revision();
            state.emit_sprite_sync(action_bus);
            notifier.tag_redraw(PanelId::AnimationTimeline);
        },
    );
}

fn render_root_motion_preview_section(
    scope: &mut UiScope<'_>,
    state: &mut TimelinePanelState,
    duration: f32,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.subheading("RootMotion 3D Gizmo");
    scope
        .add(
            ToolbarButton::new(if state.root_motion_preview {
                "Trajectory Gizmo: ON"
            } else {
                "Trajectory Gizmo: OFF"
            })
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

    scope.prop_f32_val(
        "Edit Scrub (s)",
        state.edit_scrub_time,
        0.0..=duration.max(0.1),
        0.01,
        |next_t| {
            state.edit_scrub_time = next_t;
            state.emit_clip_sync(action_bus);
            state.emit_rm_gizmo_sync(action_bus, duration);
            emit_action_opt(
                action_bus,
                state.selected_entity.map(|ent| {
                    EngineUiAction::Animator(
                        crate::ui::iris_bridge::animator::AnimatorUiAction::ScrubEditPreview {
                            entity: ent,
                            time_secs: next_t,
                        },
                    )
                }),
            );
            notifier.tag_redraw(PanelId::AnimationTimeline);
        },
    );
}
