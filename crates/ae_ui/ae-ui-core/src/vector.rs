// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless, deterministic 2D Bezier path flattening, SVG path parsing, ear-clipping fill
//! triangulation, and miter-clamped stroke expansion (`U4.2b`).

pub mod flatten;
pub mod svg_parse;
#[cfg(test)]
mod tests;
pub mod triangulate;

pub use flatten::{UiSubpath, flatten_vector_commands};
pub use svg_parse::{MAX_SVG_PATH_COMMANDS, UiVectorParseError, parse_svg_path};
pub use triangulate::{
    UiVectorMesh, UiVectorTriangle, expand_subpath_stroke, tessellate_vector_canvas,
    tessellate_vector_canvas_checked, tessellate_vector_shape, triangulate_closed_subpath,
};
