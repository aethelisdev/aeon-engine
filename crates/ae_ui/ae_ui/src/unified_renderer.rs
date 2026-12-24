// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified parallel-ready runtime UI GPU renderer (`U4.1a`) uniting quads, textured widgets,
//! inline Rich Text icons, and rasterized text glyphs in a single Z-ordered scissor &
//! pass-splitting (`LoadOp::Load`) pipeline for both screen-space and `WorldSpace` canvases.

pub mod atlas_allocator;
pub mod backdrop_blur;
pub mod bindless;
pub mod dyslexia_font;
pub mod frame_snapshot;
mod glyph_atlas_host;
pub mod glyph_cache;
mod gpu_helpers;
pub mod gpu_profiler;
pub mod image_compare;
pub mod layer_composite;
mod layer_composite_gpu;
mod layer_plan_ops;
mod mask_layer_planner;
pub mod mask_stack;
pub mod msdf_generator;
pub mod paint_effects;
mod paint_plan_ops;
pub mod parallel_paint;
pub mod pass_plan;
pub mod pass_splitter;
#[cfg(test)]
mod pass_splitter_tests;
pub mod pipeline;
pub mod renderer;
pub mod retained_layer;
pub mod shader_effect;
mod slice_encoder;
pub mod text_advanced_shape;
pub mod text_layout_cache;
pub mod text_measurer;
mod text_plan_ops;
pub mod texture_registry;

pub use atlas_allocator::{AtlasAllocatorStats, AtlasOverflowError, DynamicAtlasAllocator};
pub use backdrop_blur::{UiBackdropBlurHost, UiBackdropCapturePlan};
pub use frame_snapshot::{UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot};
pub use glyph_cache::{
    DEFAULT_GLYPH_ATLAS_SIZE, MSDF_FONT_SIZE_THRESHOLD_PX, TextRunShapeSpec, UiGlyphAtlasCache,
    UiGlyphCacheConfig, UiGlyphCacheStats, UiGlyphQuad, UiGlyphRenderMode, UiInlineIconPlacement,
    select_glyph_render_mode,
};
pub use gpu_profiler::{
    DEFAULT_MAX_PROFILED_PASSES, UiBudgetFrameSample, UiBudgetThresholds, UiBudgetWarning,
    UiBudgetWarningKind, UiGpuTimestampProfiler, compute_elapsed_ms, evaluate_ui_budget,
};
pub use image_compare::{ImageCompareError, ImageDiffReport, compare_rgba8_images};
pub use layer_composite::{
    LayerCompositeHost, UiCompositeSource, UiLayerCompositeJob, UiLayerDropShadow,
    UiLayerFilterState,
};
pub use mask_stack::{MAX_NESTED_SDF_MASKS, UiStencilBatchOp};
pub use msdf_generator::{MSDF_PX_RANGE, MSDF_REFERENCE_FONT_SIZE, generate_msdf_glyph};
pub use paint_effects::{
    PaintEffectsHost, PaintPipelineVariant, PaintVertex, UiPaintDraw, UiPaintUniforms,
};
pub use parallel_paint::{
    DEFAULT_PARALLEL_QUAD_THRESHOLD, UiBindlessBatchKey, coalesce_draw_batches_into,
    record_canvas_quads_parallel,
};
pub use pass_plan::{
    PassSplitError, PassSplitValidator, UiDrawBatch, UiPassPlan, UiPassSlice, UiPlanStep,
    UiRenderReport, UiVertex,
};
pub use pass_splitter::{PassPlanConfig, UiPlanScratch, build_pass_plan};
pub use pipeline::{
    UiPassUniforms, UiPipelineVariant, UiShaderPipelines, supports_bindless_textures,
};
pub use renderer::{UiRenderTargetSpec, UnifiedUiRenderer};
pub use retained_layer::{
    MAX_RETAINED_SURFACES, RetainedLayerCache, UiRetainedLayerPlan, cadence_expired,
    fingerprint_retained_scope,
};
pub use shader_effect::{ShaderEffectHost, UiShaderEffectJob};
pub use text_layout_cache::{
    DEFAULT_SHAPED_TEXT_CACHE_CAPACITY, ShapedTextCache, ShapedTextCacheStats,
};
pub use text_measurer::CosmicTextMeasurer;
pub use texture_registry::{
    GLYPH_ATLAS_TEXTURE_INDEX, GLYPH_MSDF_ATLAS_INDEX, UiTextureEntry, UiTextureFrameSnapshot,
    UiTextureRegistry, WHITE_TEXTURE_INDEX,
};
