// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless, deterministic runtime UI core (`action_graph`, `alpha_mask`, `animation`, `binding`,
//! `dirty`, `drag_drop`, `draw_stream`, `events`, `geometry`, `gestures`, `golden`,
//! `input_glyphs`, `input_routing`, `layers`, `layout_solver`, `localization`, `navigation`,
//! `reflection`, `rich_text`, `screen_flow`, `stats`, `style`, `template`, `test_driver`,
//! `text_edit`, `trace`, `traits`, `virtual_list`, `widget`, `world_anchor`) with zero GPU,
//! windowing, or OS clipboard dependencies.

pub mod action_graph;
pub mod alpha_mask;
pub mod animation;
pub mod binding;
pub mod dirty;
pub mod drag_drop;
pub mod draw_stream;
pub mod events;
pub mod geometry;
pub mod gestures;
pub mod golden;
pub mod input_glyphs;
pub mod input_routing;
pub mod layers;
pub mod layout_solver;
pub mod localization;
pub mod navigation;
pub mod reflection;
pub mod rich_text;
pub mod screen_flow;
pub mod stats;
pub mod style;
pub mod template;
pub mod test_driver;
pub mod text_edit;
pub mod trace;
pub mod traits;
pub mod virtual_list;
pub mod widget;
pub mod world_anchor;

pub use action_graph::{
    UiActionEvent, UiActionExecutionContext, UiActionExecutionReport, UiActionGraphAsset,
    UiActionGraphError, UiActionGraphExecutor, UiActionRule, UiActionTrigger, UiActionValueSource,
    UiAnimPlayCommand, UiNoCodeAction, UiVisibilityActionMode,
};
pub use alpha_mask::{CpuAlphaHitMask, CpuAlphaHitMaskRegistry};
pub use animation::{
    UiAnimClipAsset, UiAnimError, UiAnimEventMarker, UiAnimFiredEvent, UiAnimPlayer,
    UiAnimPropertyTarget, UiAnimStepReport, UiAnimTrack, UiAnimValue, UiEasing, UiKeyframe,
    UiPerGlyphEffectKind, UiPerGlyphSample, UiPlaybackWrapMode, UiSharedElementMorph, UiSpring,
    UiSpring2D, UiSpringConfig, UiStaggerConfig, UiStateMachine, UiStateSnapshot,
    UiStateTransitionSpec, UiTextAnimator, UiTween, UiVisualState, eval_easing,
};
pub use binding::{
    BindingDiagnostic, BindingDiagnosticKind, BindingDiagnosticSeverity, MAX_PROPAGATION_PASSES,
    UiBinding, UiBindingEngine, UiBindingError, UiBindingExpr, UiBindingMode, UiBindingStepReport,
    UiBindingTarget, UiCollectionDelta, UiConverterChain, UiObservableCollection, UiObservableItem,
    UiPathSegment, UiPropertyPath, UiValueConverter, UiViewModel, UiViewModelValue,
    UiViewModelWriteOutcome,
};
pub use dirty::{DirtyReason, EntityDirtyRecord, UiDirtyTracker};
pub use drag_drop::{
    UiDragCancelReason, UiDragDropController, UiDragEvent, UiDragPayload, UiDragPayloadKind,
    UiDragSession, UiDropAcceptance,
};
pub use draw_stream::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad,
    ResolvedUiTextRun, ResolvedUiTriangle, UiDrawStreamContext, build_resolved_draw_stream,
    canonicalize_f32,
};
pub use events::{
    AffineMatrix2D, ResolvedHitTransform, UiAdvancedHitContext, UiAdvancedHitOutcome,
    UiAdvancedHitProbe, UiEventControl, UiEventKind, UiEventPhase, UiEventTrace, UiEventTraceEntry,
    UiRoutedEvent, WorldSpaceCanvasPlane, WorldSpaceRay, WorldSpaceRayHit,
    compute_hierarchy_transforms_2d, dispatch_dom_event, hit_test_advanced,
    project_world_ray_to_canvas_px,
};
pub use geometry::{
    UiQuadGeometry, UiRadialFillDirection, UiRadialOrigin, UiTriangleGeometry,
    generate_nine_slice_quads, generate_preserve_aspect_quad, generate_radial_360_triangles,
    generate_tiled_quads,
};
pub use gestures::{
    ActiveTouchSlot, MultiTouchGestureRecognizer, UiGestureConfig, UiGestureEvent, UiTouchPhase,
    UiTouchPointerSample,
};
pub use golden::{
    CURRENT_GOLDEN_SNAPSHOT_VERSION, CURRENT_INPUT_RECORDING_VERSION, InputReplay,
    LayoutTreeNodeSnapshot, LayoutTreeSnapshot, UiGoldenDiff, UiGoldenError, UiGoldenMismatch,
    UiGoldenMismatchKind, UiGoldenSnapshot, UiInputRecorder, UiInputRecording,
    UiRecordedInputEvent, UiRecordedInputKind, UiReplayError, UiReplayStepReport,
    compare_golden_snapshots, compute_golden_digest_fnv1a,
};
pub use input_glyphs::{
    UiDeviceCursorPolicy, UiInputDeviceFamily, UiInputGlyphEntry, UiInputGlyphSet,
    UiResolvedActionSlot, render_rich_text_with_action_prompts, resolve_rich_text_action_glyphs,
};
pub use input_routing::{
    HoldToConfirmConfig, HoldToConfirmPhase, HoldToConfirmTracker, UiActionRouter,
    UiActionRoutingOutcome, UiInputContextEntry, UiInputContextTier, UiLogicalAction,
};
pub use layers::{
    LocalPlayerId, UiFocusChangeReason, UiFocusManager, UiLayerEntry, UiLayerKind, UiLayerStack,
    UiPlayerFocusState, is_descendant_or_self, is_node_focusable,
};
pub use layout_solver::{
    SafeAreaInsets, SolvedCanvasLayout, SolvedNodeLayout, UiLayoutAlign, UiLayoutFlow,
    UiLayoutFlowKind, UiLayoutJustify, UiLayoutSolveContext, UiLayoutSolver,
};
pub use localization::{
    UiLocaleApplyReport, UiLocaleAsset, UiLocaleError, UiLocalizationManager, UiLocalizedText,
    format_localized_template,
};
pub use navigation::{
    UiNavDirection, UiNavLinks, UiNavMode, UiNavStepOutcome, UiShoulderDirection, UiVirtualCursor,
    UiVirtualListNavHost, UiVirtualListNavOutcome, step_directional_navigation,
    step_shoulder_tab_cycle, step_tab_group_cycle, step_virtual_list_navigation,
};
pub use reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind,
    UiPropertyMetadata, UiPropertyValue, UiReflectionError, UiWidgetRegistration, UiWidgetRegistry,
    UiWidgetStateEnvelope, get_prop_from_table, set_prop_in_table,
};
pub use rich_text::{
    FittedRichTextResult, ParsedRichText, RichTextLinkSpan, RichTextSegment, RichTextStyleState,
    UiTextOptions, UiTextOverflowMode, apply_pseudo_localization, measure_and_fit_rich_text,
    parse_rich_text,
};
pub use screen_flow::{
    MAX_QUEUED_FLOW_TRANSITIONS, TransitionInputPolicy, UiActivatablePhase, UiFlowAsset,
    UiFlowError, UiFlowNavMode, UiFlowOpOutcome, UiFlowRoute, UiFlowTransitionSpec,
    UiScreenDescriptor, UiScreenFlowController, UiScreenLifecycleEvent, UiScreenStackEntry,
};
pub use stats::UiFrameStats;
pub use style::{
    StyleRuleOrigin, StyleSourceTrace, UiCombinator, UiCompoundSelector, UiInteractionState,
    UiPseudoClass, UiSelector, UiSelectorError, UiSpecificity, UiStyleApplyReport,
    UiStyleDeclValue, UiStyleEngine, UiStyleOverrideMask, UiStyleProperty, UiStyleRef, UiStyleRule,
    UiStyleRuleDecl, UiStyleSheetAsset, UiThemeAsset, UiThemeError, UiThemeMode, UiTokenValue,
};
pub use template::{
    UiExposedPropBindingTarget, UiExposedPropDef, UiExposedPropValue, UiResolvedTemplateNode,
    UiResolvedTemplateState, UiTemplateApplyReport, UiTemplateAsset, UiTemplateError,
    UiTemplateNodeSnapshot, UiVariantAxis, UiVariantPatchOp, UiVariantRule, UiVariantSet,
    apply_template_to_world, compute_property_override_diff, resolve_template_instance,
};
pub use test_driver::{
    DeterministicPrng, UiFuzzConfig, UiFuzzReport, UiLayoutInvariantViolation, UiTestDriver,
    run_layout_fuzz_suite, run_primitives_fuzz_suite, run_rich_text_fuzz_suite,
};
pub use text_edit::{
    UiCaretMotion, UiImeEvent, UiTextEditConfig, UiTextEditOutcome, UiTextEditState,
    UiTextInputCommand, UiTextSelection, clamp_to_char_boundary,
    compute_soft_keyboard_viewport_shift,
};
pub use trace::{UiHitTestProbe, UiHitTestRejectReason, UiInspectorTrace};
pub use traits::{
    MemoryClipboard, MonospaceMockTextMeasurer, UiClipboard, UiFeedbackEvent, UiFeedbackQueue,
    UiMeasuredText, UiTextMeasureRequest, UiTextMeasurer,
};
pub use virtual_list::{
    FenwickExtentTree, UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation,
    VirtualSlotAssignment,
};
pub use widget::{
    ATOMIC_WIDGET_SCHEMA_VERSION, AtomicWidgetCommand, AtomicWidgetInteractionContext,
    AtomicWidgetInteractionOutcome, KeybindCapture, TextInputDispatchContext, UiActionBarSubtree,
    UiColorPickerSubtree, UiContextMenuSubtree, UiDropdownSubtree, UiKeybindSubtree,
    UiRadialMenuSubtree, UiResolvedWidgetStyle, UiScrollBarSubtree, UiScrollViewSubtree,
    UiSemanticChecked, UiSemanticRole, UiSemantics, UiSplitterSubtree, UiTableSubtree,
    UiTabsSubtree, UiToastSubtree, UiTooltipSubtree, UiTreeViewSubtree, UiVirtualJoystickSubtree,
    UiVirtualListSubtree, UiVirtualListSyncStats, UiWidget, UiWidgetContext, begin_keybind_listen,
    build_color_picker_template, commit_keybind_capture, dismiss_popups_on_outside_click,
    dispatch_atomic_widget_command, dispatch_text_input_command, format_text_input_display,
    open_context_menu, open_radial_menu, rebuild_treeview_rows, register_atomic_widgets,
    resolve_option_group_entity, select_dropdown_option, select_tab_index, set_dropdown_open,
    sort_table_column, spawn_action_bar_subtree, spawn_color_picker_subtree,
    spawn_context_menu_subtree, spawn_dropdown_subtree, spawn_joystick_subtree,
    spawn_keybind_subtree, spawn_radial_menu_subtree, spawn_scrollbar_subtree,
    spawn_scrollview_subtree, spawn_splitter_subtree, spawn_table_subtree, spawn_tabs_subtree,
    spawn_toast_subtree, spawn_tooltip_subtree, spawn_treeview_subtree, spawn_virtual_list_subtree,
    step_toast_lifetime, step_tooltip_hover, sync_action_bar_with_glyphs,
    sync_color_picker_from_child, sync_color_picker_to_subtree, sync_joystick_subtree,
    sync_scrollbar_subtree, sync_scrollview_subtree, sync_splitter_subtree, sync_virtual_list_pool,
    text_edit_config_from_input, toggle_treeview_node,
};
pub use world_anchor::{
    UiWorldAnchorOutput, UiWorldAnchorProjectionInput, project_world_anchor,
    resolve_world_anchor_world_pos,
};
