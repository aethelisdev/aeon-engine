// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Immutable per-frame UI snapshot envelopes (`UiFrameSnapshot`, `UiFrameCanvasPacket`,
//! `UiCanvasProjection`) pairing independent per-canvas [`ResolvedUiDrawStream`] payloads with
//! screen-space or 3D `WorldSpace` projection matrices.
//!
//! Designed explicitly so canvases build in isolation and merge deterministically without
//! shared mutable GPU state (`U4.1a` / `U8.3`).

use ae_ui_reactive::ResolvedUiDrawStream;
use glam::{Mat4, Vec3, Vec4};

/// Projection space & depth policy for rendering a single UI canvas packet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiCanvasProjection {
    /// Logical top-left `(0, 0)..(width, height)` pixel-aligned screen overlay projection.
    ScreenSpaceOverlay {
        /// Logical canvas dimensions `[width, height]` matching solved layout bounds.
        logical_size: [f32; 2],
    },
    /// Embedded 3D quad plane projected via scene camera `view_proj * world_model`.
    WorldSpace {
        /// Column-major camera `projection * view` matrix.
        view_proj_col_major: [f32; 16],
        /// Column-major canvas entity world transform matrix (`GlobalTransform`).
        world_model_col_major: [f32; 16],
        /// Canvas local logical `[width, height]` centered around the entity transform origin.
        canvas_logical_size: [f32; 2],
        /// UI logical pixels per 1.0 world meter (clamped `> 1e-4`).
        pixels_per_unit: f32,
        /// Enables scene depth testing (`LessEqual`, read-only depth) against `Depth32Float`.
        depth_test: bool,
    },
}

impl UiCanvasProjection {
    /// Computes the column-major 4x4 clip matrix transforming local 2D UI coordinates into WGPU NDC.
    ///
    /// Guards non-finite dimensions and zero pixels-per-unit values safely.
    #[must_use]
    pub fn to_view_proj_cols(self) -> [[f32; 4]; 4] {
        match self {
            Self::ScreenSpaceOverlay { logical_size } => {
                let w = sanitize_pos(logical_size[0], 1.0);
                let h = sanitize_pos(logical_size[1], 1.0);
                Mat4::from_cols(
                    Vec4::new(2.0 / w, 0.0, 0.0, 0.0),
                    Vec4::new(0.0, -2.0 / h, 0.0, 0.0),
                    Vec4::new(0.0, 0.0, 0.5, 0.0),
                    Vec4::new(-1.0, 1.0, 0.5, 1.0),
                )
                .to_cols_array_2d()
            }
            Self::WorldSpace {
                view_proj_col_major,
                world_model_col_major,
                canvas_logical_size,
                pixels_per_unit,
                ..
            } => {
                let valid_vp = view_proj_col_major.iter().all(|v| v.is_finite());
                let valid_model = world_model_col_major.iter().all(|v| v.is_finite());
                if !valid_vp || !valid_model {
                    return Mat4::IDENTITY.to_cols_array_2d();
                }
                let ppu = sanitize_pos(pixels_per_unit, 100.0);
                let meter_scale = 1.0 / ppu;
                let cw = sanitize_pos(canvas_logical_size[0], 1.0);
                let ch = sanitize_pos(canvas_logical_size[1], 1.0);

                // Map UI top-left [0..cw, 0..ch] around canvas center in meters (+Y up in 3D).
                let local_to_meters =
                    Mat4::from_translation(Vec3::new(
                        -0.5 * cw * meter_scale,
                        0.5 * ch * meter_scale,
                        0.0,
                    )) * Mat4::from_scale(Vec3::new(meter_scale, -meter_scale, 1.0));

                let vp = Mat4::from_cols_array(&view_proj_col_major);
                let model = Mat4::from_cols_array(&world_model_col_major);
                (vp * model * local_to_meters).to_cols_array_2d()
            }
        }
    }

    /// Returns `true` when 3D scene depth testing should be active for this canvas packet.
    #[must_use]
    pub const fn depth_test(self) -> bool {
        match self {
            Self::ScreenSpaceOverlay { .. } => false,
            Self::WorldSpace { depth_test, .. } => depth_test,
        }
    }

    /// Returns `true` when GPU hardware scissor clipping should be applied (screen-space overlays).
    ///
    /// For projected 3D `WorldSpace` canvases, arbitrary perspective angles do not map to axis-aligned
    /// screen scissor rectangles unless transformed; canvas clips remain in local/shader bounds.
    #[must_use]
    pub const fn uses_screen_scissor(self) -> bool {
        matches!(self, Self::ScreenSpaceOverlay { .. })
    }
}

/// Independent immutable draw packet representing one solved `UiCanvas` for GPU submission.
#[derive(Debug, Clone, PartialEq)]
pub struct UiFrameCanvasPacket {
    /// Headless resolved painter-ordered command stream emitted by `build_resolved_draw_stream`.
    pub stream: ResolvedUiDrawStream,
    /// Target projection & depth configuration for this canvas.
    pub projection: UiCanvasProjection,
}

/// Complete read-only frame snapshot sorted deterministically by canvas `sorting_order`.
#[derive(Debug, Clone, Default)]
pub struct UiFrameSnapshot {
    canvases: Vec<UiFrameCanvasPacket>,
}

impl UiFrameSnapshot {
    /// Constructs an empty frame snapshot ready for parallel-free or multi-canvas assembly.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends one independent canvas packet and preserves deterministic canvas order.
    pub fn push_canvas(&mut self, packet: UiFrameCanvasPacket) {
        self.canvases.push(packet);
        self.canvases.sort_by(|a, b| {
            a.stream
                .sorting_order
                .cmp(&b.stream.sorting_order)
                .then_with(|| {
                    a.stream
                        .canvas_entity_bits
                        .cmp(&b.stream.canvas_entity_bits)
                })
        });
    }

    /// Clears all canvas packets while retaining underlying capacity across frames.
    pub fn clear(&mut self) {
        self.canvases.clear();
    }

    /// Returns ordered immutable canvas packets sorted by `(sorting_order, canvas_entity_bits)`.
    #[must_use]
    pub fn canvases(&self) -> &[UiFrameCanvasPacket] {
        &self.canvases
    }
}

#[inline]
fn sanitize_pos(v: f32, fallback: f32) -> f32 {
    if v.is_finite() && v > 1e-4 {
        v
    } else {
        fallback
    }
}
