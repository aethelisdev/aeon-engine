// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure stateless enum-to-combobox index mappers for the `LineRenderer` Inspector card.

use ae_plugin_api::{
    LineAlignment, LineCapStyle, LineCornerStyle, LineCrossSection, LineLightingMode,
    LineMaskInteraction, LineReflectionProbeMode, LineRenderMode, LineShadowMode, LineSpace,
    LineSubdivision, LineTextureMode, LineWidthMode,
};

/// Combobox labels for [`LineSpace`].
pub(crate) const SPACE_LABELS: [&str; 2] = ["Local", "World"];
/// Combobox labels for [`LineAlignment`].
pub(crate) const ALIGNMENT_LABELS: [&str; 4] =
    ["View", "TransformZ", "FixedNormal", "ParallelTransport"];
/// Combobox labels for [`LineWidthMode`].
pub(crate) const WIDTH_MODE_LABELS: [&str; 2] = ["World", "ScreenPixels"];
/// Combobox labels for [`LineRenderMode`].
pub(crate) const RENDER_MODE_LABELS: [&str; 5] =
    ["Opaque", "Cutout", "Alpha", "Premultiplied", "Additive"];
/// Combobox labels for [`LineLightingMode`].
pub(crate) const LIGHTING_MODE_LABELS: [&str; 2] = ["Unlit", "Lit"];
/// Combobox labels for [`LineShadowMode`].
pub(crate) const SHADOW_MODE_LABELS: [&str; 4] = ["Off", "On", "TwoSided", "ShadowsOnly"];
/// Combobox labels for [`LineCornerStyle`].
pub(crate) const CORNER_STYLE_LABELS: [&str; 3] = ["Miter", "Bevel", "Round"];
/// Combobox labels for [`LineCapStyle`].
pub(crate) const CAP_STYLE_LABELS: [&str; 3] = ["Flat", "Square", "Round"];
/// Combobox labels for [`LineTextureMode`].
pub(crate) const TEXTURE_MODE_LABELS: [&str; 4] = ["Stretch", "Tile", "PerSegment", "RepeatPerSeg"];
/// Combobox labels for [`LineSubdivision`].
pub(crate) const SUBDIVISION_LABELS: [&str; 3] = ["None", "CatmullRom", "Adaptive"];
/// Combobox labels for [`LineCrossSection`].
pub(crate) const CROSS_SECTION_LABELS: [&str; 4] =
    ["Planar", "MultiPlane", "Tube", "CustomProfile"];
/// Combobox labels for [`LineMaskInteraction`].
pub(crate) const MASK_LABELS: [&str; 3] = ["None", "InsideMask", "OutsideMask"];
/// Combobox labels for [`LineReflectionProbeMode`].
pub(crate) const PROBE_LABELS: [&str; 3] = ["Off", "BlendProbes", "Single"];

/// Maps [`LineSpace`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn space_to_idx(space: LineSpace) -> usize {
    match space {
        LineSpace::Local => 0,
        LineSpace::World => 1,
    }
}

/// Maps a combobox index back to [`LineSpace`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_space(idx: usize) -> LineSpace {
    match idx {
        1 => LineSpace::World,
        _ => LineSpace::Local,
    }
}

/// Maps [`LineAlignment`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn alignment_to_idx(alignment: &LineAlignment) -> usize {
    match alignment {
        LineAlignment::View => 0,
        LineAlignment::TransformZ => 1,
        LineAlignment::FixedNormal(_) => 2,
        LineAlignment::ParallelTransport { .. } => 3,
    }
}

/// Maps a combobox index back to [`LineAlignment`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_alignment(idx: usize) -> LineAlignment {
    match idx {
        1 => LineAlignment::TransformZ,
        2 => LineAlignment::FixedNormal([0.0, 1.0, 0.0]),
        3 => LineAlignment::ParallelTransport {
            initial_normal: [0.0, 1.0, 0.0],
        },
        _ => LineAlignment::View,
    }
}

/// Maps [`LineWidthMode`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn width_mode_to_idx(mode: LineWidthMode) -> usize {
    match mode {
        LineWidthMode::World => 0,
        LineWidthMode::ScreenPixels => 1,
    }
}

/// Maps a combobox index back to [`LineWidthMode`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_width_mode(idx: usize) -> LineWidthMode {
    match idx {
        1 => LineWidthMode::ScreenPixels,
        _ => LineWidthMode::World,
    }
}

/// Maps [`LineRenderMode`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn render_mode_to_idx(mode: &LineRenderMode) -> usize {
    match mode {
        LineRenderMode::Opaque => 0,
        LineRenderMode::Cutout { .. } => 1,
        LineRenderMode::Alpha => 2,
        LineRenderMode::Premultiplied => 3,
        LineRenderMode::Additive => 4,
    }
}

/// Maps a combobox index back to [`LineRenderMode`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_render_mode(idx: usize) -> LineRenderMode {
    match idx {
        0 => LineRenderMode::Opaque,
        1 => LineRenderMode::Cutout { alpha_cutoff: 0.5 },
        3 => LineRenderMode::Premultiplied,
        4 => LineRenderMode::Additive,
        _ => LineRenderMode::Alpha,
    }
}

/// Maps [`LineLightingMode`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn lighting_to_idx(mode: LineLightingMode) -> usize {
    match mode {
        LineLightingMode::Unlit => 0,
        LineLightingMode::Lit => 1,
    }
}

/// Maps a combobox index back to [`LineLightingMode`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_lighting(idx: usize) -> LineLightingMode {
    match idx {
        1 => LineLightingMode::Lit,
        _ => LineLightingMode::Unlit,
    }
}

/// Maps [`LineShadowMode`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn shadow_to_idx(mode: LineShadowMode) -> usize {
    match mode {
        LineShadowMode::Off => 0,
        LineShadowMode::On => 1,
        LineShadowMode::TwoSided => 2,
        LineShadowMode::ShadowsOnly => 3,
    }
}

/// Maps a combobox index back to [`LineShadowMode`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_shadow(idx: usize) -> LineShadowMode {
    match idx {
        1 => LineShadowMode::On,
        2 => LineShadowMode::TwoSided,
        3 => LineShadowMode::ShadowsOnly,
        _ => LineShadowMode::Off,
    }
}

/// Maps [`LineCornerStyle`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn corner_to_idx(style: &LineCornerStyle) -> usize {
    match style {
        LineCornerStyle::Miter { .. } => 0,
        LineCornerStyle::Bevel => 1,
        LineCornerStyle::Round { .. } => 2,
    }
}

/// Maps a combobox index back to [`LineCornerStyle`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_corner(idx: usize) -> LineCornerStyle {
    match idx {
        1 => LineCornerStyle::Bevel,
        2 => LineCornerStyle::Round { segments: 4 },
        _ => LineCornerStyle::Miter { limit: 4.0 },
    }
}

/// Maps [`LineCapStyle`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn cap_to_idx(style: &LineCapStyle) -> usize {
    match style {
        LineCapStyle::Flat => 0,
        LineCapStyle::Square => 1,
        LineCapStyle::Round { .. } => 2,
    }
}

/// Maps a combobox index back to [`LineCapStyle`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_cap(idx: usize) -> LineCapStyle {
    match idx {
        1 => LineCapStyle::Square,
        2 => LineCapStyle::Round { segments: 4 },
        _ => LineCapStyle::Flat,
    }
}

/// Maps [`LineTextureMode`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn texture_mode_to_idx(mode: &LineTextureMode) -> usize {
    match mode {
        LineTextureMode::Stretch => 0,
        LineTextureMode::Tile { .. } => 1,
        LineTextureMode::DistributePerSegment => 2,
        LineTextureMode::RepeatPerSegment { .. } => 3,
    }
}

/// Maps a combobox index back to [`LineTextureMode`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_texture_mode(idx: usize) -> LineTextureMode {
    match idx {
        1 => LineTextureMode::Tile {
            units_per_repeat: 1.0,
        },
        2 => LineTextureMode::DistributePerSegment,
        3 => LineTextureMode::RepeatPerSegment { repeats: 1.0 },
        _ => LineTextureMode::Stretch,
    }
}

/// Maps [`LineSubdivision`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn subdivision_to_idx(sub: &LineSubdivision) -> usize {
    match sub {
        LineSubdivision::None => 0,
        LineSubdivision::CatmullRom { .. } => 1,
        LineSubdivision::Adaptive { .. } => 2,
    }
}

/// Maps a combobox index back to [`LineSubdivision`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_subdivision(idx: usize) -> LineSubdivision {
    match idx {
        1 => LineSubdivision::CatmullRom {
            subdivisions_per_segment: 6,
            alpha: 0.5,
        },
        2 => LineSubdivision::Adaptive {
            max_angle_deg: 12.0,
            max_screen_error_px: 1.5,
            max_depth: 5,
        },
        _ => LineSubdivision::None,
    }
}

/// Maps [`LineCrossSection`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn cross_section_to_idx(section: &LineCrossSection) -> usize {
    match section {
        LineCrossSection::Planar => 0,
        LineCrossSection::MultiPlane { .. } => 1,
        LineCrossSection::Tube { .. } => 2,
        LineCrossSection::CustomProfile(_) => 3,
    }
}

/// Maps a combobox index back to [`LineCrossSection`].
#[inline]
#[must_use]
pub(crate) fn idx_to_cross_section(idx: usize) -> LineCrossSection {
    match idx {
        1 => LineCrossSection::MultiPlane { planes: 2 },
        2 => LineCrossSection::Tube { sides: 8 },
        3 => LineCrossSection::CustomProfile(vec![
            [-0.5, -0.5],
            [0.5, -0.5],
            [0.5, 0.5],
            [-0.5, 0.5],
        ]),
        _ => LineCrossSection::Planar,
    }
}

/// Maps [`LineMaskInteraction`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn mask_to_idx(mask: LineMaskInteraction) -> usize {
    match mask {
        LineMaskInteraction::None => 0,
        LineMaskInteraction::VisibleInsideMask => 1,
        LineMaskInteraction::VisibleOutsideMask => 2,
    }
}

/// Maps a combobox index back to [`LineMaskInteraction`].
#[inline]
#[must_use]
pub(crate) const fn idx_to_mask(idx: usize) -> LineMaskInteraction {
    match idx {
        1 => LineMaskInteraction::VisibleInsideMask,
        2 => LineMaskInteraction::VisibleOutsideMask,
        _ => LineMaskInteraction::None,
    }
}

/// Maps [`LineReflectionProbeMode`] to its combobox index.
#[inline]
#[must_use]
pub(crate) const fn probe_to_idx(mode: &LineReflectionProbeMode) -> usize {
    match mode {
        LineReflectionProbeMode::Off => 0,
        LineReflectionProbeMode::BlendProbes => 1,
        LineReflectionProbeMode::Single(_) => 2,
    }
}

/// Maps a combobox index back to [`LineReflectionProbeMode`], preserving an existing `Single`
/// probe GUID whenever `idx == 2`.
#[inline]
#[must_use]
pub(crate) const fn idx_to_probe_preserving(
    idx: usize,
    previous: LineReflectionProbeMode,
) -> LineReflectionProbeMode {
    match idx {
        0 => LineReflectionProbeMode::Off,
        2 => match previous {
            LineReflectionProbeMode::Single(guid) => LineReflectionProbeMode::Single(guid),
            LineReflectionProbeMode::Off | LineReflectionProbeMode::BlendProbes => {
                LineReflectionProbeMode::Single(ae_plugin_api::EntityGuid(0))
            }
        },
        _ => LineReflectionProbeMode::BlendProbes,
    }
}
