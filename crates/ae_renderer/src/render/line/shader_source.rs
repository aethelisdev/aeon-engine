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
    out: &mut Vec<(u32, naga::Handle<naga::Type>)>,
) {
    if let naga::TypeInner::Struct { members, .. } = &module.types[ty_handle].inner {
        for member in members {
            if let Some(naga::Binding::Location { location, .. }) = member.binding {
                out.push((location, member.ty));
            }
        }
    }
}

fn expected_vertex_vector_size(location: u32) -> Option<naga::VectorSize> {
    match location {
        0 => Some(naga::VectorSize::Tri),
        1 | 4 | 5 => Some(naga::VectorSize::Quad),
        2 | 3 | 6 => Some(naga::VectorSize::Bi),
        _ => None,
    }
}

fn is_float_vector_of_size(
    module: &naga::Module,
    ty_handle: naga::Handle<naga::Type>,
    expected: naga::VectorSize,
) -> bool {
    matches!(
        &module.types[ty_handle].inner,
        naga::TypeInner::Vector {
            size,
            scalar: naga::Scalar {
                kind: naga::ScalarKind::Float,
                width: 4,
            },
        } if *size == expected
    )
}

fn validate_vertex_inputs(
    module: &naga::Module,
    vs_ep: &naga::EntryPoint,
    lighting_mode: LineLightingMode,
) -> Result<(), CustomShaderValidationError> {
    let mut inputs = Vec::new();
    for arg in &vs_ep.function.arguments {
        match arg.binding {
            Some(naga::Binding::Location { location, .. }) => inputs.push((location, arg.ty)),
            None => collect_input_locations(module, arg.ty, &mut inputs),
            Some(naga::Binding::BuiltIn(_)) => {}
        }
    }
    for (loc, ty) in inputs {
        let allowed = match lighting_mode {
            LineLightingMode::Unlit => loc <= 3 || loc == 6,
            LineLightingMode::Lit => loc <= 6,
        };
        if !allowed {
            return Err(CustomShaderValidationError {
                message: format!(
                    "vertex input @location({loc}) is not allowed for {lighting_mode:?} pipelines"
                ),
            });
        }
        if let Some(expected_size) = expected_vertex_vector_size(loc)
            && !is_float_vector_of_size(module, ty, expected_size)
        {
            return Err(CustomShaderValidationError {
                message: format!(
                    "vertex input @location({loc}) must be a float vector of size {expected_size:?}"
                ),
            });
        }
    }
    Ok(())
}

fn validate_fragment_output(
    module: &naga::Module,
    fs_ep: &naga::EntryPoint,
) -> Result<(), CustomShaderValidationError> {
    let Some(res) = fs_ep.function.result.as_ref() else {
        return Err(CustomShaderValidationError {
            message: "fragment entry point must return @location(0) vec4<f32>".to_string(),
        });
    };
    let matches_loc0 = |binding: &Option<naga::Binding>, ty: naga::Handle<naga::Type>| {
        matches!(binding, Some(naga::Binding::Location { location: 0, .. }))
            && is_float_vector_of_size(module, ty, naga::VectorSize::Quad)
    };
    let valid = match &res.binding {
        Some(_) => matches_loc0(&res.binding, res.ty),
        None => match &module.types[res.ty].inner {
            naga::TypeInner::Struct { members, .. } => {
                members.iter().any(|m| matches_loc0(&m.binding, m.ty))
            }
            _ => false,
        },
    };
    if !valid {
        return Err(CustomShaderValidationError {
            message: "fragment entry point must output @location(0) vec4<f32>".to_string(),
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
        (1, 3 | 5 | 6) | (3, 1 | 5..=9) => Some(Texture2DFloat),
        (1, 4 | 7) | (3, 2 | 10 | 11) => Some(SamplerFiltering),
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

fn expected_uniform_size(group: u32, binding: u32) -> Option<u32> {
    match (group, binding) {
        (3, 0) => Some(core::mem::size_of::<super::uniforms::LineDrawUniform>() as u32),
        (3, 4) => Some(core::mem::size_of::<ae_pbr::PbrMaterialUniform>() as u32),
        _ => None,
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
        if let Some(expected_bytes) = expected_uniform_size(rb.group, rb.binding) {
            let actual_bytes = module.types[global.ty].inner.size(module.to_ctx());
            if actual_bytes != expected_bytes {
                return Err(CustomShaderValidationError {
                    message: format!(
                        "uniform @group({}) @binding({}) size mismatch: shader declares {actual_bytes} B, expected {expected_bytes} B",
                        rb.group, rb.binding
                    ),
                });
            }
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
    let fs_ep = module
        .entry_points
        .iter()
        .find(|ep| ep.stage == naga::ShaderStage::Fragment && ep.name == fs_entry);
    let Some(vs_ep) = vs_ep else {
        return Err(CustomShaderValidationError {
            message: format!(
                "missing required entry points (vertex='{vs_entry}': false, fragment='{fs_entry}': {})",
                fs_ep.is_some()
            ),
        });
    };
    let Some(fs_ep) = fs_ep else {
        return Err(CustomShaderValidationError {
            message: format!(
                "missing required entry points (vertex='{vs_entry}': true, fragment='{fs_entry}': false)"
            ),
        });
    };

    validate_vertex_inputs(&module, vs_ep, lighting_mode)?;
    validate_fragment_output(&module, fs_ep)?;
    validate_global_bindings(&module, depth_mode)
}
