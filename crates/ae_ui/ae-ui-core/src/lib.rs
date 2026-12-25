// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Foundational headless, deterministic UI core for Aeon Engine (`traits`, `dirty`, `alpha_mask`,
//! `geometry`, `stats`, `virtual_list`, `world_anchor`, `rich_text`, `text_edit`, `input_glyphs`,
//! `layout_solver`, `trace`, `contract`, `reflection`) with zero GPU, windowing, or widget
//! implementation dependencies.

pub mod accessibility;
pub mod alpha_mask;
pub mod atlas_manifest;
pub mod bake;
pub mod color_management;
pub mod contract;
pub mod dirty;
pub mod geometry;
pub mod hierarchy;
pub mod input_feel;
pub mod input_glyphs;
pub mod layout_solver;
pub mod live_push;
pub mod particles;
pub mod quality;
pub mod reflection;
pub mod rich_text;
pub mod split_screen;
pub mod stats;
pub mod template_patch;
pub mod text_edit;
pub mod trace;
pub mod traits;
pub mod vector;
pub mod virtual_list;
pub mod world_anchor;

pub use accessibility::{
    MAX_LIVE_ANNOUNCEMENTS, MAX_TEXT_SCALE, MIN_TEXT_SCALE, NullTtsBackend, RecordingTtsBackend,
    UiAccessibilitySettings, UiColorBlindMode, UiDyslexiaFontProfile, UiHeadingLevel,
    UiLiveAnnouncement, UiLiveRegionPoliteness, UiLiveRegionQueue, UiSwitchScanMode,
    UiSwitchScanner, UiTtsBackend, mul_mat3_mat3_rows,
};
pub use alpha_mask::{CpuAlphaHitMask, CpuAlphaHitMaskRegistry};
pub use atlas_manifest::{UI_ATLAS_MANIFEST_EXTENSION, UiAtlasManifest, UiAtlasRegion};
pub use bake::{
    FontSubsetSpec, PackedUiAtlas, UiAtlasInput, bake_alpha_hit_mask_bytes,
    collect_font_subset_from_texts, pack_static_ui_atlas,
};
pub use color_management::{
    DEFAULT_HDR_PAPER_WHITE_NITS, PQ_MAX_NITS, SCRGB_REF_WHITE_NITS, UiColorGamut, UiColorSpace,
    UiHdrConfig, apply_hdr_transfer, linear_to_pq_channel, linear_to_srgb_channel, mul_mat3_rows,
    srgb_to_gamut_rows, srgb_to_linear_channel,
};
pub use contract::{
    UiResolvedWidgetStyle, UiSemanticChecked, UiSemanticRole, UiSemantics, UiWidget,
    UiWidgetAdapter, UiWidgetContext,
};
pub use dirty::{DirtyReason, EntityDirtyRecord, UiDirtyTracker};
pub use geometry::{
    UiQuadGeometry, UiRadialFillDirection, UiRadialOrigin, UiTriangleGeometry,
    generate_nine_slice_quads, generate_preserve_aspect_quad, generate_radial_360_triangles,
    generate_tiled_quads,
};
pub use hierarchy::{MAX_CANVAS_GROUP_ANCESTOR_DEPTH, is_canvas_group_chain_interactable};
pub use input_feel::{
    ScrollAxisState, ScrollFeelConfig, ScrollRefreshState, ScrollStepOutcome, StylusInputState,
    StylusPointerKind, UiCursorShape, UiCustomCursorSpec, UiShortcutBinding, UiShortcutChord,
    UiShortcutConflict, UiShortcutManager, UiShortcutModifiers,
};
pub use input_glyphs::{
    UiDeviceCursorPolicy, UiInputDeviceFamily, UiInputGlyphEntry, UiInputGlyphSet,
    UiResolvedActionSlot, render_rich_text_with_action_prompts, resolve_rich_text_action_glyphs,
};
pub use layout_solver::{
    SafeAreaInsets, SolvedCanvasLayout, SolvedNodeLayout, UiLayoutAlign, UiLayoutFlow,
    UiLayoutFlowKind, UiLayoutJustify, UiLayoutSolveContext, UiLayoutSolver,
};
pub use live_push::{
    DEFAULT_LIVE_PUSH_PORT, LIVE_PUSH_HEADER_BYTES, LIVE_PUSH_MAGIC, LIVE_PUSH_VERSION,
    MAX_LIVE_PUSH_PAYLOAD_BYTES, UiLivePushPayload, decode_live_push_frame, encode_live_push_frame,
    read_live_push_frame_from, write_live_push_frame_to,
};
pub use particles::{UiParticleInstance, UiParticlePool};
pub use quality::{UiQualityFallbackTable, UiQualityProfile, UiQualityTier};
pub use reflection::{
    UiPropWriteOutcome, UiPropertyAccessor, UiPropertyDescriptor, UiPropertyKind,
    UiPropertyMetadata, UiPropertyValue, UiReflectionError, UiWidgetRegistration, UiWidgetRegistry,
    UiWidgetStateEnvelope, get_prop_from_table, parse_guid_u128, set_prop_in_table,
};
pub use rich_text::{
    ArcLengthPath, BreakOpportunity, ColorEmojiFormat, EmojiTextSegment, FittedRichTextResult,
    InlineWidgetSpan, ParsedRichText, PathSample, RichTextLinkSpan, RichTextSegment,
    RichTextStyleState, RubyAnnotation, RubyPairLayout, TextOnPathPlacement, UiOpenTypeFeatureSet,
    UiOpenTypeFeatureTag, UiTextOptions, UiTextOverflowMode, UiWritingMode, VerticalGlyphPlacement,
    apply_pseudo_localization, classify_emoji_runs, compute_break_opportunities, is_cjk_ideograph,
    is_color_emoji_codepoint, is_line_end_prohibited, is_line_start_prohibited, is_thai_char,
    layout_ruby_pair, layout_vertical_text, measure_and_fit_rich_text, parse_rich_text,
    wrap_text_uax14,
};
pub use split_screen::{
    UiPlayerViewport, UiSplitScreenLayout, compute_split_screen_viewports, resolve_canvas_viewport,
};
pub use stats::UiFrameStats;
pub use template_patch::{
    MAX_TEMPLATE_PATCH_OPS, UI_TEMPLATE_PATCH_SCHEMA_VERSION, UiTemplatePatch,
    UiTemplatePatchError, UiTemplatePatchOp,
};
pub use text_edit::{
    UiCaretMotion, UiImeEvent, UiTextEditConfig, UiTextEditOutcome, UiTextEditState,
    UiTextInputCommand, UiTextSelection, clamp_to_char_boundary,
    compute_soft_keyboard_viewport_shift, format_text_input_display, text_edit_config_from_input,
};
pub use trace::{
    UiCpuProfiler, UiHitTestProbe, UiHitTestRejectReason, UiInspectorTrace, UiWidgetCostPhase,
    UiWidgetCpuCost,
};
pub use traits::{
    MemoryClipboard, MonospaceMockTextMeasurer, UiClipboard, UiFeedbackEvent, UiFeedbackQueue,
    UiMeasuredText, UiTextMeasureRequest, UiTextMeasurer,
};
pub use vector::{
    MAX_SVG_PATH_COMMANDS, UiSubpath, UiVectorMesh, UiVectorParseError, UiVectorTriangle,
    expand_subpath_stroke, flatten_vector_commands, parse_svg_path, tessellate_vector_canvas,
    tessellate_vector_canvas_checked, tessellate_vector_shape, triangulate_closed_subpath,
};
pub use virtual_list::{
    FenwickExtentTree, UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation,
    VirtualSlotAssignment,
};
pub use world_anchor::{
    UiWorldAnchorOutput, UiWorldAnchorProjectionInput, project_world_anchor,
    resolve_world_anchor_world_pos,
};
