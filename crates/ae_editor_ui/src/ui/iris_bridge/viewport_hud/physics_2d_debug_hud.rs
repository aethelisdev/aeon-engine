// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Physics Viewport Debug Overlay & Live Telemetry Popup
//!
//! Declarative top-right floating pill and anchored debug panel active in `2D` mode,
//! toggling all [`ae_2d_physics::Physics2DDebugOptions`] overlays and displaying live
//! [`ae_2d_physics::Physics2DDebugStats`] solver counters without `irisui` modifications.

use ae_2d_physics::{Physics2DDebugOptions, Physics2DDebugStats};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::physics_2d_types::{EditorPhysics2DContext, Physics2DUiAction};
use crate::ui::types::EngineUiAction;

/// Semantic tag for the floating `2D Debug` trigger pill and anchored popup card.
pub const TAG_PHYSICS_2D_DEBUG_TRIGGER: u64 =
    UiTag::from_str("viewport.hud.physics_2d.debug_trigger").raw();

/// Builds the compact top-right `2D Debug` pill and anchored toggles/telemetry popup in `2D` mode.
pub fn build_physics_2d_debug_hud(
    scope: &mut UiScope<'_>,
    ctx: EditorPhysics2DContext<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.container_named(
        "Physics2DDebugAnchor",
        Style::new()
            .position_absolute()
            .top(6.0)
            .right(10.0)
            .flex_row()
            .align_items(AlignItems::Center),
        |box_scope| {
            box_scope
                .container_tagged_resp(
                    "Physics2DDebugTrigger",
                    Style::new()
                        .flex_row()
                        .align_items(AlignItems::Center)
                        .gap(6.0)
                        .height(26.0)
                        .padding_insets(Insets::new(4.0, 10.0, 4.0, 10.0))
                        .background(
                            if box_scope.is_popup_tag_active(TAG_PHYSICS_2D_DEBUG_TRIGGER) {
                                box_scope.theme().accent
                            } else {
                                Color::rgba(0.08, 0.09, 0.12, 0.92)
                            },
                        )
                        .border(1.0, box_scope.theme().card_border)
                        .border_radius(4.0),
                    WidgetRole::Button,
                    TAG_PHYSICS_2D_DEBUG_TRIGGER,
                    |btn| {
                        btn.text_colored_fmt(Color::WHITE, |b: &mut StackString<40>| {
                            _ = match ctx.debug_stats {
                                Some(st) => std::fmt::Write::write_fmt(
                                    b,
                                    format_args!(
                                        "2D Debug · {}b {:.2}ms",
                                        st.body_count, st.last_step_ms
                                    ),
                                ),
                                None => std::fmt::Write::write_str(b, "2D Debug"),
                            };
                        });
                    },
                )
                .on_click(|| {
                    box_scope.toggle_exclusive_popup(TAG_PHYSICS_2D_DEBUG_TRIGGER);
                });
        },
    );

    scope.when_popup_active(TAG_PHYSICS_2D_DEBUG_TRIGGER, |pop_host| {
        pop_host.scoped_popup_anchored_auto(
            "Physics2DDebugPopup",
            TAG_PHYSICS_2D_DEBUG_TRIGGER,
            264.0,
            PopupPlacement::Below,
            |pop| {
                pop.label_styled_passive(
                    "P2DDebugTitle",
                    "2D Physics Live Debugger",
                    11.5,
                    pop.theme().text_primary,
                    TextAlign::Left,
                    Style::new().height(18.0),
                );
                pop.divider_themed();

                pop.edit_snapshot_with(
                    action_bus,
                    &ctx.debug_options.cloned().unwrap_or_default(),
                    |s, _, opts| draw_debug_option_toggles(s, opts),
                    |bus, _, next| {
                        bus.emit(EngineUiAction::Physics2D(
                            Physics2DUiAction::UpdateDebugOptions(next),
                        ));
                    },
                );

                pop.when_some(ctx.debug_stats, |st_scope, stats| {
                    st_scope.divider_themed();
                    draw_debug_stats_readout(st_scope, stats);
                });
            },
        );
    });
}

fn draw_debug_option_toggles(scope: &mut UiScope<'_>, opts: &mut Physics2DDebugOptions) {
    scope.prop_bool("Show Colliders:", &mut opts.show_colliders);
    scope.prop_bool("Show All Colliders:", &mut opts.show_all_colliders);
    scope.prop_bool("Show AABBs:", &mut opts.show_aabbs);
    scope.prop_bool("Show Contacts & Impulses:", &mut opts.show_contacts);
    scope.prop_bool("Show Joints & Anchors:", &mut opts.show_joints);
    scope.prop_bool("Show Velocities:", &mut opts.show_velocities);
    scope.prop_bool("Show Centers of Mass:", &mut opts.show_centers_of_mass);
    scope.prop_bool("Show Query Rays:", &mut opts.show_query_rays);
    scope.prop_bool("Color by Sleep State:", &mut opts.color_by_sleep_state);
}

fn draw_debug_stats_readout(scope: &mut UiScope<'_>, stats: Physics2DDebugStats) {
    scope.text_colored_fmt(scope.theme().text_muted, |b: &mut StackString<64>| {
        _ = std::fmt::Write::write_fmt(
            b,
            format_args!(
                "Bodies: {} (Awake {}, Sleep {})",
                stats.body_count, stats.awake_bodies, stats.sleeping_bodies
            ),
        );
    });
    scope.text_colored_fmt(scope.theme().text_muted, |b: &mut StackString<64>| {
        _ = std::fmt::Write::write_fmt(
            b,
            format_args!(
                "Colliders: {} · Contacts: {} · Joints: {}",
                stats.collider_count, stats.active_contact_pairs, stats.active_joints
            ),
        );
    });
    scope.text_colored_fmt(scope.theme().text_muted, |b: &mut StackString<64>| {
        _ = std::fmt::Write::write_fmt(
            b,
            format_args!(
                "Step: {:.2} ms · Teleports: {}",
                stats.last_step_ms, stats.teleport_count
            ),
        );
    });
}
