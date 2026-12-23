// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime UI interaction, focus management, ScreenFlow transitions, affine/3D DOM events,
//! gamepad/touch navigation, drag-drop, and no-code action graphs (`layers`, `screen_flow`,
//! `events`, `input_routing`, `navigation`, `gestures`, `drag_drop`, `action_graph`).

pub mod action_graph;
pub mod drag_drop;
pub mod events;
pub mod gestures;
pub mod input_routing;
pub mod layers;
pub mod navigation;
pub mod screen_flow;
pub mod split_input;

pub use action_graph::{
    UiActionEvent, UiActionExecutionContext, UiActionExecutionReport, UiActionGraphAsset,
    UiActionGraphError, UiActionGraphExecutor, UiActionRule, UiActionTrigger, UiActionValueSource,
    UiAnimPlayCommand, UiNoCodeAction, UiVisibilityActionMode,
};
pub use drag_drop::{
    UiDragCancelReason, UiDragDropController, UiDragEvent, UiDragPayload, UiDragPayloadKind,
    UiDragSession, UiDropAcceptance,
};
pub use events::{
    AffineMatrix2D, ResolvedHitTransform, UiAdvancedHitContext, UiAdvancedHitOutcome,
    UiAdvancedHitProbe, UiEventControl, UiEventKind, UiEventPhase, UiEventTrace, UiEventTraceEntry,
    UiRoutedEvent, WorldSpaceCanvasPlane, WorldSpaceRay, WorldSpaceRayHit,
    compute_hierarchy_transforms_2d, dispatch_dom_event, hit_test_advanced,
    project_world_ray_to_canvas_px,
};
pub use gestures::{
    ActiveTouchSlot, MultiTouchGestureRecognizer, UiGestureConfig, UiGestureEvent, UiTouchPhase,
    UiTouchPointerSample,
};
pub use input_routing::{
    HoldToConfirmConfig, HoldToConfirmPhase, HoldToConfirmTracker, UiActionRouter,
    UiActionRoutingOutcome, UiInputContextEntry, UiInputContextTier, UiLogicalAction,
};
pub use layers::{
    LocalPlayerId, UiFocusChangeReason, UiFocusManager, UiLayerEntry, UiLayerKind, UiLayerStack,
    UiPlayerFocusState, is_descendant_or_self, is_node_focusable,
};
pub use navigation::{
    UiNavDirection, UiNavLinks, UiNavMode, UiNavStepOutcome, UiShoulderDirection, UiVirtualCursor,
    UiVirtualListNavHost, UiVirtualListNavOutcome, step_directional_navigation,
    step_shoulder_tab_cycle, step_tab_group_cycle, step_virtual_list_navigation,
};
pub use screen_flow::{
    MAX_QUEUED_FLOW_TRANSITIONS, TransitionInputPolicy, UiActivatablePhase, UiFlowAsset,
    UiFlowError, UiFlowNavMode, UiFlowOpOutcome, UiFlowRoute, UiFlowTransitionSpec,
    UiScreenDescriptor, UiScreenFlowController, UiScreenLifecycleEvent, UiScreenStackEntry,
};
pub use split_input::{
    UiInputDeviceId, UiPlayerInputRouter, UiPlayerNavContext, UiRoutedPlayerPointer,
};
