// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Aeon UI (`ae_ui`)
//!
//! Unified in-game runtime UI facade, headless ECS UI stack re-exports, GPU UI render pass
//! integration, and standalone runtime overlay.
//!
//! ## Sub-Ecosystem Architecture
//! - [`core`]: Foundational headless contracts, layout solver, rich text, editing, virtual list.
//! - [`reactive`]: Stylesheets, templates, localization, MVVM binding, animations, draw stream.
//! - [`flow`]: Layer stacks, focus, ScreenFlow, DOM events, gamepad/touch navigation, action graph.
//! - [`widgets`]: Built-in atomic and composite ECS widgets + pooled subtrees.

pub mod accesskit_bridge;
pub mod iris_builder;
pub mod iris_pass;
pub mod layout;
pub mod live_debugger;
pub mod pause_menu;
pub mod play_digest;
pub mod runtime_overlay;
mod runtime_ui_anchors;
pub mod runtime_ui_input;
pub mod runtime_ui_pass;
pub mod unified_renderer;

pub use ae_ui_core as core;
pub use ae_ui_flow as flow;
pub use ae_ui_reactive as reactive;
pub use ae_ui_widgets as widgets;

pub use accesskit_bridge::{
    AccessKitSyncSpec, ROOT_NODE_ID, UiA11yActionEvent, UiAccessKitBridge, entity_to_node_id,
    map_checked_state, map_live_politeness, map_semantic_role,
};
pub use ae_plugin_api::{
    UiAnchor, UiButton, UiCheckbox, UiElement, UiImage, UiLayoutGroup, UiLayoutType, UiPanel,
    UiProgressBar, UiRect, UiSliceMode, UiSlider, UiText, UiTextAlignment, UiTextEffects,
    UiTextInput,
};
pub use ae_ui_core::trace::{UiHitTestProbe, UiWidgetCpuCost};
pub use iris_builder::{
    TAG_PLAY_EXIT, TAG_PLAY_RESUME, build_in_game_pause_menu, build_ingame_ecs_ui,
    refresh_ingame_ecs_ui_live_texts,
};
pub use iris_pass::{IrisRenderPassParams, iris_render_pass};
pub use layout::{PauseMenuUiTag, UiDrawCommand, UiLayoutResolver};
pub use live_debugger::{
    MAX_EVENT_TRACE_HISTORY, UiDebuggerState, UiEventStepSummary, UiNodeDebugReport,
    format_dirty_reason, format_event_phase, format_reject_reason, format_style_origin_summary,
};
pub use pause_menu::InGamePauseState;
pub use play_digest::{compute_play_hud_digest, hud_text_tag};
pub use runtime_overlay::{
    OverlayRenderConfig, OverlayTouchPhase, RuntimeHudOverlay, RuntimePauseAction,
};
pub use runtime_ui_input::RuntimeUiInputState;
pub use runtime_ui_pass::{
    RuntimeUiRenderTarget, UnifiedRuntimeUiPass, default_ui_widget_registry, ui_hdr_for_format,
    ui_quality_tier_from_render_flags, world_has_ui_canvas,
};
pub use unified_renderer::{
    AtlasAllocatorStats, AtlasOverflowError, DynamicAtlasAllocator, MAX_RETAINED_SURFACES,
    PassPlanConfig, PassSplitError, PassSplitValidator, RetainedLayerCache, ShapedTextCache,
    ShapedTextCacheStats, TextRunShapeSpec, UiBindlessBatchKey, UiCanvasProjection, UiDrawBatch,
    UiFrameCanvasPacket, UiFrameSnapshot, UiGlyphAtlasCache, UiGlyphCacheConfig, UiGlyphCacheStats,
    UiGlyphRenderMode, UiPassPlan, UiPassSlice, UiRenderReport, UiRenderTargetSpec,
    UiRetainedLayerPlan, UiTextureEntry, UiTextureFrameSnapshot, UiTextureRegistry, UiVertex,
    UnifiedUiRenderer, build_pass_plan, coalesce_draw_batches_into, record_canvas_quads_parallel,
    select_glyph_render_mode,
};

/// Convenient common imports for headless and GPU runtime UI development with Aeon Engine.
pub mod prelude {
    pub use ae_ui_core::{
        ArcLengthPath, BreakOpportunity, ColorEmojiFormat, DirtyReason, InlineWidgetSpan,
        MemoryClipboard, MonospaceMockTextMeasurer, RubyAnnotation, SafeAreaInsets,
        ScrollAxisState, ScrollFeelConfig, ScrollRefreshState, ScrollStepOutcome, StylusInputState,
        StylusPointerKind, UiClipboard, UiCursorShape, UiCustomCursorSpec, UiDirtyTracker,
        UiDyslexiaFontProfile, UiFeedbackEvent, UiFeedbackQueue, UiHeadingLevel,
        UiInputDeviceFamily, UiInputGlyphSet, UiLayoutSolver, UiLiveAnnouncement,
        UiLiveRegionPoliteness, UiLiveRegionQueue, UiOpenTypeFeatureSet, UiOpenTypeFeatureTag,
        UiPropertyDescriptor, UiPropertyValue, UiQualityFallbackTable, UiQualityProfile,
        UiQualityTier, UiResolvedWidgetStyle, UiSemanticRole, UiSemantics, UiShortcutBinding,
        UiShortcutChord, UiShortcutConflict, UiShortcutManager, UiShortcutModifiers,
        UiSwitchScanMode, UiSwitchScanner, UiTextEditState, UiTextMeasurer, UiTtsBackend,
        UiVirtualListController, UiWidget, UiWidgetContext, UiWidgetRegistry, UiWritingMode,
        classify_emoji_runs, compute_break_opportunities, layout_ruby_pair, layout_vertical_text,
        wrap_text_uax14,
    };
    pub use ae_ui_flow::{
        LocalPlayerId, UiActionEvent, UiActionGraphAsset, UiActionGraphExecutor, UiActionRouter,
        UiFocusManager, UiLayerKind, UiLayerStack, UiNavDirection, UiScreenFlowController,
        dispatch_dom_event, hit_test_advanced, step_directional_navigation,
    };
    pub use ae_ui_reactive::{
        ResolvedUiDrawStream, ScrollDrivenAnimTrack, UiAnimClipAsset, UiAnimPlayer,
        UiBindingEngine, UiDrawStreamContext, UiLocaleAsset, UiLocalizationManager,
        UiMotionPathPose, UiMotionPathSampler, UiStyleEngine, UiStyleSheetAsset, UiTemplateAsset,
        UiThemeAsset, UiViewModel, build_resolved_draw_stream, compose_additive_scalar,
        compose_additive_vec4,
    };
    pub use ae_ui_widgets::register_atomic_widgets;
}
