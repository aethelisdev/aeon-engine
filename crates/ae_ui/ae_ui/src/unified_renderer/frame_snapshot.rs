// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Immutable per-frame UI snapshot envelopes (`UiFrameSnapshot`, `UiFrameCanvasPacket`,
//! `UiCanvasProjection`) pairing independent per-canvas [`ResolvedUiDrawStream`] payloads with
//! screen-space or 3D `WorldSpace` projection matrices.
//!
//! Designed explicitly so canvases build in isolation and merge deterministically without
//! shared mutable GPU state (`U4.1a` / `U8.3`).

use ae_plugin_api::UiRect;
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
    /// Logical sub-viewport overlay mapping canvas-local `(0, 0)..(vw, vh)` coordinates into
    /// `viewport_rect` within a full-screen logical target, strictly clipped by hardware scissor.
    SubViewportOverlay {
        /// Full-screen logical target dimensions `[width, height]`.
        screen_size: [f32; 2],
        /// Sub-viewport bounds in full-screen logical coordinates.
        viewport_rect: UiRect,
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
                screen_overlay_view_proj(logical_size, [0.0, 0.0])
            }
            Self::SubViewportOverlay {
                screen_size,
                viewport_rect,
            } => {
                let ox = if viewport_rect.min_x.is_finite() {
                    viewport_rect.min_x
                } else {
                    0.0
                };
                let oy = if viewport_rect.min_y.is_finite() {
                    viewport_rect.min_y
                } else {
                    0.0
                };
                screen_overlay_view_proj(screen_size, [ox, oy])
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
            Self::ScreenSpaceOverlay { .. } | Self::SubViewportOverlay { .. } => false,
            Self::WorldSpace { depth_test, .. } => depth_test,
        }
    }

    /// Returns `true` when GPU hardware scissor clipping should be applied (screen-space overlays).
    ///
    /// For projected 3D `WorldSpace` canvases, arbitrary perspective angles do not map to axis-aligned
    /// screen scissor rectangles unless transformed; canvas clips remain in local/shader bounds.
    #[must_use]
    pub const fn uses_screen_scissor(self) -> bool {
        matches!(
            self,
            Self::ScreenSpaceOverlay { .. } | Self::SubViewportOverlay { .. }
        )
    }

    /// Returns the logical full-screen origin `[x, y]` offsetting canvas-local coordinates.
    #[must_use]
    pub fn viewport_origin(self) -> [f32; 2] {
        match self {
            Self::SubViewportOverlay { viewport_rect, .. }
                if viewport_rect.min_x.is_finite() && viewport_rect.min_y.is_finite() =>
            {
                [viewport_rect.min_x, viewport_rect.min_y]
            }
            Self::ScreenSpaceOverlay { .. }
            | Self::SubViewportOverlay { .. }
            | Self::WorldSpace { .. } => [0.0, 0.0],
        }
    }

    /// Computes the physical hardware scissor rect `[x, y, width, height]` bounding this canvas,
    /// or `None` when screen scissor clipping is disabled (`WorldSpace`).
    ///
    /// Returns `Some([0, 0, 0, 0])` for empty, non-finite, or off-target sub-viewports so callers
    /// cull draws deterministically without emitting invalid GPU scissor rects.
    #[must_use]
    pub fn screen_scissor_rect(self, scale_factor: f32, target_size: [u32; 2]) -> Option<[u32; 4]> {
        let [tw, th] = [target_size[0].max(1), target_size[1].max(1)];
        match self {
            Self::ScreenSpaceOverlay { .. } => Some([0, 0, tw, th]),
            Self::SubViewportOverlay { viewport_rect, .. } => {
                if !viewport_rect.min_x.is_finite()
                    || !viewport_rect.min_y.is_finite()
                    || !viewport_rect.max_x.is_finite()
                    || !viewport_rect.max_y.is_finite()
                    || viewport_rect.width() <= 0.0
                    || viewport_rect.height() <= 0.0
                {
                    return Some([0, 0, 0, 0]);
                }
                let aabb = [
                    viewport_rect.min_x,
                    viewport_rect.min_y,
                    viewport_rect.max_x,
                    viewport_rect.max_y,
                ];
                Some(screen_aabb_to_scissor(aabb, scale_factor, [tw, th]).unwrap_or([0, 0, 0, 0]))
            }
            Self::WorldSpace { .. } => None,
        }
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

    pub(crate) fn canvases_mut(&mut self) -> &mut [UiFrameCanvasPacket] {
        &mut self.canvases
    }
}

fn screen_overlay_view_proj(screen_size: [f32; 2], origin: [f32; 2]) -> [[f32; 4]; 4] {
    let w = sanitize_pos(screen_size[0], 1.0);
    let h = sanitize_pos(screen_size[1], 1.0);
    Mat4::from_cols(
        Vec4::new(2.0 / w, 0.0, 0.0, 0.0),
        Vec4::new(0.0, -2.0 / h, 0.0, 0.0),
        Vec4::new(0.0, 0.0, 0.5, 0.0),
        Vec4::new(
            2.0 * origin[0] / w - 1.0,
            1.0 - 2.0 * origin[1] / h,
            0.5,
            1.0,
        ),
    )
    .to_cols_array_2d()
}

/// Quantizes a canvas-local logical AABB `[min_x, min_y, max_x, max_y]` offset by
/// `viewport_origin` into a clamped physical scissor rect `[x, y, width, height]`.
#[inline]
pub(crate) fn local_aabb_to_scissor(
    local_aabb: [f32; 4],
    viewport_origin: [f32; 2],
    scale_factor: f32,
    target_size: [u32; 2],
) -> Option<[u32; 4]> {
    let [ox, oy] = viewport_origin;
    let screen_aabb = [
        local_aabb[0] + ox,
        local_aabb[1] + oy,
        local_aabb[2] + ox,
        local_aabb[3] + oy,
    ];
    screen_aabb_to_scissor(screen_aabb, scale_factor, target_size)
}

/// Returns the intersection of two physical scissor rects `[x, y, width, height]`, or `None`
/// when they do not overlap.
#[inline]
pub(crate) fn intersect_scissor_rects(a: [u32; 4], b: [u32; 4]) -> Option<[u32; 4]> {
    let left = a[0].max(b[0]);
    let top = a[1].max(b[1]);
    let right = a[0].saturating_add(a[2]).min(b[0].saturating_add(b[2]));
    let bottom = a[1].saturating_add(a[3]).min(b[1].saturating_add(b[3]));
    if right <= left || bottom <= top {
        None
    } else {
        Some([left, top, right - left, bottom - top])
    }
}

/// Quantizes a full-screen logical AABB `[min_x, min_y, max_x, max_y]` into a clamped physical
/// scissor rect `[x, y, width, height]`, returning `None` when the resulting area is empty.
#[inline]
pub(crate) fn screen_aabb_to_scissor(
    aabb: [f32; 4],
    scale_factor: f32,
    target_size: [u32; 2],
) -> Option<[u32; 4]> {
    if !aabb.iter().all(|v| v.is_finite()) {
        return None;
    }
    let scale = sanitize_pos(scale_factor, 1.0);
    let [tw, th] = target_size;
    let min_x = (aabb[0] * scale).floor().max(0.0) as u32;
    let min_y = (aabb[1] * scale).floor().max(0.0) as u32;
    let max_x = (aabb[2] * scale).ceil().clamp(0.0, tw as f32) as u32;
    let max_y = (aabb[3] * scale).ceil().clamp(0.0, th as f32) as u32;
    if max_x <= min_x || max_y <= min_y {
        None
    } else {
        Some([min_x, min_y, max_x - min_x, max_y - min_y])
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
