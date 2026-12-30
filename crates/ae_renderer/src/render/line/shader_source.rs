// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular WGSL source composition and synchronous `naga` ABI validation for built-in and
//! user-supplied `custom_shader` ribbon modules.

use super::uniforms::LineDepthMode;
use ae_plugin_api::LineLightingMode;

/// Standalone WGSL source for opaque depth-only and cutout `ShadowDepth` line pipelines.
pub const LINE_SHADOW_SHADER_SOURCE: &str = include_str!("../../shaders/line_shadow.wgsl");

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

fn validate_global_bindings(
    module: &naga::Module,
    depth_mode: LineDepthMode,
) -> Result<(), CustomShaderValidationError> {
    for (_, global) in module.global_variables.iter() {
        let Some(rb) = global.binding else {
            continue;
        };
        if rb.group > 3 {
            return Err(CustomShaderValidationError {
                message: format!("binding @group({}) exceeds WebGPU 0..=3 limit", rb.group),
            });
        }
        if rb.group == 3 && rb.binding == 3 {
            let ty_inner = &module.types[global.ty].inner;
            match (depth_mode, ty_inner) {
                (LineDepthMode::Disabled, _) => {
                    return Err(CustomShaderValidationError {
                        message:
                            "depth-free Opaque/Cutout shader must not bind @group(3) @binding(3)"
                                .to_string(),
                    });
                }
                (
                    LineDepthMode::SingleSample,
                    naga::TypeInner::Image {
                        class: naga::ImageClass::Depth { multi: false },
                        ..
                    },
                )
                | (
                    LineDepthMode::Multisampled,
                    naga::TypeInner::Image {
                        class: naga::ImageClass::Depth { multi: true },
                        ..
                    },
                ) => {}
                _ => {
                    return Err(CustomShaderValidationError {
                        message: format!(
                            "@group(3) @binding(3) depth image type does not match {depth_mode:?}"
                        ),
                    });
                }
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
