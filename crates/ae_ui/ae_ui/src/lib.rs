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
//! - [`runtime_ui`]: Production runtime UI execution pass, overlay, input, and world anchors.
//! - [`hud`]: Gameplay HUD layout resolver, pause menu canvas/state, and digest telemetry.
//! - [`unified_renderer`]: Parallel-ready GPU UI renderer grouped into `effects`, `pass`, `text`,
//!   `textures`, and `shaders`.

pub mod accesskit_bridge;
pub mod hud;
pub mod live_debugger;
pub mod runtime_ui;
pub mod unified_renderer;

pub(crate) use hud::pause_canvas;
pub use hud::{layout, pause_menu, play_digest};
pub(crate) use runtime_ui::{anchors as runtime_ui_anchors, debug as runtime_ui_debug};
pub use runtime_ui::{
    input as runtime_ui_input, overlay as runtime_overlay, pass as runtime_ui_pass,
    stream_ctx as runtime_ui_stream_ctx,
};

pub use accesskit;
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
pub use hud::{
    InGamePauseState, PauseMenuUiTag, UiDrawCommand, UiLayoutResolver, compute_play_hud_digest,
    hud_text_tag,
};
pub use live_debugger::{
    MAX_EVENT_TRACE_HISTORY, UiDebuggerState, UiEventStepSummary, UiNodeDebugReport,
    format_dirty_reason, format_event_phase, format_reject_reason, format_style_origin_summary,
};
pub use runtime_ui::{
    LIVE_VIEWPORT_SURFACE_ID, OverlayRenderConfig, OverlayTouchPhase, RuntimeHudOverlay,
    RuntimePauseAction, RuntimeUiInputState, RuntimeUiRenderTarget, UnifiedRuntimeUiPass,
    default_ui_widget_registry, default_ui_widget_registry_arc, is_canvas_group_chain_interactable,
    ui_hdr_for_format, ui_quality_tier_from_render_flags, world_has_ui_canvas,
};
pub use runtime_ui_anchors::register_ui_extension_components;
pub use unified_renderer::{
    AtlasAllocatorStats, AtlasOverflowError, CosmicTextMeasurer, DynamicAtlasAllocator,
    MAX_RETAINED_SURFACES, PassPlanConfig, PassSplitError, PassSplitValidator, RetainedLayerCache,
    ShapedTextCache, ShapedTextCacheStats, TextRunShapeSpec, UiBindlessBatchKey,
    UiCanvasProjection, UiDrawBatch, UiFrameCanvasPacket, UiFrameSnapshot, UiGlyphAtlasCache,
    UiGlyphCacheConfig, UiGlyphCacheStats, UiGlyphRenderMode, UiPassPlan, UiPassSlice,
    UiRenderReport, UiRenderTargetSpec, UiRetainedLayerPlan, UiTextureEntry,
    UiTextureFrameSnapshot, UiTextureRegistry, UiVertex, UnifiedUiRenderer, build_pass_plan,
    coalesce_draw_batches_into, preload_system_fonts_in_background, record_canvas_quads_parallel,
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
        parse_guid_u128, wrap_text_uax14,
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
