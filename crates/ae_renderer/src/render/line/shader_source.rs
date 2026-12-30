// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular WGSL source composition and synchronous `naga` validation for built-in and
//! user-supplied `custom_shader` ribbon modules.

use super::uniforms::LineDepthMode;
use ae_plugin_api::LineLightingMode;

const LINE_COMMON_WGSL: &str = include_str!("../../shaders/line_common.wgsl");
const LINE_DEPTH_SINGLE_WGSL: &str = include_str!("../../shaders/line_depth_single.wgsl");
const LINE_DEPTH_MSAA_WGSL: &str = include_str!("../../shaders/line_depth_msaa.wgsl");
const LINE_RIBBON_WGSL: &str = include_str!("../../shaders/line_ribbon.wgsl");

/// Standalone WGSL source for opaque depth-only and cutout `ShadowDepth` line pipelines.
pub const LINE_SHADOW_SHADER_SOURCE: &str = include_str!("../../shaders/line_shadow.wgsl");

const LINE_COLOR_SINGLE_SOURCE: &str = concat!(
    include_str!("../../shaders/line_common.wgsl"),
    "\n",
    include_str!("../../shaders/line_depth_single.wgsl"),
    "\n",
    include_str!("../../shaders/line_ribbon.wgsl"),
);

const LINE_COLOR_MSAA_SOURCE: &str = concat!(
    include_str!("../../shaders/line_common.wgsl"),
    "\n",
    include_str!("../../shaders/line_depth_msaa.wgsl"),
    "\n",
    include_str!("../../shaders/line_ribbon.wgsl"),
);

/// Returns the pre-concatenated built-in WGSL shader source for `depth_mode`.
///
/// Uses zero heap allocations by selecting between compile-time `concat!` strings.
#[inline]
#[must_use]
pub const fn build_line_shader_source(depth_mode: LineDepthMode) -> &'static str {
    match depth_mode {
        LineDepthMode::SingleSample => LINE_COLOR_SINGLE_SOURCE,
        LineDepthMode::Multisampled => LINE_COLOR_MSAA_SOURCE,
    }
}

/// Returns the vertex and fragment entry-point names for `lighting_mode`.
#[inline]
#[must_use]
pub const fn line_color_entry_points(
    lighting_mode: LineLightingMode,
) -> (&'static str, &'static str) {
    match lighting_mode {
        LineLightingMode::Unlit => ("vs_unlit", "fs_unlit"),
        LineLightingMode::Lit => ("vs_lit", "fs_lit"),
    }
}

/// Validation failure returned when a `custom_shader` WGSL module violates the ribbon contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomShaderValidationError {
    /// Human-readable reason explaining why validation rejected the custom WGSL source.
    pub message: String,
}

impl core::fmt::Display for CustomShaderValidationError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CustomShaderValidationError {}

/// Validates WGSL source text synchronously using `naga` and confirms the required vertex and
/// fragment entry points exist before compiling a GPU [`wgpu::RenderPipeline`].
///
/// Prevents invalid user-authored `custom_shader` assets from triggering WGPU validation panics
/// so [`super::LinePipelineCache`] can fall back safely to the built-in ribbon shader.
pub fn validate_custom_line_shader(
    source: &str,
    lighting_mode: LineLightingMode,
) -> Result<(), CustomShaderValidationError> {
    if source.trim().is_empty() {
        return Err(CustomShaderValidationError {
            message: "custom line shader source is empty".to_string(),
        });
    }
    let module =
        naga::front::wgsl::parse_str(source).map_err(|err| CustomShaderValidationError {
            message: format!("WGSL parse error: {}", err.emit_to_string(source)),
        })?;
    let mut validator = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    );
    validator
        .validate(&module)
        .map_err(|err| CustomShaderValidationError {
            message: format!("WGSL validation error: {err}"),
        })?;

    let (vs_entry, fs_entry) = line_color_entry_points(lighting_mode);
    let has_vs = module
        .entry_points
        .iter()
        .any(|ep| ep.stage == naga::ShaderStage::Vertex && ep.name == vs_entry);
    let has_fs = module
        .entry_points
        .iter()
        .any(|ep| ep.stage == naga::ShaderStage::Fragment && ep.name == fs_entry);
    if !has_vs || !has_fs {
        return Err(CustomShaderValidationError {
            message: format!(
                "missing required entry points (vertex='{vs_entry}': {has_vs}, fragment='{fs_entry}': {has_fs})"
            ),
        });
    }
    Ok(())
}

/// Composes the built-in line common prefix with a custom WGSL body when a shader author
/// omits boilerplate `@group(0..=3)` bindings (test/preview helper).
#[must_use]
pub fn compose_line_shader_with_prefix(depth_mode: LineDepthMode, body: &str) -> String {
    let depth_src = match depth_mode {
        LineDepthMode::SingleSample => LINE_DEPTH_SINGLE_WGSL,
        LineDepthMode::Multisampled => LINE_DEPTH_MSAA_WGSL,
    };
    let mut out = String::with_capacity(LINE_COMMON_WGSL.len() + depth_src.len() + body.len() + 4);
    out.push_str(LINE_COMMON_WGSL);
    out.push('\n');
    out.push_str(depth_src);
    out.push('\n');
    out.push_str(body);
    out
}

/// Returns the canonical built-in ribbon body source (useful for shader tooling & assertions).
#[inline]
#[must_use]
pub const fn line_ribbon_body_source() -> &'static str {
    LINE_RIBBON_WGSL
}
