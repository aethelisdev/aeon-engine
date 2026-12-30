// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular WGSL source composition and synchronous `naga` ABI validation for built-in and
//! user-supplied `custom_shader` ribbon modules.

use super::uniforms::LineDepthMode;
use ae_plugin_api::LineLightingMode;

/// Standalone WGSL source for opaque depth-only and cutout `ShadowDepth` line pipelines.
pub const LINE_SHADOW_SHADER_SOURCE: &str = include_str!("../../shaders/line_shadow.wgsl");

/// Standalone WGSL source for `1x` Depth + Octahedral Normal/Roughness Z-Prepass line pipelines.
pub const LINE_PREPASS_SHADER_SOURCE: &str = include_str!("../../shaders/line_prepass.wgsl");

const LINE_COLOR_NO_DEPTH_SOURCE: &str = concat!(
    include_str!("../../shaders/line_common.wgsl"),
    "\n",
    include_str!("../../shaders/line_depth_none.wgsl"),
    "\n",
    include_str!("../../shaders/line_ribbon.wgsl"),
);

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
        LineDepthMode::Disabled => LINE_COLOR_NO_DEPTH_SOURCE,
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

fn collect_input_locations(
    module: &naga::Module,
    ty_handle: naga::Handle<naga::Type>,
    out: &mut Vec<u32>,
) {
    if let naga::TypeInner::Struct { members, .. } = &module.types[ty_handle].inner {
        for member in members {
            if let Some(naga::Binding::Location { location, .. }) = member.binding {
                out.push(location);
            }
        }
    }
}

fn validate_vertex_inputs(
    module: &naga::Module,
    vs_ep: &naga::EntryPoint,
    lighting_mode: LineLightingMode,
) -> Result<(), CustomShaderValidationError> {
    let mut locations = Vec::new();
    for arg in &vs_ep.function.arguments {
        match arg.binding {
            Some(naga::Binding::Location { location, .. }) => locations.push(location),
            None => collect_input_locations(module, arg.ty, &mut locations),
            Some(naga::Binding::BuiltIn(_)) => {}
        }
    }
    let max_allowed = match lighting_mode {
        LineLightingMode::Unlit => 3,
        LineLightingMode::Lit => 5,
    };
    if let Some(&bad) = locations.iter().find(|&&loc| loc > max_allowed) {
        return Err(CustomShaderValidationError {
            message: format!(
                "vertex input @location({bad}) exceeds allowed range 0..={max_allowed} for {lighting_mode:?}"
            ),
        });
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpectedBindingKind {
    UniformBuffer,
    Texture2DFloat,
    TextureCubeFloat,
    TextureDepth2D { multi: bool },
    TextureDepth2DArray,
    SamplerFiltering,
    SamplerComparison,
}

fn expected_binding_kind(
    group: u32,
    binding: u32,
    depth_mode: LineDepthMode,
) -> Option<ExpectedBindingKind> {
    use ExpectedBindingKind::*;
    match (group, binding) {
        (0, 0 | 1) | (1, 0 | 8) | (2, 2) | (3, 0 | 4) => Some(UniformBuffer),
        (1, 1 | 2) => Some(TextureCubeFloat),
        (1, 3 | 5 | 6) | (3, 1 | 5..=8) => Some(Texture2DFloat),
        (1, 4 | 7) | (3, 2) => Some(SamplerFiltering),
        (2, 0) => Some(TextureDepth2DArray),
        (2, 1) => Some(SamplerComparison),
        (3, 3) => match depth_mode {
            LineDepthMode::Disabled => None,
            LineDepthMode::SingleSample => Some(TextureDepth2D { multi: false }),
            LineDepthMode::Multisampled => Some(TextureDepth2D { multi: true }),
        },
        _ => None,
    }
}

fn matches_binding_kind(
    module: &naga::Module,
    global: &naga::GlobalVariable,
    expected: ExpectedBindingKind,
) -> bool {
    let ty = &module.types[global.ty].inner;
    match expected {
        ExpectedBindingKind::UniformBuffer => {
            matches!(global.space, naga::AddressSpace::Uniform)
        }
        ExpectedBindingKind::Texture2DFloat => matches!(
            ty,
            naga::TypeInner::Image {
                dim: naga::ImageDimension::D2,
                arrayed: false,
                class: naga::ImageClass::Sampled {
                    kind: naga::ScalarKind::Float,
                    multi: false,
                },
            }
        ),
        ExpectedBindingKind::TextureCubeFloat => matches!(
            ty,
            naga::TypeInner::Image {
                dim: naga::ImageDimension::Cube,
                arrayed: false,
                class: naga::ImageClass::Sampled {
                    kind: naga::ScalarKind::Float,
                    multi: false,
                },
            }
        ),
        ExpectedBindingKind::TextureDepth2D { multi } => matches!(
            ty,
            naga::TypeInner::Image {
                dim: naga::ImageDimension::D2,
                arrayed: false,
                class: naga::ImageClass::Depth { multi: m },
            } if *m == multi
        ),
        ExpectedBindingKind::TextureDepth2DArray => matches!(
            ty,
            naga::TypeInner::Image {
                dim: naga::ImageDimension::D2,
                arrayed: true,
                class: naga::ImageClass::Depth { multi: false },
            }
        ),
        ExpectedBindingKind::SamplerFiltering => {
            matches!(ty, naga::TypeInner::Sampler { comparison: false })
        }
        ExpectedBindingKind::SamplerComparison => {
            matches!(ty, naga::TypeInner::Sampler { comparison: true })
        }
    }
}

fn validate_global_bindings(
    module: &naga::Module,
    depth_mode: LineDepthMode,
) -> Result<(), CustomShaderValidationError> {
    for (_, global) in module.global_variables.iter() {
        let Some(rb) = global.binding else {
            continue;
        };
        let Some(expected) = expected_binding_kind(rb.group, rb.binding, depth_mode) else {
            return Err(CustomShaderValidationError {
                message: format!(
                    "binding @group({}) @binding({}) is not permitted for {depth_mode:?}",
                    rb.group, rb.binding
                ),
            });
        };
        if !matches_binding_kind(module, global, expected) {
            return Err(CustomShaderValidationError {
                message: format!(
                    "binding @group({}) @binding({}) resource type does not match expected {expected:?}",
                    rb.group, rb.binding
                ),
            });
        }
    }
    Ok(())
}

/// Validates WGSL source text synchronously using `naga`, confirming entry-point names,
/// vertex `@location` bounds, and `@group(0..=3)` / scene-depth ABI compatibility before
/// compiling a GPU [`wgpu::RenderPipeline`].
pub fn validate_custom_line_shader(
    source: &str,
    lighting_mode: LineLightingMode,
    depth_mode: LineDepthMode,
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
    let vs_ep = module
        .entry_points
        .iter()
        .find(|ep| ep.stage == naga::ShaderStage::Vertex && ep.name == vs_entry);
    let has_fs = module
        .entry_points
        .iter()
        .any(|ep| ep.stage == naga::ShaderStage::Fragment && ep.name == fs_entry);
    let Some(vs_ep) = vs_ep else {
        return Err(CustomShaderValidationError {
            message: format!(
                "missing required entry points (vertex='{vs_entry}': false, fragment='{fs_entry}': {has_fs})"
            ),
        });
    };
    if !has_fs {
        return Err(CustomShaderValidationError {
            message: format!(
                "missing required entry points (vertex='{vs_entry}': true, fragment='{fs_entry}': false)"
            ),
        });
    }

    validate_vertex_inputs(&module, vs_ep, lighting_mode)?;
    validate_global_bindings(&module, depth_mode)
}
