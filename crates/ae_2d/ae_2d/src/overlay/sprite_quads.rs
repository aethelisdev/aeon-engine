// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Planar [`SpriteRenderer`] draw-mode geometry expansion for 2D batch submission.
//!
//! Converts `Simple`, `Sliced` (9-slice with proportional shrink clamping), and `Tiled`
//! (single-instance GPU-repeated) sprites into sorted [`SpriteInstance`] payloads without
//! heap allocation.

use ae_2d_core::components::{SpriteDrawMode, SpriteRenderer, SpriteSortKey};
use ae_2d_render::SpriteInstance;
use ae_plugin_api::{Position, Scale};
use ae_transform::compose_2d_model_matrix;

const ZERO_AREA_EPSILON: f32 = 1.0e-6;

/// Packed parameters describing a 9-slice expansion job.
struct SlicedQuadRequest {
    pos: Position,
    total_w: f32,
    total_h: f32,
    borders: [f32; 4],
    uvs: [f32; 4],
    tint: [f32; 4],
    key: SpriteSortKey,
}

/// Sanitizes a transform scale factor so non-finite lanes fall back safely to `1.0`.
#[inline]
#[must_use]
fn finite_scale(v: f32) -> f32 {
    if v.is_finite() { v } else { 1.0 }
}

/// Linearly interpolates along a flipped/unflipped `[a, b]` UV span.
#[inline]
#[must_use]
fn lerp_uv(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Builds a sorted [`SpriteSortKey`] referencing the entity's sorting layer, order, and texture.
#[inline]
#[must_use]
pub(super) fn build_sprite_sort_key(sprite: &SpriteRenderer) -> SpriteSortKey {
    let tex_id = sprite
        .texture
        .map(|t| {
            use slotmap::Key;
            t.data().as_ffi() as u32
        })
        .unwrap_or(0);
    SpriteSortKey::from_layer_order_texture(sprite.sorting_layer, sprite.order_in_layer, tex_id)
}

/// Emits zero or more [`SpriteInstance`] quads for one [`SpriteRenderer`] using its [`SpriteDrawMode`].
///
/// - Disabled (`!sprite.enabled`) or degenerate zero-area / non-finite sprites emit `0` quads.
/// - `Simple`: emits 1 quad sized `sanitized_size * Scale.xy` with `tile_repeat = [1.0, 1.0]`.
/// - `Tiled`: emits 1 quad sized `sanitized_size * Scale.xy` with `tile_repeat = [|w|, |h|]`
///   so arbitrarily large tiled surfaces remain constant cost on CPU and GPU.
/// - `Sliced`: emits up to 9 non-overlapping sub-quads preserving corner borders while shrinking
///   margins proportionally via [`SpriteDrawMode::resolve_sliced_borders`] when `size < borders`.
pub fn emit_sprite_draw_items<F>(
    pos: Position,
    scale: Scale,
    sprite: &SpriteRenderer,
    mut emit: F,
) -> usize
where
    F: FnMut(SpriteSortKey, SpriteInstance),
{
    if !sprite.enabled {
        return 0;
    }
    let raw_size = sprite.sanitized_size();
    let total_w = raw_size[0] * finite_scale(scale.x);
    let total_h = raw_size[1] * finite_scale(scale.y);
    if !total_w.is_finite()
        || !total_h.is_finite()
        || total_w.abs() <= ZERO_AREA_EPSILON
        || total_h.abs() <= ZERO_AREA_EPSILON
    {
        return 0;
    }

    let key = build_sprite_sort_key(sprite);
    let uvs = sprite.effective_uvs();
    match sprite.draw_mode {
        SpriteDrawMode::Simple => {
            let model = compose_2d_model_matrix(pos, total_w, total_h);
            emit(
                key,
                SpriteInstance {
                    model_matrix: model.into(),
                    uv_rect: uvs,
                    tint: sprite.tint,
                    tile_repeat: [1.0, 1.0],
                },
            );
            1
        }
        SpriteDrawMode::Tiled => {
            let model = compose_2d_model_matrix(pos, total_w, total_h);
            emit(
                key,
                SpriteInstance {
                    model_matrix: model.into(),
                    uv_rect: uvs,
                    tint: sprite.tint,
                    tile_repeat: [total_w.abs(), total_h.abs()],
                },
            );
            1
        }
        SpriteDrawMode::Sliced { borders } => emit_sliced_quads(
            &SlicedQuadRequest {
                pos,
                total_w,
                total_h,
                borders,
                uvs,
                tint: sprite.tint,
                key,
            },
            emit,
        ),
    }
}

/// Emits non-empty 9-slice sub-quads for `Sliced` mode without allocating heap memory.
fn emit_sliced_quads<F>(req: &SlicedQuadRequest, mut emit: F) -> usize
where
    F: FnMut(SpriteSortKey, SpriteInstance),
{
    let abs_w = req.total_w.abs();
    let abs_h = req.total_h.abs();
    let sign_x = if req.total_w < 0.0 { -1.0 } else { 1.0 };
    let sign_y = if req.total_h < 0.0 { -1.0 } else { 1.0 };

    let [bl, bb, br, bt] = SpriteDrawMode::resolve_sliced_borders([abs_w, abs_h], req.borders);
    let cw = (abs_w - bl - br).max(0.0);
    let ch = (abs_h - bb - bt).max(0.0);

    // Clamp border UV fractions independently against unit [0..1] source quad bounds so
    // collapsed targets (size < borders) still display unclipped proportional corner art.
    let [uv_l, uv_b, uv_r, uv_t] = SpriteDrawMode::resolve_sliced_borders([1.0, 1.0], req.borders);

    let cols: [(f32, f32, f32, f32); 3] = [
        (-0.5 * abs_w + 0.5 * bl, bl, 0.0, uv_l),
        (-0.5 * abs_w + bl + 0.5 * cw, cw, uv_l, 1.0 - uv_r),
        (0.5 * abs_w - 0.5 * br, br, 1.0 - uv_r, 1.0),
    ];
    // Vertex UV.y = 0 maps to top (+Y) and vertex UV.y = 1 maps to bottom (-Y).
    let rows: [(f32, f32, f32, f32); 3] = [
        (0.5 * abs_h - 0.5 * bt, bt, 0.0, uv_t),
        (-0.5 * abs_h + bb + 0.5 * ch, ch, uv_t, 1.0 - uv_b),
        (-0.5 * abs_h + 0.5 * bb, bb, 1.0 - uv_b, 1.0),
    ];

    let mut emitted = 0usize;
    for (cy, sh, vt0, vt1) in rows {
        if sh <= ZERO_AREA_EPSILON {
            continue;
        }
        let sv0 = lerp_uv(req.uvs[1], req.uvs[3], vt0);
        let sv1 = lerp_uv(req.uvs[1], req.uvs[3], vt1);
        for (cx, sw, ut0, ut1) in cols {
            if sw <= ZERO_AREA_EPSILON {
                continue;
            }
            let su0 = lerp_uv(req.uvs[0], req.uvs[2], ut0);
            let su1 = lerp_uv(req.uvs[0], req.uvs[2], ut1);
            let sub_pos =
                Position::new(req.pos.x + cx * sign_x, req.pos.y + cy * sign_y, req.pos.z);
            let model = compose_2d_model_matrix(sub_pos, sw * sign_x, sh * sign_y);
            emit(
                req.key,
                SpriteInstance {
                    model_matrix: model.into(),
                    uv_rect: [su0, sv0, su1, sv1],
                    tint: req.tint,
                    tile_repeat: [1.0, 1.0],
                },
            );
            emitted += 1;
        }
    }
    emitted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_disabled_zero_and_nan_sprites_emit_zero_quads() {
        let mut out = Vec::new();
        let disabled = SpriteRenderer {
            enabled: false,
            size: [4.0, 4.0],
            ..Default::default()
        };
        assert_eq!(
            emit_sprite_draw_items(Position::default(), Scale::one(), &disabled, |k, i| out
                .push((k, i))),
            0
        );
        assert!(out.is_empty());

        let zero_box = SpriteRenderer {
            size: [0.0, 2.0],
            ..Default::default()
        };
        assert_eq!(
            emit_sprite_draw_items(Position::default(), Scale::one(), &zero_box, |k, i| out
                .push((k, i))),
            0
        );

        let nan_box = SpriteRenderer {
            size: [f32::NAN, 1.0],
            ..Default::default()
        };
        assert_eq!(
            emit_sprite_draw_items(Position::default(), Scale::one(), &nan_box, |k, i| out
                .push((k, i))),
            0
        );
        assert!(out.is_empty());
    }

    #[test]
    fn test_simple_applies_size_scale_and_flip_uvs() {
        let mut out = Vec::new();
        let sprite = SpriteRenderer {
            size: [2.5, 4.0],
            flip_x: true,
            flip_y: true,
            uv_rect: [0.1, 0.2, 0.9, 0.8],
            ..Default::default()
        };
        let count = emit_sprite_draw_items(
            Position::new(3.0, -2.0, 0.0),
            Scale::new(2.0, 0.5, 1.0),
            &sprite,
            |k, i| out.push((k, i)),
        );
        assert_eq!(count, 1);
        assert_eq!(out.len(), 1);
        let inst = out[0].1;
        assert_eq!(inst.tile_repeat, [1.0, 1.0]);
        assert!((inst.model_matrix[0][0] - 5.0).abs() < 1e-5);
        assert!((inst.model_matrix[1][1] - 2.0).abs() < 1e-5);
        assert_eq!(inst.uv_rect, [0.9, 0.8, 0.1, 0.2]);
    }

    #[test]
    fn test_tiled_large_surface_emits_single_instance_without_multi_quad_dos() {
        let mut out = Vec::new();
        let tiled = SpriteRenderer {
            size: [5000.0, 5000.0],
            draw_mode: SpriteDrawMode::Tiled,
            ..Default::default()
        };
        let count = emit_sprite_draw_items(Position::default(), Scale::one(), &tiled, |k, i| {
            out.push((k, i))
        });
        assert_eq!(count, 1);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1.tile_repeat, [5000.0, 5000.0]);
        assert!((out[0].1.model_matrix[0][0] - 5000.0).abs() < 1e-3);
        assert!((out[0].1.model_matrix[1][1] - 5000.0).abs() < 1e-3);
    }

    #[test]
    fn test_sliced_normal_and_shrunk_borders_never_invert() {
        let mut normal_out = Vec::new();
        let sliced = SpriteRenderer {
            size: [5.0, 3.0],
            draw_mode: SpriteDrawMode::sliced(0.2, 0.3, 0.4, 0.1),
            ..Default::default()
        };
        let count = emit_sprite_draw_items(Position::default(), Scale::one(), &sliced, |k, i| {
            normal_out.push((k, i))
        });
        assert_eq!(count, 9);
        let total_area: f32 = normal_out
            .iter()
            .map(|(_, i)| {
                assert!(i.model_matrix[0][0] > 0.0);
                assert!(i.model_matrix[1][1] > 0.0);
                i.model_matrix[0][0] * i.model_matrix[1][1]
            })
            .sum();
        assert!((total_area - 15.0).abs() < 1e-4);

        // Shrink case: size < left + right & top + bottom collapses center slices and shrinks corners.
        let mut shrunk_out = Vec::new();
        let shrunk = SpriteRenderer {
            size: [0.3, 0.2],
            draw_mode: SpriteDrawMode::sliced(0.4, 0.3, 0.2, 0.1),
            ..Default::default()
        };
        let shrunk_count =
            emit_sprite_draw_items(Position::default(), Scale::one(), &shrunk, |k, i| {
                shrunk_out.push((k, i))
            });
        assert_eq!(shrunk_count, 4);
        let shrunk_area: f32 = shrunk_out
            .iter()
            .map(|(_, i)| {
                assert!(i.model_matrix[0][0] > 0.0);
                assert!(i.model_matrix[1][1] > 0.0);
                assert!(i.uv_rect[0] <= i.uv_rect[2] + 1e-6);
                assert!(i.uv_rect[1] <= i.uv_rect[3] + 1e-6);
                i.model_matrix[0][0] * i.model_matrix[1][1]
            })
            .sum();
        assert!((shrunk_area - 0.06).abs() < 1e-5);
    }
}
