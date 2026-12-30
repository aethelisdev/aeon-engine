// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU shader composition, bind-group layouts, dual samplers, and pipeline cache
//! for unified 2D/3D [`ae_plugin_api::LineRenderer`] ribbons.

pub mod bindings;
#[cfg(test)]
mod gpu_tests;
pub mod pipeline_cache;
pub mod shader_source;
#[cfg(test)]
mod tests;
pub mod uniforms;

pub use bindings::{
    LineBindGroupLayouts, LineDrawBindGroupDesc, LineMaterialTextures, LineSamplers,
    LineShadowCutoutBindGroupDesc, create_line_draw_bind_group,
    create_line_shadow_cutout_bind_group, resolve_line_pbr_material_uniform,
};
pub use pipeline_cache::{LinePipelineCache, LinePipelineLayouts};
pub use shader_source::{
    CustomShaderValidationError, LINE_SHADOW_SHADER_SOURCE, build_line_shader_source,
    validate_custom_line_shader,
};
pub use uniforms::{
    LineDepthMode, LineDrawUniform, LinePassKind, LinePipelineKey, LineRenderModeKey,
    LineSamplerMode, line_blend_state, line_depth_stencil_state, line_lighting_vertex_layout,
    line_shadow_depth_bias, line_vertex_layout,
};
