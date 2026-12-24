// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Hierarchical hard SDF (`MAX_NESTED_SDF_MASKS = 4`) and hardware `stencil_ref` mask stack.
//!
//! Geometric masks (`Rect`, `RoundedRect`, `Circle` — including arbitrary rotated/sheared affine
//! transforms) pack into [`UiPassUniforms`] up to [`MAX_NESTED_SDF_MASKS`] slots inside a single
//! draw pass, while nesting deeper than 4 or hard-threshold `AlphaTexture` masks spills
//! into `Depth24PlusStencil8` push/draw/pop batches.

use ae_plugin_api::{UiMaskShape, UiRect};
use ae_ui_core::{UiAccessibilitySettings, UiHdrConfig, mul_mat3_mat3_rows};
use ae_ui_reactive::ResolvedUiClipRect;
use glam::{Affine2, Mat2, Vec2};

use crate::unified_renderer::pipeline::UiPassUniforms;

/// Maximum analytical SDF mask intersections evaluated per fragment inside a single pass.
pub const MAX_NESTED_SDF_MASKS: usize = 4;

const SDF_KIND_RECT: f32 = 0.0;
const SDF_KIND_ROUNDED_RECT: f32 = 1.0;
const SDF_KIND_CIRCLE: f32 = 2.0;

pub(crate) const MASK_MODE_COLOR_PASS: f32 = 0.0;
pub(crate) const MASK_MODE_STENCIL_SDF: f32 = 1.0;
pub(crate) const MASK_MODE_STENCIL_ALPHA_TEX: f32 = 2.0;

/// Hardware stencil pipeline behavior bound for an emitted [`crate::unified_renderer::pass_plan::UiDrawBatch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiStencilBatchOp {
    /// Stencil attachment unused (`Overlay` or `WorldDepth` pipeline).
    #[default]
    None,
    /// Color draw inside an active stencil-clipped slice (`CompareFunction::Equal` when `reference > 0`, `Always` when `0`).
    Draw {
        /// Active `stencil_ref` depth expected during this batch (`0` draws everywhere inside stencil slice).
        reference: u32,
    },
    /// Invisible mask write incrementing `stencil_ref` from `ref_before` to `ref_after`.
    Push {
        /// Stencil value required prior to incrementing.
        ref_before: u32,
        /// Target stencil value written where the mask passes.
        ref_after: u32,
    },
    /// Invisible mask restore decrementing `stencil_ref` from `ref_after` back to `ref_before`.
    Pop {
        /// Current stencil depth required prior to decrementing.
        ref_after: u32,
        /// Target stencil depth restored after popping this mask.
        ref_before: u32,
    },
}

/// Active analytical SDF mask slot uploaded into [`UiPassUniforms`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SdfMaskSlot {
    pub inv_xform: Affine2,
    pub half_ext: [f32; 2],
    pub corner_radius: f32,
    pub kind_f32: f32,
}

/// Hardware stencil mask entry emitted as an invisible push quad on enter and pop quad on exit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StencilMaskFrame {
    pub rect: UiRect,
    pub xform: Affine2,
    pub texture_id: Option<u64>,
    pub uniform: UiPassUniforms,
    pub scissor: Option<[u32; 4]>,
    pub ref_before: u32,
    pub ref_after: u32,
}

/// Captured soft `AlphaTexture` feather mask descriptor applied when compositing an isolated layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SoftAlphaMaskSpec {
    pub inv_xform: Affine2,
    pub width_px: f32,
    pub height_px: f32,
    pub texture_id: u64,
    pub feather_px: f32,
    pub inverted: bool,
}

/// Scissor clip state tracked per stack depth.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScissorClipState {
    Unbounded,
    Active([u32; 4]),
    Empty,
}

/// Categorizes each `PushClip` so `PopClip` reverses the exact resources pushed.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ClipFrameAction {
    ScissorOnly,
    SdfAnalytical,
    Stencil,
    SoftLayer { synthetic_layer: bool },
}

/// Computes `(inv_xform, half_ext)` around `rect` center under layer affine `xform`.
#[must_use]
pub(crate) fn compute_local_mask_inverse(
    rect: UiRect,
    xform: Affine2,
) -> Option<(Affine2, [f32; 2])> {
    let hw = rect.width() * 0.5;
    let hh = rect.height() * 0.5;
    if !hw.is_finite() || !hh.is_finite() || hw <= 0.0 || hh <= 0.0 {
        return None;
    }
    let center = Vec2::new(
        (rect.min_x + rect.max_x) * 0.5,
        (rect.min_y + rect.max_y) * 0.5,
    );
    let local_world = xform * Affine2::from_translation(center);
    if local_world.matrix2.determinant().abs() <= 1e-6 {
        return None;
    }
    Some((local_world.inverse(), [hw, hh]))
}

/// Encodes `(a, b, tx, 0)` and `(c, d, ty, 0)` rows of a 2D inverse affine transform.
#[inline]
#[must_use]
pub(crate) fn inv_affine_rows(inv: Affine2) -> ([f32; 4], [f32; 4]) {
    let row0 = [
        inv.matrix2.x_axis.x,
        inv.matrix2.y_axis.x,
        inv.translation.x,
        0.0,
    ];
    let row1 = [
        inv.matrix2.x_axis.y,
        inv.matrix2.y_axis.y,
        inv.translation.y,
        0.0,
    ];
    (row0, row1)
}

/// Evaluates whether a linear 2x2 matrix introduces rotation, reflection, or skew.
#[inline]
#[must_use]
pub(crate) fn matrix_has_rotation_or_skew(mat: Mat2) -> bool {
    mat.x_axis.y.abs() > 1e-4
        || mat.y_axis.x.abs() > 1e-4
        || mat.x_axis.x < 0.0
        || mat.y_axis.y < 0.0
}

/// Maps a geometric [`UiMaskShape`] to WGSL SDF kind tag (`0.0` Rect, `1.0` RoundedRect, `2.0` Circle).
#[must_use]
pub(crate) const fn sdf_kind_code(shape: UiMaskShape) -> Option<f32> {
    match shape {
        UiMaskShape::Rect => Some(SDF_KIND_RECT),
        UiMaskShape::RoundedRect => Some(SDF_KIND_ROUNDED_RECT),
        UiMaskShape::Circle => Some(SDF_KIND_CIRCLE),
        UiMaskShape::AlphaTexture { .. } => None,
    }
}

/// Builds a normal color-pass [`UiPassUniforms`] containing up to [`MAX_NESTED_SDF_MASKS`] slots.
/// Packs [`UiHdrConfig`] and [`UiAccessibilitySettings`] color-vision matrices into GPU uniform
/// gamut rows and `[paper_white_scale, mode, 0, 0]`.
#[must_use]
pub(crate) fn pack_hdr_uniforms(
    hdr: UiHdrConfig,
    a11y: UiAccessibilitySettings,
) -> ([[f32; 4]; 3], [f32; 4]) {
    let cfg = hdr.sanitized();
    let cb = a11y.sanitized();
    let base_mode = cfg.shader_mode_flag();
    if base_mode == 0.0 && !cb.has_color_blind_filter() {
        return (
            [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
            ],
            [1.0, 0.0, 0.0, 0.0],
        );
    }
    let rows = if cb.has_color_blind_filter() {
        mul_mat3_mat3_rows(
            cb.color_blind_matrix_rows(),
            cfg.srgb_to_target_gamut_rows(),
        )
    } else {
        cfg.srgb_to_target_gamut_rows()
    };
    let mode = if base_mode == 0.0 { 1.0 } else { base_mode };
    (
        [
            [rows[0][0], rows[0][1], rows[0][2], 0.0],
            [rows[1][0], rows[1][1], rows[1][2], 0.0],
            [rows[2][0], rows[2][1], rows[2][2], 0.0],
        ],
        [cfg.paper_white_scale(), mode, 0.0, 0.0],
    )
}

#[must_use]
pub(crate) fn build_color_pass_uniforms(
    view_proj: [[f32; 4]; 4],
    sdf_slots: &[SdfMaskSlot],
    hdr: UiHdrConfig,
    a11y: UiAccessibilitySettings,
) -> UiPassUniforms {
    let count = sdf_slots.len().min(MAX_NESTED_SDF_MASKS);
    let mut mask_inv_row0 = [[0.0; 4]; 4];
    let mut mask_inv_row1 = [[0.0; 4]; 4];
    let mut mask_shape = [[0.0; 4]; 4];

    for (idx, slot) in sdf_slots.iter().take(count).enumerate() {
        let (r0, r1) = inv_affine_rows(slot.inv_xform);
        mask_inv_row0[idx] = r0;
        mask_inv_row1[idx] = r1;
        mask_shape[idx] = [
            slot.half_ext[0],
            slot.half_ext[1],
            slot.corner_radius.max(0.0),
            slot.kind_f32,
        ];
    }

    let (gamut_rows, hdr_params) = pack_hdr_uniforms(hdr, a11y);
    UiPassUniforms {
        view_proj,
        mask_inv_row0,
        mask_inv_row1,
        mask_shape,
        mask_meta: [count as f32, 0.0, 0.0, MASK_MODE_COLOR_PASS],
        gamut_row0: gamut_rows[0],
        gamut_row1: gamut_rows[1],
        gamut_row2: gamut_rows[2],
        hdr_params,
    }
}

/// Builds an invisible stencil-write uniform for either overflow geometric SDF or hard alpha-cutout.
#[must_use]
pub(crate) fn build_stencil_mask_uniforms(
    view_proj: [[f32; 4]; 4],
    slot: Option<SdfMaskSlot>,
    alpha_threshold: Option<(f32, bool)>,
) -> UiPassUniforms {
    let mut mask_inv_row0 = [[0.0; 4]; 4];
    let mut mask_inv_row1 = [[0.0; 4]; 4];
    let mut mask_shape = [[0.0; 4]; 4];

    let mask_meta = if let Some((thresh, inverted)) = alpha_threshold {
        [
            0.0,
            thresh.clamp(0.0, 1.0),
            if inverted { 1.0 } else { 0.0 },
            MASK_MODE_STENCIL_ALPHA_TEX,
        ]
    } else if let Some(s) = slot {
        let (r0, r1) = inv_affine_rows(s.inv_xform);
        mask_inv_row0[0] = r0;
        mask_inv_row1[0] = r1;
        mask_shape[0] = [
            s.half_ext[0],
            s.half_ext[1],
            s.corner_radius.max(0.0),
            s.kind_f32,
        ];
        [1.0, 0.0, 0.0, MASK_MODE_STENCIL_SDF]
    } else {
        [0.0, 0.0, 0.0, MASK_MODE_STENCIL_SDF]
    };

    UiPassUniforms {
        view_proj,
        mask_inv_row0,
        mask_inv_row1,
        mask_shape,
        mask_meta,
        gamut_row0: [1.0, 0.0, 0.0, 0.0],
        gamut_row1: [0.0, 1.0, 0.0, 0.0],
        gamut_row2: [0.0, 0.0, 1.0, 0.0],
        hdr_params: [1.0, 0.0, 0.0, 0.0],
    }
}

/// Converts a soft [`UiMaskShape::AlphaTexture`] clip into a GPU composite mask descriptor.
#[must_use]
pub(crate) fn build_soft_alpha_spec(
    clip: ResolvedUiClipRect,
    xform: Affine2,
) -> Option<SoftAlphaMaskSpec> {
    let UiMaskShape::AlphaTexture {
        texture_id,
        threshold: None,
        inverted,
        feather_px,
    } = clip.shape
    else {
        return None;
    };
    let (inv_xform, [hw, hh]) = compute_local_mask_inverse(clip.rect, xform)?;
    Some(SoftAlphaMaskSpec {
        inv_xform,
        width_px: hw * 2.0,
        height_px: hh * 2.0,
        texture_id,
        feather_px: if feather_px.is_finite() {
            feather_px.max(0.0)
        } else {
            0.0
        },
        inverted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotated_mask_inverse_maps_corners_to_expected_local_half_extents() {
        let rect = UiRect::new(100.0, 50.0, 200.0, 110.0);
        let pivot = Vec2::new(150.0, 80.0);
        let rot = std::f32::consts::FRAC_PI_4;
        let xform = Affine2::from_translation(pivot)
            * Affine2::from_angle(rot)
            * Affine2::from_translation(-pivot);
        let (inv, half) = compute_local_mask_inverse(rect, xform).expect("invertible");
        assert!((half[0] - 50.0).abs() <= 1e-5);
        assert!((half[1] - 30.0).abs() <= 1e-5);

        let rotated_corner = xform.transform_point2(Vec2::new(200.0, 110.0));
        let local = inv.transform_point2(rotated_corner);
        assert!((local.x - 50.0).abs() <= 1e-4);
        assert!((local.y - 30.0).abs() <= 1e-4);
    }

    #[test]
    fn zero_scale_or_zero_area_mask_is_rejected_cleanly() {
        let zero_rect = UiRect::new(10.0, 10.0, 10.0, 50.0);
        assert!(compute_local_mask_inverse(zero_rect, Affine2::IDENTITY).is_none());

        let valid_rect = UiRect::new(0.0, 0.0, 40.0, 40.0);
        let singular = Affine2::from_scale(Vec2::new(0.0, 1.0));
        assert!(compute_local_mask_inverse(valid_rect, singular).is_none());
    }
}
