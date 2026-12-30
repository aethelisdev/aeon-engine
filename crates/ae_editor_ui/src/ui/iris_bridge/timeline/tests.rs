// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Animation Timeline panel unit tests.

use super::*;
use crate::ui::types::EngineUiAction;
use irisui::prelude::{UiScope, UiTree};
use irisui::widgets::panel::PanelBuilder;
use irisui::workbench::ActionBus;

#[test]
fn test_timeline_panel_build_empty_state() {
    let mut tree = UiTree::new();
    let root = PanelBuilder::new(&mut tree).build();
    let mut cache = TimelineClipCache::default();
    let mut bus = ActionBus::<EngineUiAction>::new();

    let duration = build_timeline_panel(
        &mut UiScope::new(&mut tree, root),
        None,
        None,
        &mut cache,
        &mut bus,
    );

    assert_eq!(duration, 0.0);
    assert!(bus.is_empty());
}

#[test]
fn test_timeline_panel_build_missing_player() {
    let mut tree = UiTree::new();
    let root = PanelBuilder::new(&mut tree).build();
    let mut cache = TimelineClipCache::default();
    let mut bus = ActionBus::<EngineUiAction>::new();

    let dummy_entity = ae_ecs::World::new().spawn(());

    let duration = build_timeline_panel(
        &mut UiScope::new(&mut tree, root),
        Some(dummy_entity),
        None,
        &mut cache,
        &mut bus,
    );

    assert_eq!(duration, 0.0);
    assert!(bus.is_empty());
}

#[test]
fn test_timeline_panel_build_missing_player_declarative_click() {
    let mut tree = UiTree::new();
    let root = PanelBuilder::new(&mut tree).build();
    let _ = tree.set_root(root);
    let mut cache = TimelineClipCache::default();
    let mut bus = ActionBus::<EngineUiAction>::new();

    let dummy_entity = ae_ecs::World::new().spawn(());

    build_timeline_panel(
        &mut UiScope::new(&mut tree, root),
        Some(dummy_entity),
        None,
        &mut cache,
        &mut bus,
    );
    assert!(bus.is_empty());

    let button_tag = tree
        .iter()
        .find(|(_, n)| {
            n.role == irisui::core::WidgetRole::Button
                && n.children.iter().any(|&cid| {
                    tree.get(cid)
                        .is_some_and(|c| c.text.as_deref() == Some("Add AnimationPlayer"))
                })
                && n.children.iter().any(|&cid| {
                    tree.get(cid).is_some_and(|c| {
                        c.texture_uv == Some(crate::ui::iris_bridge::icons::ICON_PLUS)
                    })
                })
        })
        .map(|(_, n)| n.tag)
        .expect("Add button with ICON_PLUS must exist");

    let mut tree_click = UiTree::new();
    tree_click.event_state.frame_clicked_tag = Some(button_tag);
    let root_click = PanelBuilder::new(&mut tree_click).build();
    let _ = tree_click.set_root(root_click);

    build_timeline_panel(
        &mut UiScope::new(&mut tree_click, root_click),
        Some(dummy_entity),
        None,
        &mut cache,
        &mut bus,
    );

    let actions: Vec<_> = bus.drain().collect();
    assert_eq!(actions.len(), 1);
    assert!(matches!(
        actions[0],
        EngineUiAction::AddComponent(ent, "AnimationPlayer") if ent == dummy_entity
    ));
}

#[test]
fn test_timeline_panel_build_with_player_and_transport_click() {
    let mut tree = UiTree::new();
    let root = PanelBuilder::new(&mut tree).build();
    let _ = tree.set_root(root);
    let mut cache = TimelineClipCache::default();
    let mut bus = ActionBus::<EngineUiAction>::new();

    let mut player = ae_animation::AnimationPlayer::new();
    player.current_clip = Some(ae_animation::AnimationClip {
        name: "TestClip".to_string(),
        duration: 3.5,
        channels: Vec::new(),
    });
    player.current_time = 1.2;

    let dummy_entity = ae_ecs::World::new().spawn(());

    let duration = build_timeline_panel(
        &mut UiScope::new(&mut tree, root),
        Some(dummy_entity),
        Some(&player),
        &mut cache,
        &mut bus,
    );
    assert!((duration - 3.5).abs() < 1e-4);
    assert!(bus.is_empty());
    assert!(tree.find_node_by_tag(TIMELINE_TAG_PLAY_PAUSE).is_some());

    let mut tree_click = UiTree::new();
    tree_click.event_state.frame_clicked_tag = Some(TIMELINE_TAG_PLAY_PAUSE);
    let root_click = PanelBuilder::new(&mut tree_click).build();
    let _ = tree_click.set_root(root_click);

    build_timeline_panel(
        &mut UiScope::new(&mut tree_click, root_click),
        Some(dummy_entity),
        Some(&player),
        &mut cache,
        &mut bus,
    );

    let actions: Vec<_> = bus.drain().collect();
    assert_eq!(actions.len(), 1);
    assert!(matches!(
        &actions[0],
        EngineUiAction::ModifyComponent(ent, "AnimationPlayer", _) if *ent == dummy_entity
    ));
}

#[test]
fn test_timeline_empty_and_missing_cards_are_horizontally_centered_within_panel() {
    let mut tree = UiTree::new();
    let root = PanelBuilder::new(&mut tree).build();
    let _ = tree.set_root(root);
    let mut cache = TimelineClipCache::default();
    let mut bus = ActionBus::<EngineUiAction>::new();

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope
            .panel("TestViewport")
            .bounds(irisui::prelude::Rect::new(0.0, 0.0, 900.0, 220.0))
            .show(|panel_scope| {
                build_timeline_panel(panel_scope, None, None, &mut cache, &mut bus);
            });
        scope.finish_layout(irisui::prelude::Rect::new(0.0, 0.0, 900.0, 220.0));
    }

    let empty_card = tree
        .node_named("TimelineEmptyCard")
        .expect("TimelineEmptyCard must exist");
    assert!(
        empty_card.computed_rect.x > 120.0,
        "TimelineEmptyCard must be horizontally centered, got x={}",
        empty_card.computed_rect.x
    );
    assert!(empty_card.computed_rect.right() < 780.0);

    let msg_node = tree
        .node_named("TimelineEmptyMessage")
        .expect("TimelineEmptyMessage must exist");
    assert!(
        msg_node.computed_rect.x >= empty_card.computed_rect.x,
        "Empty message text must stay within card bounds (msg.x={}, card.x={})",
        msg_node.computed_rect.x,
        empty_card.computed_rect.x
    );

    let mut tree_missing = UiTree::new();
    let root_missing = PanelBuilder::new(&mut tree_missing).build();
    let _ = tree_missing.set_root(root_missing);
    let dummy_entity = ae_ecs::World::new().spawn(());

    {
        let mut scope = UiScope::new(&mut tree_missing, root_missing);
        scope
            .panel("TestViewportMissing")
            .bounds(irisui::prelude::Rect::new(0.0, 0.0, 900.0, 220.0))
            .show(|panel_scope| {
                build_timeline_panel(panel_scope, Some(dummy_entity), None, &mut cache, &mut bus);
            });
        scope.finish_layout(irisui::prelude::Rect::new(0.0, 0.0, 900.0, 220.0));
    }

    let missing_card = tree_missing
        .node_named("TimelineMissingPlayerCard")
        .expect("TimelineMissingPlayerCard must exist");
    assert!(
        missing_card.computed_rect.x > 120.0,
        "TimelineMissingPlayerCard must be horizontally centered, got x={}",
        missing_card.computed_rect.x
    );
    assert!(missing_card.computed_rect.right() < 780.0);
}

#[test]
fn test_timeline_live_playback_updates_in_place_without_tree_rebuild() {
    let mut tree = UiTree::new();
    let root = PanelBuilder::new(&mut tree).build();
    let _ = tree.set_root(root);
    let mut state = TimelinePanelState::default();
    let mut bus = ActionBus::<EngineUiAction>::new();

    let mut world = ae_ecs::World::new();
    let mut clip = ae_animation::AnimationClip::new("Idle", 4.0);
    clip.channels.push(ae_animation::clip::Channel {
        joint_index: 1,
        target_property: ae_animation::clip::TargetProperty::Rotation,
        vector_track: None,
        rotation_track: Some(ae_animation::clip::RotationTrack {
            keyframes: vec![ae_animation::clip::Keyframe {
                time: 1.0,
                value: Default::default(),
            }],
            interpolation: ae_animation::clip::Interpolation::Linear,
        }),
    });
    let entity = world.spawn((ae_animation::AnimationPlayer {
        current_clip: Some(clip),
        current_time: 0.5,
        state: ae_animation::AnimationState::Playing,
        ..Default::default()
    },));

    // Initial full build (retained revision recorded declaratively via PanelBuilder)
    {
        let mut scope = UiScope::new(&mut tree, root);
        let dur = world
            .inspect::<ae_animation::AnimationPlayer, _>(entity, |player_ref| {
                build_timeline_panel(
                    &mut scope,
                    Some(entity),
                    Some(player_ref),
                    &mut state.cache,
                    &mut bus,
                )
            })
            .unwrap();
        state.clip_duration = dur;
        scope.finish_layout(irisui::prelude::Rect::new(0.0, 0.0, 900.0, 300.0));
    }

    assert!(tree.is_live_tag(TIMELINE_TAG_TIME_READOUT_TEXT));
    assert!(tree.is_live_tag(TIMELINE_TAG_SCRUBBER_PLAYHEAD));
    assert!(tree.is_live_tag(TIMELINE_TAG_LANES_PLAYHEAD));

    // Unchanged time -> Unchanged (zero work)
    {
        world
            .inspect::<ae_animation::AnimationPlayer, _>(entity, |player_ref| {
                let mut scope = UiScope::new(&mut tree, root);
                assert_eq!(
                    scope.sync_retained_revision(
                        TIMELINE_TAG_PANEL_ROOT,
                        types::timeline_structural_hash(Some(entity), Some(player_ref)),
                        types::timeline_live_hash(Some(player_ref)),
                    ),
                    irisui::prelude::RetainedRevisionStatus::Unchanged
                );
            })
            .unwrap();
    }

    // Advance playback time -> updates readout + scrubber + lanes in place
    world
        .get_mut::<ae_animation::AnimationPlayer>(entity)
        .unwrap()
        .current_time = 2.0;
    {
        world
            .inspect::<ae_animation::AnimationPlayer, _>(entity, |player_ref| {
                let mut scope = UiScope::new(&mut tree, root);
                let status = scope.sync_retained_revision(
                    TIMELINE_TAG_PANEL_ROOT,
                    types::timeline_structural_hash(Some(entity), Some(player_ref)),
                    types::timeline_live_hash(Some(player_ref)),
                );
                assert_eq!(status, irisui::prelude::RetainedRevisionStatus::RefreshLive);
                assert!(transport::update_time_readout_live(
                    &mut scope, 2.0, 4.0, 30.0
                ));
                assert!(ruler::refresh_scrubber_live(&mut scope, 4.0, 2.0));
                assert!(lanes::refresh_lanes_playhead_live(&mut scope, 4.0, 2.0));
            })
            .unwrap();
    }

    assert_eq!(
        tree.node_tagged(TIMELINE_TAG_TIME_READOUT_TEXT)
            .and_then(|n| n.text.as_deref()),
        Some("2.00s / 4.00s  (F 60)")
    );

    // State transition (Playing -> Paused) triggers Rebuild
    world
        .get_mut::<ae_animation::AnimationPlayer>(entity)
        .unwrap()
        .state = ae_animation::AnimationState::Paused;
    world
        .inspect::<ae_animation::AnimationPlayer, _>(entity, |player_ref| {
            let mut scope = UiScope::new(&mut tree, root);
            assert_eq!(
                scope.sync_retained_revision(
                    TIMELINE_TAG_PANEL_ROOT,
                    types::timeline_structural_hash(Some(entity), Some(player_ref)),
                    types::timeline_live_hash(Some(player_ref)),
                ),
                irisui::prelude::RetainedRevisionStatus::Rebuild
            );
        })
        .unwrap();
}

#[test]
fn test_faz9_studio_tabs_fcurve_tangents_event_warp_sprite2d_and_rm_gizmo() {
    use super::build_timeline_studio_panel;
    use super::types::{
        TIMELINE_TAG_CURVE_VIEWPORT, TIMELINE_TAG_TAB_CURVE, TIMELINE_TAG_TAB_SPRITE2D,
        TIMELINE_TAG_TOGGLE_RM_GIZMO, timeline_tag,
    };
    use crate::ui::iris_bridge::animator::AnimatorUiAction;
    use ae_animator::TangentMode;
    use irisui::dock::DeferredNotifier;
    use irisui::prelude::{MouseButton, Point, Rect, UiEvent};

    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_animation::AnimationPlayer {
        current_clip: Some(ae_animation::AnimationClip::new("Lunge", 1.5)),
        current_time: 0.4,
        ..Default::default()
    },));
    let mut state = TimelinePanelState::default();
    let mut bus = ActionBus::<EngineUiAction>::new();
    let mut notifier = DeferredNotifier::default();
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let panel_rect = Rect::new(0.0, 0.0, 1280.0, 680.0);

    // 1. DopeSheet renders shared EWIN / SYNC / WARP strips + RM Gizmo toggle
    for _ in 0..2 {
        let _ = tree.clear_children(root);
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("TimelineStudio").bounds(panel_rect).show(|p| {
            build_timeline_studio_panel(
                p,
                &mut state,
                &world,
                Some(entity),
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert!(tree.tag_rects.contains_key(&TIMELINE_TAG_TOGGLE_RM_GIZMO));
    assert!(tree.node_named("TimelineSharedAuthoringLanes").is_some());

    // 2. Click F-Curve tab -> renders PanZoom curve viewport + tangent buttons
    let curve_tab_rect = tree
        .tag_rects
        .get(&TIMELINE_TAG_TAB_CURVE)
        .copied()
        .expect("curve tab");
    let tab_pt = Point::new(
        curve_tab_rect.x + curve_tab_rect.width * 0.5,
        curve_tab_rect.y + curve_tab_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: tab_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: tab_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: tab_pt,
    });
    for _ in 0..2 {
        let _ = tree.clear_children(root);
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("TimelineStudio").bounds(panel_rect).show(|p| {
            build_timeline_studio_panel(
                p,
                &mut state,
                &world,
                Some(entity),
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert_eq!(state.view_mode, TimelineViewMode::FCurve);
    assert!(tree.tag_rects.contains_key(&TIMELINE_TAG_CURVE_VIEWPORT));

    // Switch key tangent mode to Free (index 3) -> updates FloatCurveKey & emits SyncClip3DAsset
    tree.clear_frame_clicks();
    let free_tag = timeline_tag("timeline.insp.tan", 3);
    let free_rect = tree.tag_rects.get(&free_tag).copied().expect("Free btn");
    let free_pt = Point::new(
        free_rect.x + free_rect.width * 0.5,
        free_rect.y + free_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: free_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: free_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: free_pt,
    });
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("TimelineStudio").bounds(panel_rect).show(|p| {
            build_timeline_studio_panel(
                p,
                &mut state,
                &world,
                Some(entity),
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert_eq!(
        state.clip_asset.float_curves[0].keys[0].tangent_mode,
        TangentMode::Free
    );
    assert!(
        bus.drain().into_iter().any(|a| matches!(
            a,
            EngineUiAction::Animator(AnimatorUiAction::SyncClip3DAsset { .. })
        )),
        "Changing key tangent must emit SyncClip3DAsset"
    );

    // 3. Switch to 2D Sprite Strip -> click Apply 2D Clip -> emits SyncSpriteClip2D
    tree.clear_frame_clicks();
    let s2d_rect = tree
        .tag_rects
        .get(&TIMELINE_TAG_TAB_SPRITE2D)
        .copied()
        .expect("sprite2d tab");
    let s2d_pt = Point::new(
        s2d_rect.x + s2d_rect.width * 0.5,
        s2d_rect.y + s2d_rect.height * 0.5,
    );
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: s2d_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: s2d_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: s2d_pt,
    });
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("TimelineStudio").bounds(panel_rect).show(|p| {
            build_timeline_studio_panel(
                p,
                &mut state,
                &world,
                Some(entity),
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert_eq!(state.view_mode, TimelineViewMode::Sprite2D);
    let apply2d_tag = timeline_tag("timeline.sprite2d.apply", 1);
    let apply2d_rect = tree
        .tag_rects
        .get(&apply2d_tag)
        .copied()
        .expect("apply2d btn");
    let apply2d_pt = Point::new(
        apply2d_rect.x + apply2d_rect.width * 0.5,
        apply2d_rect.y + apply2d_rect.height * 0.5,
    );
    tree.clear_frame_clicks();
    let _ = tree.dispatch_event(&UiEvent::MouseMove { point: apply2d_pt });
    let _ = tree.dispatch_event(&UiEvent::MouseDown {
        button: MouseButton::Left,
        point: apply2d_pt,
    });
    let _ = tree.dispatch_event(&UiEvent::MouseUp {
        button: MouseButton::Left,
        point: apply2d_pt,
    });
    let _ = tree.clear_children(root);
    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("TimelineStudio").bounds(panel_rect).show(|p| {
            build_timeline_studio_panel(
                p,
                &mut state,
                &world,
                Some(entity),
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }
    assert!(
        bus.drain().into_iter().any(|a| matches!(
            a,
            EngineUiAction::Animator(AnimatorUiAction::SyncSpriteClip2D { .. })
        )),
        "Apply 2D Clip must emit SyncSpriteClip2D action"
    );

    // 4. Negative / empty-collections & 0x0 collapsed bounds safety in FCurve + Sprite2D
    state.clip_asset.float_curves.clear();
    state.sprite_clip.frames.clear();
    for view in [TimelineViewMode::FCurve, TimelineViewMode::Sprite2D] {
        state.view_mode = view;
        let _ = tree.clear_children(root);
        let mut scope = UiScope::new(&mut tree, root);
        scope
            .panel("TimelineCollapsed")
            .bounds(Rect::ZERO)
            .show(|p| {
                build_timeline_studio_panel(p, &mut state, &world, None, &mut bus, &mut notifier);
            });
        scope.finish_layout(Rect::ZERO);
    }
}

#[test]
fn test_timeline_studio_ruler_and_dope_sheet_share_exact_horizontal_bounds() {
    use ae_animation::clip::{Channel, TargetProperty};

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation failed");
    let mut world = ae_ecs::World::new();
    let mut player = ae_animation::AnimationPlayer::new();
    player.current_time = 3.69;
    player.current_clip = Some(ae_animation::AnimationClip {
        name: "Take 001".to_string(),
        duration: 5.0,
        channels: vec![Channel {
            joint_index: 249,
            target_property: TargetProperty::Translation,
            vector_track: None,
            rotation_track: None,
        }],
    });
    let entity = world.spawn((player,));

    let mut state = TimelinePanelState::default();
    let mut bus = ActionBus::<EngineUiAction>::new();
    let mut notifier = irisui::dock::DeferredNotifier::<crate::ui::panel_layout::PanelId>::new();
    let panel_rect = irisui::prelude::Rect::new(0.0, 0.0, 1280.0, 320.0);

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("TimelineStudio").bounds(panel_rect).show(|p| {
            build_timeline_studio_panel(
                p,
                &mut state,
                &world,
                Some(entity),
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }

    let ruler_rect = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("TimelineRulerAndScrubberSection"))
        .map(|(_, n)| n.computed_rect)
        .expect("TimelineRulerAndScrubberSection must exist");
    let dope_sheet_rect = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("TimelineDopeSheetSection"))
        .map(|(_, n)| n.computed_rect)
        .expect("TimelineDopeSheetSection must exist");

    assert!(
        (ruler_rect.x - dope_sheet_rect.x).abs() < 0.5,
        "Ruler x ({:.1}) and Dope Sheet x ({:.1}) must match",
        ruler_rect.x,
        dope_sheet_rect.x
    );
    assert!(
        (ruler_rect.width - dope_sheet_rect.width).abs() < 0.5,
        "Ruler width ({:.1}) and Dope Sheet width ({:.1}) must match so playheads stay vertically aligned",
        ruler_rect.width,
        dope_sheet_rect.width
    );
}

#[test]
fn test_timeline_studio_structural_hash_matches_refresh_live_without_rebuild() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("Root node creation failed");
    let mut world = ae_ecs::World::new();
    let mut player = ae_animation::AnimationPlayer::new();
    player.current_clip = Some(ae_animation::AnimationClip::new("Take 001", 5.0));
    player.current_time = 1.0;
    let entity = world.spawn((player,));
    let mut state = TimelinePanelState::default();
    let mut bus = ActionBus::<EngineUiAction>::new();
    let mut notifier = irisui::dock::DeferredNotifier::<crate::ui::panel_layout::PanelId>::new();
    let panel_rect = irisui::prelude::Rect::new(0.0, 0.0, 1280.0, 320.0);

    {
        let mut scope = UiScope::new(&mut tree, root);
        scope.panel("TimelineStudio").bounds(panel_rect).show(|p| {
            build_timeline_studio_panel(
                p,
                &mut state,
                &world,
                Some(entity),
                &mut bus,
                &mut notifier,
            );
        });
        scope.finish_layout(panel_rect);
    }

    world
        .get_mut::<ae_animation::AnimationPlayer>(entity)
        .expect("player")
        .current_time = 2.5;

    world
        .inspect::<ae_animation::AnimationPlayer, _>(entity, |player_ref| {
            let mut scope = UiScope::new(&mut tree, root);
            let status = scope.sync_retained_revision(
                TIMELINE_TAG_PANEL_ROOT,
                types::studio_structural_hash(
                    &state,
                    Some(entity),
                    Some(player_ref),
                    world.get_cloned::<ae_plugin_api::Animator>(entity).is_ok(),
                ),
                types::timeline_live_hash(Some(player_ref)),
            );
            assert_eq!(
                status,
                irisui::prelude::RetainedRevisionStatus::RefreshLive,
                "Timeline studio refresh must match the exact structural hash recorded on build"
            );
        })
        .expect("inspect player");

    // Confirm the legacy un-studio hash actually diverged (root cause regression check).
    world
        .inspect::<ae_animation::AnimationPlayer, _>(entity, |player_ref| {
            let mut scope = UiScope::new(&mut tree, root);
            let legacy_status = scope.sync_retained_revision(
                TIMELINE_TAG_PANEL_ROOT,
                types::timeline_structural_hash(Some(entity), Some(player_ref)),
                types::timeline_live_hash(Some(player_ref)),
            );
            assert_eq!(
                legacy_status,
                irisui::prelude::RetainedRevisionStatus::Rebuild,
                "Mismatched hash must force Rebuild, proving why studio hash parity is mandatory"
            );
        })
        .expect("inspect player");
}
