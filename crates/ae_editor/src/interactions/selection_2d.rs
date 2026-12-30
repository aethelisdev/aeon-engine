// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
#![deny(clippy::unwrap_used)]

//! Planar 2D viewport entity picking aligned with [`SpriteSortKey`] painter draw order.
//!
//! Resolves clicks by unprojecting onto the `Z = 0` plane, skipping `Hidden` entities, and
//! testing rotated/scaled `SpriteRenderer` quads in ascending `(SpriteSortKey, draw_seq)`
//! order so visually front-most sprites always win over background sprites, non-rendered
//! `Collider2D` triggers, and zoom-adaptive empty entity markers without 3D billboard sphere
//! interference.

use super::physics_2d_handles::{ortho_handle_half_size, screen_to_world_2d_z0};
use super::selection::{apply_entity_selection, shape_2d_bounds};
use crate::editor_state::EditorState;
use ae_2d_core::SpriteSortKey;
use ae_input::InputManager;
use ae_plugin_api::{
    Collider2D, ColliderShape2D, GlobalTransform, Hidden, LineRenderer, Position, Rotation, Scale,
    SpriteRenderer, TransformDirty,
};
use ae_transform::resolve_world_matrix;

fn dist_to_segment_2d_sq(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let len_sq = abx * abx + aby * aby;
    let t = if len_sq > 1e-12 {
        (((p[0] - a[0]) * abx + (p[1] - a[1]) * aby) / len_sq).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = p[0] - (a[0] + abx * t);
    let dy = p[1] - (a[1] + aby * t);
    dx * dx + dy * dy
}

#[derive(Default)]
struct LinePick2DScratch {
    world_pts: Vec<[f32; 3]>,
    raw_glam: Vec<ae_transform::glam::Vec3>,
    spine_glam: Vec<ae_transform::glam::Vec3>,
    pick_pts: Vec<[f32; 3]>,
}

fn hit_test_line_2d(
    world: &ae_ecs::World,
    ent: ae_ecs::Entity,
    line: &LineRenderer,
    world_xy: [f32; 2],
    base_radius: f32,
    scratch: &mut LinePick2DScratch,
) -> bool {
    if !line.enabled || line.points.len() < 2 {
        return false;
    }
    let radius = crate::line_tools::picking::line_effective_pick_radius(
        world,
        ent,
        line,
        base_radius.max(0.01),
    );
    let radius_sq = radius * radius;
    crate::line_tools::world_points_into(world, ent, line, &mut scratch.world_pts);
    let wrap = crate::line_tools::picking::line_pick_polyline_into(
        &scratch.world_pts,
        line,
        &mut scratch.raw_glam,
        &mut scratch.spine_glam,
        &mut scratch.pick_pts,
    );
    let pts = &scratch.pick_pts;
    if pts.len() < 2 {
        return false;
    }
    let segs = if wrap { pts.len() } else { pts.len() - 1 };
    for i in 0..segs {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        if dist_to_segment_2d_sq(world_xy, [a[0], a[1]], [b[0], b[1]]) <= radius_sq {
            return true;
        }
    }
    false
}

const MIN_EXTENT_EPSILON: f32 = 1.0e-6;
const MIN_AFFINE_DET: f32 = 1.0e-10;
const EMPTY_MARKER_PICK_SCALE: f32 = 1.6;

/// Ranked 2D hit descriptor matching visual foreground precedence.
#[derive(Debug, Clone, Copy, PartialEq)]
enum HitRank2D {
    /// Empty marker / camera / helper point lacking sprite and collider bounds.
    EmptyMarker { dist_sq: f32, entity_bits: u64 },
    /// Non-sprite entity (or point outside sprite bounds) hit via `Collider2D`.
    ColliderOnly { query_seq: usize },
    /// Rendered `SpriteRenderer` quad ranked identically to `SpriteBatcher` painter order.
    Sprite { sort_key: u128, draw_seq: usize },
}

/// Evaluates whether `candidate` appears visually in front of `current` in 2D viewport order.
#[inline]
#[must_use]
fn is_candidate_in_front(candidate: HitRank2D, current: HitRank2D) -> bool {
    match (candidate, current) {
        (
            HitRank2D::Sprite {
                sort_key: a_k,
                draw_seq: a_s,
            },
            HitRank2D::Sprite {
                sort_key: b_k,
                draw_seq: b_s,
            },
        ) => (a_k, a_s) > (b_k, b_s),
        (HitRank2D::Sprite { .. }, _) => true,
        (_, HitRank2D::Sprite { .. }) => false,
        (HitRank2D::ColliderOnly { query_seq: a }, HitRank2D::ColliderOnly { query_seq: b }) => {
            a > b
        }
        (HitRank2D::ColliderOnly { .. }, HitRank2D::EmptyMarker { .. }) => true,
        (HitRank2D::EmptyMarker { .. }, HitRank2D::ColliderOnly { .. }) => false,
        (
            HitRank2D::EmptyMarker {
                dist_sq: a_d,
                entity_bits: a_e,
            },
            HitRank2D::EmptyMarker {
                dist_sq: b_d,
                entity_bits: b_e,
            },
        ) => a_d < b_d || (a_d == b_d && a_e > b_e),
    }
}

/// Maps `world_xy` into entity-local XY coordinates using the 2D affine block of `model`.
///
/// Rejects non-finite matrices/points or degenerate zero-area/singular transforms cleanly.
#[inline]
#[must_use]
fn world_to_entity_local_xy(model: &cgmath::Matrix4<f32>, world_xy: [f32; 2]) -> Option<[f32; 2]> {
    if !world_xy[0].is_finite()
        || !world_xy[1].is_finite()
        || !model.w.x.is_finite()
        || !model.w.y.is_finite()
    {
        return None;
    }
    let ax = model.x.x;
    let ay = model.x.y;
    let bx = model.y.x;
    let by = model.y.y;
    if !ax.is_finite() || !ay.is_finite() || !bx.is_finite() || !by.is_finite() {
        return None;
    }
    let det = ax * by - bx * ay;
    if !det.is_finite() || det.abs() <= MIN_AFFINE_DET {
        return None;
    }
    let dx = world_xy[0] - model.w.x;
    let dy = world_xy[1] - model.w.y;
    let lx = (dx * by - dy * bx) / det;
    let ly = (ax * dy - ay * dx) / det;
    (lx.is_finite() && ly.is_finite()).then_some([lx, ly])
}

/// Returns `true` when `sprite` produces a visible non-degenerate quad under `model` / `scale`.
#[inline]
#[must_use]
fn is_sprite_pickable(
    sprite: &SpriteRenderer,
    scale_opt: Option<&Scale>,
    has_clean_global: bool,
) -> Option<[f32; 2]> {
    if !sprite.enabled {
        return None;
    }
    let raw_size = sprite.sanitized_size();
    if raw_size[0] <= MIN_EXTENT_EPSILON || raw_size[1] <= MIN_EXTENT_EPSILON {
        return None;
    }
    if !has_clean_global && let Some(s) = scale_opt {
        let sx = if s.x.is_finite() { s.x } else { 1.0 };
        let sy = if s.y.is_finite() { s.y } else { 1.0 };
        if (raw_size[0] * sx).abs() <= MIN_EXTENT_EPSILON
            || (raw_size[1] * sy).abs() <= MIN_EXTENT_EPSILON
        {
            return None;
        }
    }
    Some(raw_size)
}

/// Tests whether `world_xy` hits an entity's 2D `Collider2D` shape in entity-local space.
#[must_use]
fn hit_test_collider_2d(
    model: &cgmath::Matrix4<f32>,
    col: &Collider2D,
    world_xy: [f32; 2],
) -> bool {
    let Some(local_xy) = world_to_entity_local_xy(model, world_xy) else {
        return false;
    };
    let ox = if col.offset[0].is_finite() {
        col.offset[0]
    } else {
        0.0
    };
    let oy = if col.offset[1].is_finite() {
        col.offset[1]
    } else {
        0.0
    };
    let dx = local_xy[0] - ox;
    let dy = local_xy[1] - oy;
    let det = model.x.x * model.y.y - model.y.x * model.x.y;
    let mirror = if det < 0.0 { -1.0 } else { 1.0 };
    let rot_off = if col.rotation_offset_rad.is_finite() {
        mirror * col.rotation_offset_rad
    } else {
        0.0
    };
    let (s, c) = rot_off.sin_cos();
    let px = c * dx + s * dy;
    let py = -s * dx + c * dy;

    match col.shape {
        ColliderShape2D::Circle {
            radius,
            edge_radius,
        } => {
            let r = radius.abs() + edge_radius.max(0.0);
            r.is_finite() && (px * px + py * py) <= r * r
        }
        _ => {
            let (min_xy, max_xy) = shape_2d_bounds(&col.shape);
            px >= min_xy[0] && px <= max_xy[0] && py >= min_xy[1] && py <= max_xy[1]
        }
    }
}

/// Resolves the front-most pickable 2D entity under viewport-local pixel `cursor_local`.
///
/// Mirrors the 2D batch renderer's ascending `SpriteSortKey` painter order (`sorting_layer`,
/// `order_in_layer`, `texture_sort_id`, then deterministic query order) so foreground sprites
/// always win over background sprites, non-rendered `Collider2D` triggers, and empty markers.
#[must_use]
pub fn pick_entity_2d(
    camera: &ae_camera::Camera,
    world: &ae_ecs::World,
    viewport_size: (u32, u32),
    cursor_local: (f32, f32),
) -> Option<ae_ecs::Entity> {
    let world_xy = screen_to_world_2d_z0(camera, viewport_size, cursor_local.0, cursor_local.1)?;
    let marker_radius =
        ortho_handle_half_size(camera, viewport_size.1 as f32) * EMPTY_MARKER_PICK_SCALE;
    let marker_radius_sq = marker_radius * marker_radius;

    let mut best: Option<(HitRank2D, ae_ecs::Entity)> = None;
    let mut sprite_draw_seq = 0usize;
    let mut line_scratch = LinePick2DScratch::default();

    let mut query = world.query::<(
        ae_ecs::Entity,
        Option<&GlobalTransform>,
        Option<&TransformDirty>,
        Option<&Position>,
        Option<&Rotation>,
        Option<&Scale>,
        Option<&SpriteRenderer>,
        Option<&LineRenderer>,
        Option<&Collider2D>,
        Option<&Hidden>,
    )>();

    for (
        query_seq,
        (
            ent,
            gt_opt,
            dirty_opt,
            pos_opt,
            rot_opt,
            scale_opt,
            sprite_opt,
            line_opt,
            col2d_opt,
            hidden_opt,
        ),
    ) in query.iter().enumerate()
    {
        if hidden_opt.is_some() {
            continue;
        }
        let gt_valid = gt_opt.filter(|_| dirty_opt.is_none());
        if pos_opt.is_none() && gt_valid.is_none() && line_opt.is_none() {
            continue;
        }
        let model = resolve_world_matrix(gt_valid, pos_opt, rot_opt, scale_opt);

        let candidate_rank = if let Some(sprite) = sprite_opt
            && let Some(raw_size) = is_sprite_pickable(sprite, scale_opt, gt_valid.is_some())
        {
            let sprite_seq = sprite_draw_seq;
            sprite_draw_seq += 1;
            let sprite_hit = world_to_entity_local_xy(&model, world_xy).is_some_and(|[lx, ly]| {
                lx.abs() <= 0.5 * raw_size[0] && ly.abs() <= 0.5 * raw_size[1]
            });
            let sprite_rank = sprite_hit.then(|| HitRank2D::Sprite {
                sort_key: SpriteSortKey::from_sprite(sprite).0,
                draw_seq: sprite_seq,
            });
            let line_rank = if let Some(line) = line_opt
                && line.enabled
                && line.points.len() >= 2
                && hit_test_line_2d(world, ent, line, world_xy, marker_radius, &mut line_scratch)
            {
                let line_seq = sprite_draw_seq;
                sprite_draw_seq += 1;
                Some(HitRank2D::Sprite {
                    sort_key: SpriteSortKey::from_layer_order_texture(
                        line.sorting_layer,
                        line.order_in_layer,
                        0,
                    )
                    .0,
                    draw_seq: line_seq,
                })
            } else {
                None
            };
            match (sprite_rank, line_rank) {
                (Some(s), Some(l)) => Some(if is_candidate_in_front(l, s) { l } else { s }),
                (Some(s), None) => Some(s),
                (None, Some(l)) => Some(l),
                (None, None) => col2d_opt
                    .filter(|c| hit_test_collider_2d(&model, c, world_xy))
                    .map(|_| HitRank2D::ColliderOnly { query_seq }),
            }
        } else if let Some(line) = line_opt
            && line.enabled
            && line.points.len() >= 2
        {
            let draw_seq = sprite_draw_seq;
            sprite_draw_seq += 1;
            if hit_test_line_2d(world, ent, line, world_xy, marker_radius, &mut line_scratch) {
                Some(HitRank2D::Sprite {
                    sort_key: SpriteSortKey::from_layer_order_texture(
                        line.sorting_layer,
                        line.order_in_layer,
                        0,
                    )
                    .0,
                    draw_seq,
                })
            } else if let Some(col2d) = col2d_opt
                && hit_test_collider_2d(&model, col2d, world_xy)
            {
                Some(HitRank2D::ColliderOnly { query_seq })
            } else {
                None
            }
        } else if let Some(col2d) = col2d_opt {
            hit_test_collider_2d(&model, col2d, world_xy)
                .then_some(HitRank2D::ColliderOnly { query_seq })
        } else if model.w.x.is_finite() && model.w.y.is_finite() {
            let dx = world_xy[0] - model.w.x;
            let dy = world_xy[1] - model.w.y;
            let dist_sq = dx * dx + dy * dy;
            (dist_sq.is_finite() && dist_sq <= marker_radius_sq).then_some(HitRank2D::EmptyMarker {
                dist_sq,
                entity_bits: ent.to_bits().get(),
            })
        } else {
            None
        };

        if let Some(rank) = candidate_rank
            && best.is_none_or(|(cur_rank, _)| is_candidate_in_front(rank, cur_rank))
        {
            best = Some((rank, ent));
        }
    }

    best.map(|(_, ent)| ent)
}

/// Performs 2D viewport entity selection and applies Shift multi-select / replacement semantics.
pub fn try_select_entity_2d(
    editor: &mut EditorState,
    camera: &ae_camera::Camera,
    world: &ae_ecs::World,
    input: &InputManager,
    viewport_size: (u32, u32),
    cursor_local: (f32, f32),
) {
    let selected = pick_entity_2d(camera, world, viewport_size, cursor_local);
    apply_entity_selection(editor, input, selected);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_camera::{Camera, ProjectionMode};
    use cgmath::{Deg, Quaternion, Rad, Rotation3};

    fn make_ortho_camera() -> Camera {
        Camera {
            position: cgmath::Point3::new(0.0, 0.0, 10.0),
            target: cgmath::Point3::new(0.0, 0.0, 0.0),
            yaw: cgmath::Deg(-90.0).into(),
            pitch: cgmath::Deg(0.0).into(),
            aspect: 1.0,
            fovy: 45.0,
            znear: 0.1,
            zfar: 2000.0,
            mode: ProjectionMode::Orthographic,
            ortho_scale: 10.0,
        }
    }

    fn sprite_quad_bounds_at_origin(cam: &Camera, world_xy: [f32; 2]) -> (f32, f32) {
        let half_h = cam.ortho_scale * 0.5;
        let half_w = half_h * cam.aspect;
        let mx = ((world_xy[0] / half_w) * 0.5 + 0.5) * 800.0;
        let my = (0.5 - (world_xy[1] / half_h) * 0.5) * 800.0;
        (mx, my)
    }

    #[test]
    fn test_pick_entity_2d_prefers_foreground_sorting_layer_and_order_over_background_collider() {
        let cam = make_ortho_camera();
        let mut world = ae_ecs::World::new();

        // Spawn background first without Collider2D (in 3D picking its [-0.5, 0.5] Z-box beat Collider2D [-0.25, 0.25]).
        let _bg = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default()
                .with_size(6.0, 6.0)
                .with_sorting(-10, 0),
        ));
        let fg = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default()
                .with_size(2.0, 2.0)
                .with_sorting(5, 3),
            Collider2D {
                shape: ColliderShape2D::Cuboid {
                    half_extents: [0.5, 0.5],
                    edge_radius: 0.0,
                },
                ..Default::default()
            },
        ));

        let center = sprite_quad_bounds_at_origin(&cam, [0.4, -0.4]);
        assert_eq!(pick_entity_2d(&cam, &world, (800, 800), center), Some(fg));
    }

    #[test]
    fn test_pick_entity_2d_ignores_3d_billboard_radius_and_hidden_or_disabled_sprites() {
        let cam = make_ortho_camera();
        let mut world = ae_ecs::World::new();

        // Empty marker at (0.3, 0.0) would have stolen clicks via 0.75 sphere in 3D picking.
        let _empty = world.spawn((Position::new(0.3, 0.0, 0.0),));
        // Hidden foreground sprite must be skipped completely.
        let _hidden_fg = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default()
                .with_size(4.0, 4.0)
                .with_sorting(100, 0),
            Hidden,
        ));
        // Disabled foreground sprite must be skipped in favor of visible sprite beneath.
        let _disabled_fg = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default()
                .with_size(4.0, 4.0)
                .with_sorting(50, 0)
                .with_enabled(false),
        ));
        let visible = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default()
                .with_size(4.0, 4.0)
                .with_sorting(0, 1),
        ));

        let click = sprite_quad_bounds_at_origin(&cam, [0.35, 0.0]);
        assert_eq!(
            pick_entity_2d(&cam, &world, (800, 800), click),
            Some(visible)
        );
    }

    #[test]
    fn test_pick_entity_2d_handles_rotated_scaled_sprite_and_rejects_degenerate_inputs() {
        let cam = make_ortho_camera();
        let mut world = ae_ecs::World::new();

        let q = Quaternion::from_angle_z(Rad::from(Deg(90.0)));
        // 4x1 sprite rotated +90 deg -> spans world X in [-0.5, 0.5], world Y in [-2.0, 2.0].
        let ent = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Rotation {
                x: q.v.x,
                y: q.v.y,
                z: q.v.z,
                w: q.s,
            },
            Scale::new(2.0, 1.0, 1.0),
            SpriteRenderer::default().with_size(2.0, 1.0),
        ));

        // Zero-area sprite with NaN size must never be picked or poison selection.
        let _nan_sprite = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default()
                .with_size(f32::NAN, 1.0)
                .with_sorting(999, 999),
        ));

        let rotated_top = sprite_quad_bounds_at_origin(&cam, [0.2, 1.6]);
        assert_eq!(
            pick_entity_2d(&cam, &world, (800, 800), rotated_top),
            Some(ent)
        );

        let outside_rotated = sprite_quad_bounds_at_origin(&cam, [1.6, 0.2]);
        assert_eq!(
            pick_entity_2d(&cam, &world, (800, 800), outside_rotated),
            None
        );

        // Collapsed 0x0 viewport and NaN cursor coordinates must return None safely.
        assert_eq!(pick_entity_2d(&cam, &world, (0, 0), (0.0, 0.0)), None);
        assert_eq!(
            pick_entity_2d(&cam, &world, (800, 800), (f32::NAN, 400.0)),
            None
        );
    }

    #[test]
    fn test_pick_entity_2d_selects_collider_only_trigger_when_no_sprite_covers_point() {
        let cam = make_ortho_camera();
        let mut world = ae_ecs::World::new();

        let trigger = world.spawn((
            Position::new(2.0, 1.0, 0.0),
            Scale::one(),
            Collider2D {
                shape: ColliderShape2D::Circle {
                    radius: 1.0,
                    edge_radius: 0.0,
                },
                ..Default::default()
            },
        ));

        let inside_circle = sprite_quad_bounds_at_origin(&cam, [2.5, 1.5]);
        assert_eq!(
            pick_entity_2d(&cam, &world, (800, 800), inside_circle),
            Some(trigger)
        );

        // Corner of [-1, 1] bounding square is outside unit circle radius (0.9^2 + 0.9^2 = 1.62 > 1.0).
        let outside_circle_corner = sprite_quad_bounds_at_origin(&cam, [2.9, 1.9]);
        assert_eq!(
            pick_entity_2d(&cam, &world, (800, 800), outside_circle_corner),
            None
        );
    }

    #[test]
    fn test_pick_entity_2d_equal_sort_key_tiebreaks_to_last_drawn_and_left_click_updates_selection()
    {
        use crate::interactions::selection::{LeftClickPressParams, on_left_click_pressed};
        use ae_camera::ViewportRect;
        use ae_input::KeyCode;

        let cam = make_ortho_camera();
        let mut world = ae_ecs::World::new();
        let mut editor = EditorState {
            is_2d: true,
            ..Default::default()
        };
        let mut gizmo_2d = ae_gizmos::Gizmo2D::default();

        // Both sprites share (sorting_layer=0, order=0, texture=None); second entity is drawn on top.
        let first = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default().with_size(2.0, 2.0),
        ));
        let second = world.spawn((
            Position::new(0.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default().with_size(2.0, 2.0),
        ));
        let side = world.spawn((
            Position::new(3.0, 0.0, 0.0),
            Scale::one(),
            SpriteRenderer::default().with_size(1.0, 1.0),
        ));

        let mut input = InputManager::new();
        let (mx_center, my_center) = sprite_quad_bounds_at_origin(&cam, [0.0, 0.0]);
        input.set_cursor_pos(mx_center as f64, my_center as f64);

        let rect = ViewportRect {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 800.0,
            max_y: 800.0,
        };
        on_left_click_pressed(
            &mut editor,
            &cam,
            None,
            &mut world,
            LeftClickPressParams {
                spatial_grid: None,
                window_size: (800, 800),
                last_viewport_rect: rect,
                scale_factor: 1.0,
                is_point_over_ui: &|_| false,
                is_edit_mode: true,
                input: &input,
                gizmo_2d: Some(&mut gizmo_2d),
                physics_2d_handles: None,
            },
        );
        assert_eq!(editor.selected_entities, vec![second]);
        assert!(!editor.selected_entities.contains(&first));

        // Shift+click side entity appends it to selection cleanly.
        input.process_key_event(KeyCode::ShiftLeft, ae_input::ElementState::Pressed);
        let (mx_side, my_side) = sprite_quad_bounds_at_origin(&cam, [3.0, 0.0]);
        input.set_cursor_pos(mx_side as f64, my_side as f64);
        on_left_click_pressed(
            &mut editor,
            &cam,
            None,
            &mut world,
            LeftClickPressParams {
                spatial_grid: None,
                window_size: (800, 800),
                last_viewport_rect: rect,
                scale_factor: 1.0,
                is_point_over_ui: &|_| false,
                is_edit_mode: true,
                input: &input,
                gizmo_2d: Some(&mut gizmo_2d),
                physics_2d_handles: None,
            },
        );
        assert_eq!(editor.selected_entities, vec![second, side]);
    }
}
