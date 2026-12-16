// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    MAX_QUEUED_FLOW_TRANSITIONS, TransitionInputPolicy, UiActivatablePhase, UiFlowAsset,
    UiFlowError, UiFlowNavMode, UiFlowOpOutcome, UiFlowRoute, UiFlowTransitionSpec,
    UiScreenDescriptor, UiScreenFlowController, UiScreenLifecycleEvent,
};
use crate::layers::UiLayerKind;
use ae_plugin_api::{AssetGuid, UiAssetHeader, UiAssetHeaderError, UiAssetKind};
use ae_ui_reactive::animation::UiEasing;

fn build_sample_flow(policy: TransitionInputPolicy) -> UiFlowAsset {
    let mut home = UiScreenDescriptor::new("home", UiLayerKind::Menu);
    home.allow_back = false;

    let mut shop = UiScreenDescriptor::new("shop", UiLayerKind::Menu);
    shop.preload_assets = vec![AssetGuid(101), AssetGuid(102)];
    shop.unload_assets_on_exit = true;

    let mut confirm = UiScreenDescriptor::new("confirm_modal", UiLayerKind::Modal);
    confirm.preload_assets = vec![AssetGuid(201)];
    confirm.unload_assets_on_exit = true;
    confirm.dismiss_on_outside_click = true;

    let mut flow = UiFlowAsset::new(
        "home",
        vec![home, shop, confirm],
        vec![
            UiFlowRoute {
                from_screen: "home".to_string(),
                trigger: "open_shop".to_string(),
                to_screen: "shop".to_string(),
                mode: UiFlowNavMode::Push,
                transition: None,
            },
            UiFlowRoute {
                from_screen: "shop".to_string(),
                trigger: "buy_item".to_string(),
                to_screen: "confirm_modal".to_string(),
                mode: UiFlowNavMode::Push,
                transition: None,
            },
        ],
    );
    flow.default_transition = UiFlowTransitionSpec {
        duration_sec: 0.4,
        easing: UiEasing::Linear,
        input_policy: policy,
    };
    flow
}

#[test]
fn exit_gate_transition_input_policies_prevent_spam_and_emit_preload_unload_hooks() {
    // 1. BlockDuringTransition ignores rapid double-push / back spam until complete.
    let asset_block = build_sample_flow(TransitionInputPolicy::BlockDuringTransition);
    let mut ctrl_block = UiScreenFlowController::from_asset(asset_block).expect("init block flow");
    let init_events = ctrl_block.drain_events();
    assert_eq!(
        init_events,
        vec![UiScreenLifecycleEvent::Activated {
            screen_id: "home".to_string()
        }]
    );

    assert_eq!(
        ctrl_block.trigger_route("open_shop"),
        UiFlowOpOutcome::Executed
    );
    assert!(ctrl_block.is_transitioning());
    // Spam attempts are strictly blocked.
    assert_eq!(
        ctrl_block.push("confirm_modal", None),
        UiFlowOpOutcome::RejectedBlockedByTransition
    );
    assert_eq!(
        ctrl_block.back(None),
        UiFlowOpOutcome::RejectedBlockedByTransition
    );

    let mid_events = ctrl_block.step(0.2, false);
    assert_eq!(
        mid_events,
        vec![UiScreenLifecycleEvent::PreloadRequested {
            screen_id: "shop".to_string(),
            assets: vec![AssetGuid(101), AssetGuid(102)],
        }]
    );
    let done_events = ctrl_block.step(0.25, false);
    assert_eq!(
        done_events,
        vec![
            UiScreenLifecycleEvent::Deactivated {
                screen_id: "home".to_string()
            },
            UiScreenLifecycleEvent::Activated {
                screen_id: "shop".to_string()
            },
        ]
    );
    assert!(!ctrl_block.is_transitioning());

    // 2. AllowCancelAndReverse winds back an active push cleanly when Back fires mid-transition.
    let mut ctrl_rev = UiScreenFlowController::from_asset(build_sample_flow(
        TransitionInputPolicy::AllowCancelAndReverse,
    ))
    .expect("init reverse flow");
    let _ = ctrl_rev.drain_events();
    assert_eq!(ctrl_rev.push("shop", None), UiFlowOpOutcome::Executed);
    let _ = ctrl_rev.step(0.2, false);
    assert_eq!(
        ctrl_rev.stack().last().map(|s| s.phase),
        Some(UiActivatablePhase::Entering { progress: 0.5 })
    );
    assert_eq!(ctrl_rev.back(None), UiFlowOpOutcome::ReversedMidTransition);
    let rev_done = ctrl_rev.step(0.25, false);
    assert_eq!(ctrl_rev.current_screen(), Some("home"));
    assert_eq!(
        rev_done,
        vec![
            UiScreenLifecycleEvent::Deactivated {
                screen_id: "shop".to_string()
            },
            UiScreenLifecycleEvent::UnloadRequested {
                screen_id: "shop".to_string(),
                assets: vec![AssetGuid(101), AssetGuid(102)],
            },
        ]
    );

    // 3. QueueNext buffers transitions up to MAX_QUEUED_FLOW_TRANSITIONS and drains cleanly.
    let mut ctrl_queue =
        UiScreenFlowController::from_asset(build_sample_flow(TransitionInputPolicy::QueueNext))
            .expect("init queue flow");
    let _ = ctrl_queue.drain_events();
    assert_eq!(ctrl_queue.push("shop", None), UiFlowOpOutcome::Executed);
    assert_eq!(
        ctrl_queue.push("confirm_modal", None),
        UiFlowOpOutcome::Queued
    );
    assert_eq!(ctrl_queue.queued_count(), 1);
    for _ in 0..MAX_QUEUED_FLOW_TRANSITIONS {
        // Fill remaining capacity then reject overflow.
        let _ = ctrl_queue.pop(None);
    }
    assert_eq!(ctrl_queue.pop(None), UiFlowOpOutcome::RejectedQueueFull);

    // Stepping with reduce_motion = true resolves active + queued transitions instantaneously.
    let _ = ctrl_queue.step(0.016, true);
    assert!(!ctrl_queue.is_transitioning());
}

#[test]
fn aeuiflow_asset_roundtrip_and_negative_validation_guards() {
    let flow = build_sample_flow(TransitionInputPolicy::BlockDuringTransition);
    let json = flow.to_json().expect("serialize flow");
    let decoded = UiFlowAsset::from_json(&json).expect("reload flow");
    assert_eq!(flow, decoded);

    // Reject wrong asset kind (e.g. Style instead of Flow).
    let mut wrong_kind = flow.clone();
    wrong_kind.header = UiAssetHeader::new(UiAssetKind::Style);
    let wrong_json = wrong_kind.to_json().expect("serialize wrong kind");
    assert!(matches!(
        UiFlowAsset::from_json(&wrong_json),
        Err(UiFlowError::Header(UiAssetHeaderError::KindMismatch { .. }))
    ));

    // Reject missing initial_screen and negative transition duration.
    let mut missing_init = flow.clone();
    missing_init.initial_screen = "nonexistent".to_string();
    assert!(matches!(
        missing_init.validate(),
        Err(UiFlowError::MissingInitialScreen(_))
    ));

    let mut bad_duration = flow;
    bad_duration.default_transition.duration_sec = -0.5;
    assert!(matches!(
        bad_duration.validate(),
        Err(UiFlowError::InvalidTransitionDuration)
    ));

    // Reject popping root screen and NaN step dt safety.
    let mut ctrl = UiScreenFlowController::from_asset(build_sample_flow(
        TransitionInputPolicy::BlockDuringTransition,
    ))
    .expect("init");
    let _ = ctrl.drain_events();
    assert_eq!(ctrl.pop(None), UiFlowOpOutcome::RejectedRootPop);
    assert_eq!(ctrl.back(None), UiFlowOpOutcome::RejectedBackDisallowed);
    assert!(ctrl.step(f32::NAN, false).is_empty());
}
