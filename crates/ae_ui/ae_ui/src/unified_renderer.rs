// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified parallel-ready runtime UI GPU renderer organized into cohesive domain submodules:
//! - [`effects`]: backdrop blur, isolated layer compositing, masks, paint/shader effects, retained cache.
//! - [`pass`]: frame snapshots, pass planning/splitting, parallel quad paint, GPU pipelines, profiler.
//! - [`text`]: dual glyph atlases, MSDF generation, shaping cache, bundled fonts, path/ruby layout.
//! - [`textures`]: dynamic atlas allocator, texture registry, optional bindless descriptor pool.

pub mod effects;
pub mod pass;
pub mod text;
pub mod textures;

pub use effects::{
    backdrop_blur, layer_composite, mask_stack, paint_effects, retained_layer, shader_effect,
};
pub(crate) use effects::{layer_composite_gpu, layer_plan_ops, mask_layer_planner, paint_plan_ops};
pub use pass::{
    frame_snapshot, gpu_profiler, image_compare, parallel_paint, pass_plan, pass_splitter,
    pipeline, renderer,
};
pub(crate) use pass::{gpu_helpers, slice_encoder};
pub use text::{
    dyslexia_font, glyph_cache, msdf_generator, text_advanced_shape, text_layout_cache,
    text_measurer,
};
pub(crate) use text::{glyph_atlas_host, text_plan_ops};
pub use textures::{atlas_allocator, bindless, texture_registry};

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
pub use text_measurer::{CosmicTextMeasurer, preload_system_fonts_in_background};
pub use texture_registry::{
    GLYPH_ATLAS_TEXTURE_INDEX, GLYPH_MSDF_ATLAS_INDEX, UiTextureEntry, UiTextureFrameSnapshot,
    UiTextureRegistry, WHITE_TEXTURE_INDEX,
};
