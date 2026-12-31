// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Planar [`SpriteRenderer`] draw-mode geometry expansion for 2D batch submission.
//!
//! Converts `Simple`, `Sliced` (9-slice with proportional shrink clamping), and `Tiled`
//! (single-instance GPU-repeated) sprites into sorted [`SpriteInstance`] payloads without
//! heap allocation.

use ae_2d_core::components::{SpriteDrawMode, SpriteRenderer, SpriteSortKey};
use ae_2d_render::SpriteInstance;
use ae_plugin_api::{GlobalTransform, Position, Rotation, Scale};
use ae_transform::{compose_2d_model_matrix, decompose_matrix, resolve_world_matrix};

const ZERO_AREA_EPSILON: f32 = 1.0e-6;

/// Authoritative transform inputs for orienting and sizing planar 2D sprite quads.
#[derive(Debug, Clone, Copy, Default)]
pub struct SpriteTransform2D {
    /// Local entity translation (used directly when `global_transform` is `None`).
    pub pos: Position,
    /// Local entity orientation (Z rotation for 2D planar sprites).
    pub rot: Option<Rotation>,
    /// Local scale factors combined with [`SpriteRenderer::size`].
    pub scale: Scale,
    /// Authoritative hierarchical world matrix when up-to-date from `GlobalTransform`.
    pub global_transform: Option<GlobalTransform>,
}

impl SpriteTransform2D {
    /// Constructs a standalone local 2D transform without parent hierarchy overrides.
    #[inline]
    #[must_use]
    pub const fn from_local(pos: Position, rot: Option<Rotation>, scale: Scale) -> Self {
        Self {
            pos,
            rot,
            scale,
            global_transform: None,
        }
    }
}

/// Packed parameters describing a 9-slice expansion job.
struct SlicedQuadRequest {
    pos: Position,
    rot: Option<Rotation>,
    total_w: f32,
    total_h: f32,
    pivot: [f32; 2],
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
    SpriteSortKey::from_sprite(sprite)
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
    tf: SpriteTransform2D,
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
    let (world_pos, world_rot, world_scale) = if let Some(gt) = tf.global_transform {
        let (p, r, s) = decompose_matrix(gt.0);
        (p, Some(r), s)
    } else {
        (tf.pos, tf.rot, tf.scale)
    };
    let total_w = raw_size[0] * finite_scale(world_scale.x);
    let total_h = raw_size[1] * finite_scale(world_scale.y);
    if !total_w.is_finite()
        || !total_h.is_finite()
        || total_w.abs() <= ZERO_AREA_EPSILON
        || total_h.abs() <= ZERO_AREA_EPSILON
    {
        return 0;
    }

    let key = build_sprite_sort_key(sprite);
    let uvs = sprite.effective_uvs();
    let px = if sprite.pivot[0].is_finite() {
        sprite.pivot[0]
    } else {
        0.5
    };
    let py = if sprite.pivot[1].is_finite() {
        sprite.pivot[1]
    } else {
        0.5
    };
    let pivot_ox = (0.5 - px) * raw_size[0];
    let pivot_oy = (0.5 - py) * raw_size[1];
    let world_matrix = resolve_world_matrix(
        tf.global_transform.as_ref(),
        Some(&tf.pos),
        tf.rot.as_ref(),
        Some(&tf.scale),
    ) * cgmath::Matrix4::from_translation(cgmath::Vector3::new(
        pivot_ox, pivot_oy, 0.0,
    )) * cgmath::Matrix4::from_nonuniform_scale(raw_size[0], raw_size[1], 1.0);

    match sprite.draw_mode {
        SpriteDrawMode::Simple => {
            emit(
                key,
                SpriteInstance {
                    model_matrix: world_matrix.into(),
                    uv_rect: uvs,
                    tint: sprite.tint,
                    tile_repeat: [1.0, 1.0],
                },
            );
            1
        }
        SpriteDrawMode::Tiled => {
            emit(
                key,
                SpriteInstance {
                    model_matrix: world_matrix.into(),
                    uv_rect: uvs,
                    tint: sprite.tint,
                    tile_repeat: [total_w.abs(), total_h.abs()],
                },
            );
            1
        }
        SpriteDrawMode::Sliced { borders } => emit_sliced_quads(
            &SlicedQuadRequest {
                pos: world_pos,
                rot: world_rot,
                total_w,
                total_h,
                pivot: [px, py],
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

    let piv_ox = (0.5 - req.pivot[0]) * abs_w;
    let piv_oy = (0.5 - req.pivot[1]) * abs_h;
    let cols: [(f32, f32, f32, f32); 3] = [
        (-0.5 * abs_w + 0.5 * bl + piv_ox, bl, 0.0, uv_l),
        (-0.5 * abs_w + bl + 0.5 * cw + piv_ox, cw, uv_l, 1.0 - uv_r),
        (0.5 * abs_w - 0.5 * br + piv_ox, br, 1.0 - uv_r, 1.0),
    ];
    // Vertex UV.y = 0 maps to top (+Y) and vertex UV.y = 1 maps to bottom (-Y).
    let rows: [(f32, f32, f32, f32); 3] = [
        (0.5 * abs_h - 0.5 * bt + piv_oy, bt, 0.0, uv_t),
        (-0.5 * abs_h + bb + 0.5 * ch + piv_oy, ch, uv_t, 1.0 - uv_b),
        (-0.5 * abs_h + 0.5 * bb + piv_oy, bb, 1.0 - uv_b, 1.0),
    ];

    let parent_tr = compose_2d_model_matrix(req.pos, req.rot, 1.0, 1.0);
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
            let local_mat =
                cgmath::Matrix4::from_translation(cgmath::Vector3::new(
                    cx * sign_x,
                    cy * sign_y,
                    0.0,
                )) * cgmath::Matrix4::from_nonuniform_scale(sw * sign_x, sh * sign_y, 1.0);
            let model = parent_tr * local_mat;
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
            emit_sprite_draw_items(
                SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
                &disabled,
                |k, i| out.push((k, i))
            ),
            0
        );
        assert!(out.is_empty());

        let zero_box = SpriteRenderer {
            size: [0.0, 2.0],
            ..Default::default()
        };
        assert_eq!(
            emit_sprite_draw_items(
                SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
                &zero_box,
                |k, i| out.push((k, i))
            ),
            0
        );

        let nan_box = SpriteRenderer {
            size: [f32::NAN, 1.0],
            ..Default::default()
        };
        assert_eq!(
            emit_sprite_draw_items(
                SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
                &nan_box,
                |k, i| out.push((k, i))
            ),
            0
        );
        assert!(out.is_empty());
    }

    #[test]
    fn test_simple_applies_size_scale_rotation_and_flip_uvs() {
        let mut out = Vec::new();
        let sprite = SpriteRenderer {
            size: [2.5, 4.0],
            flip_x: true,
            flip_y: true,
            uv_rect: [0.1, 0.2, 0.9, 0.8],
            ..Default::default()
        };
        let count = emit_sprite_draw_items(
            SpriteTransform2D::from_local(
                Position::new(3.0, -2.0, 0.0),
                None,
                Scale::new(2.0, 0.5, 1.0),
            ),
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

        out.clear();
        let rot_90 = Rotation {
            x: 0.0,
            y: 0.0,
            z: std::f32::consts::FRAC_1_SQRT_2,
            w: std::f32::consts::FRAC_1_SQRT_2,
        };
        emit_sprite_draw_items(
            SpriteTransform2D::from_local(
                Position::new(1.0, 2.0, 0.0),
                Some(rot_90),
                Scale::new(2.0, 0.5, 1.0),
            ),
            &sprite,
            |k, i| out.push((k, i)),
        );
        let m = cgmath::Matrix4::from(out[0].1.model_matrix);
        let p = m * cgmath::Vector4::new(0.5, 0.0, 0.0, 1.0);
        assert!((p.x - 1.0).abs() < 1e-4);
        assert!((p.y - 4.5).abs() < 1e-4);
    }

    #[test]
    fn test_tiled_large_surface_emits_single_instance_without_multi_quad_dos() {
        let mut out = Vec::new();
        let tiled = SpriteRenderer {
            size: [5000.0, 5000.0],
            draw_mode: SpriteDrawMode::Tiled,
            ..Default::default()
        };
        let count = emit_sprite_draw_items(
            SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
            &tiled,
            |k, i| out.push((k, i)),
        );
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
        let count = emit_sprite_draw_items(
            SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
            &sliced,
            |k, i| normal_out.push((k, i)),
        );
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

        // Rotated 90deg sliced sprite preserves exact sub-quad extents in rotated plane.
        let mut rotated_out = Vec::new();
        let rot_90 = Rotation {
            x: 0.0,
            y: 0.0,
            z: std::f32::consts::FRAC_1_SQRT_2,
            w: std::f32::consts::FRAC_1_SQRT_2,
        };
        assert_eq!(
            emit_sprite_draw_items(
                SpriteTransform2D::from_local(Position::default(), Some(rot_90), Scale::one()),
                &sliced,
                |k, i| rotated_out.push((k, i)),
            ),
            9
        );
        assert!(
            rotated_out
                .iter()
                .all(|(_, i)| i.model_matrix[0][1].abs() > 0.05)
        );

        // Shrink case: size < left + right & top + bottom collapses center slices and shrinks corners.
        let mut shrunk_out = Vec::new();
        let shrunk = SpriteRenderer {
            size: [0.3, 0.2],
            draw_mode: SpriteDrawMode::sliced(0.4, 0.3, 0.2, 0.1),
            ..Default::default()
        };
        let shrunk_count = emit_sprite_draw_items(
            SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
            &shrunk,
            |k, i| shrunk_out.push((k, i)),
        );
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

    #[test]
    fn test_pivot_offsets_simple_flipped_and_sliced_quads_and_sanitizes_nan() {
        let mut out = Vec::new();
        let bottom_center = SpriteRenderer {
            size: [4.0, 2.0],
            pivot: [0.5, 0.0],
            ..Default::default()
        };
        assert_eq!(
            emit_sprite_draw_items(
                SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
                &bottom_center,
                |k, i| out.push((k, i)),
            ),
            1
        );
        // Bottom-center pivot shifts center +Y by half height (+1.0) so bottom sits at y=0.
        assert!((out[0].1.model_matrix[3][1] - 1.0).abs() < 1e-5);

        out.clear();
        let top_right = SpriteRenderer {
            size: [4.0, 2.0],
            pivot: [1.0, 1.0],
            ..Default::default()
        };
        emit_sprite_draw_items(
            SpriteTransform2D::from_local(Position::default(), None, Scale::new(-1.0, 1.0, 1.0)),
            &top_right,
            |k, i| out.push((k, i)),
        );
        // Local offset (-2.0, -1.0) under scale.x = -1.0 becomes world (+2.0, -1.0).
        assert!((out[0].1.model_matrix[3][0] - 2.0).abs() < 1e-5);
        assert!((out[0].1.model_matrix[3][1] + 1.0).abs() < 1e-5);

        out.clear();
        let sliced_bottom = SpriteRenderer {
            size: [4.0, 2.0],
            pivot: [0.5, 0.0],
            draw_mode: SpriteDrawMode::sliced(0.2, 0.2, 0.2, 0.2),
            ..Default::default()
        };
        assert_eq!(
            emit_sprite_draw_items(
                SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
                &sliced_bottom,
                |k, i| out.push((k, i)),
            ),
            9
        );
        let min_y = out
            .iter()
            .map(|(_, i)| i.model_matrix[3][1] - 0.5 * i.model_matrix[1][1])
            .fold(f32::INFINITY, f32::min);
        assert!(
            min_y.abs() < 1e-4,
            "sliced bottom must sit at y=0, got {min_y}"
        );

        // Non-finite pivot falls back safely to center [0.5, 0.5].
        out.clear();
        let nan_pivot = SpriteRenderer {
            size: [4.0, 2.0],
            pivot: [f32::NAN, f32::INFINITY],
            ..Default::default()
        };
        emit_sprite_draw_items(
            SpriteTransform2D::from_local(Position::default(), None, Scale::one()),
            &nan_pivot,
            |k, i| out.push((k, i)),
        );
        assert!(out[0].1.model_matrix[3][0].abs() < 1e-5);
        assert!(out[0].1.model_matrix[3][1].abs() < 1e-5);
    }
}
