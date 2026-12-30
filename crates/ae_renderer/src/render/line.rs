// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU shader composition, bind-group layouts, dual samplers, and pipeline cache
//! for unified 2D/3D [`ae_plugin_api::LineRenderer`] ribbons.

pub mod bindings;
pub mod color_prep;
#[cfg(test)]
pub(crate) mod gpu_tests;
#[cfg(test)]
mod gpu_tests_lit;
pub mod mesh_cache;
pub mod pipeline_cache;
pub mod shader_source;
pub mod shadow_prep;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_cache;
pub mod uniforms;

pub use bindings::{
    Group1CutoutBgKey, LineBindGroupLayouts, LineDrawBindGroupDesc, LineMaterialTextures,
    LineSamplers, LineShadowCutoutBindGroupDesc, create_line_draw_bind_group,
    create_line_shadow_cutout_bind_group, create_line_shadow_uniform_bind_group,
    resolve_line_pbr_material_uniform,
};
pub use color_prep::{
    LineColorDraw, LineColorPrepContext, LineColorPrepScratch, LineDepthTargetKey,
    LineDrawBindGroupKey, line_view_params_from_camera, prepare_line_color_draws,
    record_opaque_cutout_line_prepass, record_single_line_color_draw, resolve_line_draw_sort_key,
};
pub use mesh_cache::{
    LineGpuBuffers, LineMeshCache, LineMeshCacheStats, LinePrepareDesc, LineStaticCacheKey,
    LineViewId,
};
pub use pipeline_cache::{LinePipelineCache, LinePipelineLayouts};
pub use shader_source::{
    CustomShaderValidationError, LINE_PREPASS_SHADER_SOURCE, LINE_SHADOW_SHADER_SOURCE,
    build_line_shader_source, validate_custom_line_shader,
};
pub use shadow_prep::{
    ExtractedLineItem, LineShadowDraw, LineShadowPrepContext, LineShadowPrepScratch,
    extract_lines_from_world, extract_lines_from_world_culled, prepare_line_shadow_draws,
    record_line_shadow_draws_for_cascade, shadow_view_params_for_cascade,
    should_render_in_color_pass,
};
pub use uniforms::{
    LineDepthMode, LineDrawUniform, LinePassKind, LinePipelineKey, LineRenderModeKey,
    LineSamplerMode, line_blend_state, line_depth_stencil_state, line_lighting_vertex_layout,
    line_shadow_depth_bias, line_vertex_layout,
};
