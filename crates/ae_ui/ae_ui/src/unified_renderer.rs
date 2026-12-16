// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified parallel-ready runtime UI GPU renderer (`U4.1a`) uniting quads, textured widgets,
//! inline Rich Text icons, and rasterized text glyphs in a single Z-ordered scissor &
//! pass-splitting (`LoadOp::Load`) pipeline for both screen-space and `WorldSpace` canvases.

pub mod frame_snapshot;
pub mod glyph_cache;
pub mod pass_plan;
pub mod pass_splitter;
pub mod pipeline;
pub mod renderer;
pub mod texture_registry;

pub use frame_snapshot::{UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot};
pub use glyph_cache::{
    DEFAULT_GLYPH_ATLAS_SIZE, UiGlyphAtlasCache, UiGlyphQuad, UiInlineIconPlacement,
};
pub use pass_plan::{
    PassSplitError, PassSplitValidator, UiDrawBatch, UiPassPlan, UiPassSlice, UiRenderReport,
    UiVertex,
};
pub use pass_splitter::{PassPlanConfig, UiPlanScratch, build_pass_plan};
pub use pipeline::{UiPassUniforms, UiShaderPipelines};
pub use renderer::{UiRenderTargetSpec, UnifiedUiRenderer};
pub use texture_registry::{
    GLYPH_ATLAS_TEXTURE_INDEX, UiTextureEntry, UiTextureFrameSnapshot, UiTextureRegistry,
    WHITE_TEXTURE_INDEX,
};
