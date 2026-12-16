// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    HoldToConfirmConfig, HoldToConfirmPhase, HoldToConfirmTracker, UiActionRouter,
    UiActionRoutingOutcome, UiInputContextEntry, UiInputContextTier, UiLogicalAction,
};
use crate::layers::LocalPlayerId;
use ae_ecs::Entity;
use ae_ecs::World;

#[test]
fn ui_action_router_handles_blocks_and_isolates_per_player_contexts() {
    let p1 = LocalPlayerId(0);
    let p2 = LocalPlayerId(1);
    let mut router = UiActionRouter::new();

    // Base state: passes through to gameplay.
    assert_eq!(
        router.route_action(p1, &UiLogicalAction::Custom("Jump".to_string())),
        UiActionRoutingOutcome::PassThroughToGameplay
    );

    // Push per-player Modal for P1 consuming unhandled actions.
    router.push_context(UiInputContextEntry::standard_ui(
        "confirm_modal",
        UiInputContextTier::Modal,
        Some(p1),
        true,
    ));

    assert_eq!(
        router.route_action(p1, &UiLogicalAction::Confirm),
        UiActionRoutingOutcome::Handled {
            context_id: "confirm_modal".to_string(),
            tier: UiInputContextTier::Modal,
        }
    );
    assert_eq!(
        router.route_action(p1, &UiLogicalAction::Custom("Jump".to_string())),
        UiActionRoutingOutcome::Blocked {
            blocking_context_id: "confirm_modal".to_string(),
            tier: UiInputContextTier::Modal,
        }
    );
    // P2 remains unaffected by P1's player-scoped modal.
    assert_eq!(
        router.route_action(p2, &UiLogicalAction::Custom("Jump".to_string())),
        UiActionRoutingOutcome::PassThroughToGameplay
    );

    assert!(router.pop_context("confirm_modal", Some(p1)));
    assert_eq!(
        router.route_action(p1, &UiLogicalAction::Custom("Jump".to_string())),
        UiActionRoutingOutcome::PassThroughToGameplay
    );
}

#[test]
fn hold_to_confirm_tracks_progress_decay_target_cancel_and_negative_dt() {
    let mut world = World::new();
    let e1: Entity = world.spawn(());
    let e2: Entity = world.spawn(());
    let p1 = LocalPlayerId(0);
    let cfg = HoldToConfirmConfig {
        duration_sec: 1.0,
        decay_per_sec: 2.0,
        cancel_on_target_change: true,
    };
    let mut tracker = HoldToConfirmTracker::new();

    // NaN dt does not poison progress.
    assert_eq!(
        tracker.step(p1, Some(e1), true, f32::NAN, &cfg),
        HoldToConfirmPhase::Charging { progress: 0.0 }
    );

    // Charge to 60%, then decay partially on release.
    assert_eq!(
        tracker.step(p1, Some(e1), true, 0.6, &cfg),
        HoldToConfirmPhase::Charging { progress: 0.6 }
    );
    let decayed = tracker.step(p1, Some(e1), false, 0.1, &cfg);
    match decayed {
        HoldToConfirmPhase::Charging { progress } => assert!((progress - 0.4).abs() < 1e-4),
        other => panic!("expected Charging decay, found {other:?}"),
    }

    // Switching target mid-hold cancels cleanly.
    assert_eq!(
        tracker.step(p1, Some(e2), true, 0.2, &cfg),
        HoldToConfirmPhase::Canceled
    );
    assert_eq!(tracker.progress(p1), 0.0);

    // Hold e2 to completion fires Completed once.
    assert_eq!(
        tracker.step(p1, Some(e2), true, 0.5, &cfg),
        HoldToConfirmPhase::Charging { progress: 0.5 }
    );
    assert_eq!(
        tracker.step(p1, Some(e2), true, 0.6, &cfg),
        HoldToConfirmPhase::Completed
    );
    assert_eq!(tracker.progress(p1), 1.0);
}
