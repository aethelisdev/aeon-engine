// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
#![deny(clippy::unwrap_used)]

use super::gizmo_drag::gizmo_screen_params;
use super::viewport::{map_window_to_viewport, should_pass_to_3d};
use crate::editor_state::EditorState;
use crate::picking;
use ae_input::{InputManager, KeyCode};
use ae_plugin_api::{Position, Rotation, Scale};
use cgmath::{EuclideanSpace, InnerSpace, Point3, Quaternion, SquareMatrix, Vector3};

/// Creates a picking ray from screen-space mouse coordinates.
pub fn create_ray(
    camera: &ae_camera::Camera,
    window_size: (u32, u32),
    mx: f32,
    my: f32,
) -> Option<picking::Ray> {
    let width = window_size.0 as f32;
    let height = window_size.1 as f32;
    let vp_matrix = camera.build_view_projection_matrix();
    picking::create_ray(mx, my, width, height, &vp_matrix)
}

/// Parameters for processing left-click press events in the viewport.
pub struct LeftClickPressParams<'a> {
    pub spatial_grid: Option<&'a ae_transform::SpatialGrid>,
    pub window_size: (u32, u32),
    pub last_viewport_rect: ae_camera::ViewportRect,
    pub scale_factor: f32,
    pub is_point_over_ui: &'a dyn Fn([f32; 2]) -> bool,
    pub is_edit_mode: bool,
    pub input: &'a InputManager,
    pub gizmo_2d: Option<&'a mut ae_gizmos::Gizmo2D>,
    pub physics_2d_handles: Option<&'a mut ae_gizmos::Physics2DGizmoTool>,
}

/// Handles left-click press in Edit Mode — initiates 2D/3D gizmo/handle drag or entity selection.
pub fn on_left_click_pressed(
    editor: &mut EditorState,
    camera: &ae_camera::Camera,
    gizmo_3d: Option<&mut ae_gizmos::TransformGizmo>,
    world: &mut ae_ecs::World,
    params: LeftClickPressParams<'_>,
) {
    let LeftClickPressParams {
        spatial_grid,
        window_size,
        last_viewport_rect,
        scale_factor,
        is_point_over_ui,
        is_edit_mode,
        input,
        gizmo_2d,
        physics_2d_handles,
    } = params;

    if !is_edit_mode {
        return;
    }
    if !should_pass_to_3d(input, last_viewport_rect, scale_factor, is_point_over_ui) {
        return;
    }

    let (mx, my) = input.cursor_pos();
    let (local_mx, local_my, local_size) =
        map_window_to_viewport(mx, my, window_size, last_viewport_rect, scale_factor);
    let ray = match create_ray(camera, local_size, local_mx, local_my) {
        Some(r) => r,
        None => return,
    };

    let mut gizmo_drag_started = false;
    if editor.is_2d
        && let Some(tool) = physics_2d_handles
        && let Some(world_xy) =
            super::physics_2d_handles::screen_to_world_2d_z0(camera, local_size, local_mx, local_my)
    {
        let pick_r =
            super::physics_2d_handles::ortho_handle_half_size(camera, local_size.1 as f32) * 1.6;
        if let Some(hit) = tool.begin_drag(world_xy, pick_r) {
            gizmo_drag_started = true;
            editor.gizmo_dragging = true;
            editor.current_edit_snapshots.clear();
            let target_bits = match hit.kind {
                ae_gizmos::Physics2DHandleKind::ColliderVertex { entity_bits, .. }
                | ae_gizmos::Physics2DHandleKind::JointAnchorA { entity_bits }
                | ae_gizmos::Physics2DHandleKind::JointAnchorB { entity_bits } => entity_bits,
            };
            if let Some(ent) = ae_ecs::Entity::from_bits(target_bits) {
                editor.current_edit_snapshots.insert(
                    ent,
                    crate::undo_redo::EntitySnapshot::capture_with_registry(
                        world,
                        ent,
                        editor.component_registry,
                    ),
                );
            }
        }
    }

    if !gizmo_drag_started
        && editor.is_2d
        && let Some(g2d) = gizmo_2d
    {
        gizmo_drag_started = super::gizmo_2d::begin_gizmo_2d_drag(
            editor,
            camera,
            g2d,
            world,
            local_size,
            (local_mx, local_my),
        );
    }

    if !gizmo_drag_started
        && !editor.is_2d
        && let Some(gizmo_system) = gizmo_3d
        && let Some(&selected_ent) = editor.selected_entities.first()
    {
        let gizmo_world_pos = ae_transform::world_translation_for_entity(world, selected_ent);

        if let Some(pos) = gizmo_world_pos {
            let camera_pos = camera.position.to_vec();
            let cam_forward = camera.get_forward();
            let gizmo_screen = gizmo_screen_params(camera, local_size);

            gizmo_system.space = editor.gizmo_space;
            if let Ok(r) = world.get_copied::<Rotation>(selected_ent) {
                gizmo_system.entity_rotation = Quaternion::new(r.w, r.x, r.y, r.z);
            }

            gizmo_system.handle_input(ae_gizmos::GizmoInputParams {
                ray_origin: ray.origin.to_vec(),
                ray_dir: ray.direction,
                gizmo_pos: pos,
                camera_pos,
                cam_forward,
                screen: &gizmo_screen,
                left_just_pressed: true,
                left_pressed: false,
                left_released: false,
            });
        }

        if gizmo_system.dragging_active() {
            gizmo_drag_started = true;
            editor.gizmo_dragging = true;
            super::gizmo_2d::capture_selected_start_transforms(editor, world);
            log::info!("Gizmo dragging started for entity: {:?}", selected_ent);
        }
    }

    if !gizmo_drag_started {
        if editor.is_2d {
            super::selection_2d::try_select_entity_2d(
                editor,
                camera,
                world,
                input,
                local_size,
                (local_mx, local_my),
            );
        } else {
            try_select_entity(editor, world, spatial_grid, input, &ray);
        }
    }
}

/// Applies Shift-toggle multi-selection or single-entity replacement onto [`EditorState`].
pub(super) fn apply_entity_selection(
    editor: &mut EditorState,
    input: &InputManager,
    selected: Option<ae_ecs::Entity>,
) {
    if let Some(ent) = selected {
        let shift =
            input.is_key_pressed(KeyCode::ShiftLeft) || input.is_key_pressed(KeyCode::ShiftRight);
        if shift {
            if editor.selected_entities.contains(&ent) {
                editor.selected_entities.retain(|e| *e != ent);
                editor.selected_entities_set.remove(&ent);
            } else {
                editor.selected_entities.push(ent);
                editor.selected_entities_set.insert(ent);
            }
        } else {
            editor.selected_entities.clear();
            editor.selected_entities.push(ent);
            editor.selected_entities_set.clear();
            editor.selected_entities_set.insert(ent);
        }
    } else {
        editor.selected_entities.clear();
        editor.selected_entities_set.clear();
    }
}

/// Performs raycast entity selection via AABB intersection testing.
pub fn try_select_entity(
    editor: &mut EditorState,
    world: &mut ae_ecs::World,
    spatial_grid: Option<&ae_transform::SpatialGrid>,
    input: &InputManager,
    ray: &picking::Ray,
) {
    let mut closest_dist = f32::MAX;
    let mut selected = None;

    let total_ents = world.len() as usize;
    let active_grid = spatial_grid.filter(|g| total_ents >= 150_000 && !g.cells.is_empty());

    if let Some(spatial_grid) = active_grid {
        let cell_size = spatial_grid.cell_size;
        let mut candidates = Vec::new();

        let pad = 25.0;
        for (&(cx, cy, cz), entities) in &spatial_grid.cells {
            let min = [
                cx as f32 * cell_size - pad,
                cy as f32 * cell_size - pad,
                cz as f32 * cell_size - pad,
            ];
            let max = [
                (cx + 1) as f32 * cell_size + pad,
                (cy + 1) as f32 * cell_size + pad,
                (cz + 1) as f32 * cell_size + pad,
            ];

            if picking::intersect_aabb(ray, min, max).is_some() {
                candidates.extend_from_slice(entities);
            }
        }

        for &ent in &candidates {
            let mut q = world.query_one::<(
                Option<&ae_plugin_api::GlobalTransform>,
                Option<&ae_plugin_api::TransformDirty>,
                Option<&Position>,
                Option<&Rotation>,
                Option<&Scale>,
                Option<&ae_plugin_api::BoundingBox>,
                Option<&ae_plugin_api::LineRenderer>,
            )>(ent);

            if let Ok((gt, dirty, pos, rot, scale, bbox, line_opt)) = q.get() {
                if line_opt.is_some() && bbox.is_none() {
                    continue;
                }
                let gt_valid = gt.filter(|_| dirty.is_none());
                let model = ae_transform::resolve_world_matrix(gt_valid, pos, rot, scale);
                let (min, max) = if let Some(b) = bbox {
                    (b.min, b.max)
                } else {
                    ([-0.5; 3], [0.5; 3])
                };

                if let Some(t_world) = intersect_model_aabb(ray, model, min, max)
                    && t_world < closest_dist
                {
                    closest_dist = t_world;
                    selected = Some(ent);
                }
            }
        }
    } else {
        let mut query = world.query::<(
            ae_ecs::Entity,
            Option<&ae_plugin_api::GlobalTransform>,
            Option<&ae_plugin_api::TransformDirty>,
            Option<&Position>,
            Option<&Rotation>,
            Option<&Scale>,
            Option<&ae_plugin_api::Shape>,
            Option<&ae_plugin_api::Collider>,
            Option<&ae_plugin_api::Collider2D>,
            Option<&ae_plugin_api::BoundingBox>,
            Option<&ae_plugin_api::LineRenderer>,
        )>();

        for (ent, gt, dirty, pos, rot, scale, shape_opt, col_opt, col2d_opt, bbox, line_opt) in
            query.iter()
        {
            if line_opt.is_some()
                && bbox.is_none()
                && shape_opt.is_none()
                && col_opt.is_none()
                && col2d_opt.is_none()
            {
                continue;
            }
            let gt_valid = gt.filter(|_| dirty.is_none());
            let model = ae_transform::resolve_world_matrix(gt_valid, pos, rot, scale);
            let (min, max) = entity_local_bounds(bbox, shape_opt, col_opt, col2d_opt);

            if let Some(t_world) = intersect_model_aabb(ray, model, min, max)
                && t_world < closest_dist
            {
                closest_dist = t_world;
                selected = Some(ent);
            }
        }
    }

    // --- 3D LINE RENDERER SEGMENT PICKING ---
    if let Some((ent, t_world)) = crate::line_tools::pick_line_entity(world, ray, 0.25)
        && t_world < closest_dist
    {
        closest_dist = t_world;
        selected = Some(ent);
    }

    // --- 3D VIEWPORT BILLBOARD ICON PICKING ---
    // Allows selecting Light, Audio, Camera, or empty entities by clicking their 3D billboard icons.
    // Skip `LineRenderer` entities so empty origins on `LineSpace::World` lines do not steal hits.
    for (ent, _pos) in world.query::<(ae_ecs::Entity, &Position)>().iter() {
        if world.has::<ae_plugin_api::LineRenderer>(ent) {
            continue;
        }
        let Some(world_pos) = ae_transform::world_translation_for_entity(world, ent) else {
            continue;
        };
        let sphere_center = Point3::new(world_pos.x, world_pos.y, world_pos.z);
        if let Some(t_world) = picking::intersect_sphere(ray, sphere_center, 0.75)
            && t_world < closest_dist
        {
            closest_dist = t_world;
            selected = Some(ent);
        }
    }

    apply_entity_selection(editor, input, selected);
}

/// Computes local-space axis-aligned bounds from `BoundingBox`, `Shape`, `Collider`, or
/// `Collider2D` components without allocating.
pub(crate) fn entity_local_bounds(
    bbox: Option<&ae_plugin_api::BoundingBox>,
    shape_opt: Option<&ae_plugin_api::Shape>,
    col_opt: Option<&ae_plugin_api::Collider>,
    col2d_opt: Option<&ae_plugin_api::Collider2D>,
) -> ([f32; 3], [f32; 3]) {
    if let Some(b) = bbox {
        (b.min, b.max)
    } else if let Some(shape) = shape_opt {
        match shape {
            ae_plugin_api::Shape::Capsule => ([-0.35, -0.5, -0.35], [0.35, 0.5, 0.35]),
            ae_plugin_api::Shape::Torus => ([-0.5, -0.15, -0.5], [0.5, 0.15, 0.5]),
            _ => ([-0.5; 3], [0.5; 3]),
        }
    } else if let Some(col) = col_opt {
        match col.shape {
            ae_plugin_api::ColliderShape::Box { half_extents } => (
                [-half_extents[0], -half_extents[1], -half_extents[2]],
                [half_extents[0], half_extents[1], half_extents[2]],
            ),
            ae_plugin_api::ColliderShape::Sphere { radius } => {
                ([-radius, -radius, -radius], [radius, radius, radius])
            }
            ae_plugin_api::ColliderShape::Capsule {
                half_height,
                radius,
                center_y,
            } => (
                [-radius, -half_height - radius + center_y, -radius],
                [radius, half_height + radius + center_y, radius],
            ),
            _ => ([-0.5; 3], [0.5; 3]),
        }
    } else if let Some(col2d) = col2d_opt {
        collider_2d_local_bounds(col2d)
    } else {
        ([-0.5; 3], [0.5; 3])
    }
}

/// Parameters for processing left-click release events in the viewport.
pub struct LeftClickReleaseParams<'a> {
    pub input: &'a ae_input::InputManager,
    pub window_size: (u32, u32),
    pub last_viewport_rect: ae_camera::ViewportRect,
    pub scale_factor: f32,
    pub is_edit_mode: bool,
    pub gizmo_2d: Option<&'a mut ae_gizmos::Gizmo2D>,
    pub physics_2d_handles: Option<&'a mut ae_gizmos::Physics2DGizmoTool>,
}

/// Handles left-click release — finalizes 2D/3D gizmo/handle drag and commits undo history.
pub fn on_left_click_released(
    editor: &mut EditorState,
    camera: &ae_camera::Camera,
    gizmo_3d: Option<&mut ae_gizmos::TransformGizmo>,
    world: &mut ae_ecs::World,
    params: LeftClickReleaseParams<'_>,
) {
    let LeftClickReleaseParams {
        input,
        window_size,
        last_viewport_rect,
        scale_factor,
        is_edit_mode,
        gizmo_2d,
        physics_2d_handles,
    } = params;

    if editor.gizmo_dragging && is_edit_mode {
        if let Some(tool) = physics_2d_handles
            && tool.is_dragging()
        {
            if let Some(kind) = tool.active_target() {
                let target_bits = match kind {
                    ae_gizmos::Physics2DHandleKind::ColliderVertex { entity_bits, .. }
                    | ae_gizmos::Physics2DHandleKind::JointAnchorA { entity_bits }
                    | ae_gizmos::Physics2DHandleKind::JointAnchorB { entity_bits } => entity_bits,
                };
                if let Some(ent) = ae_ecs::Entity::from_bits(target_bits) {
                    crate::history::commit_undo_history(editor, world, ent);
                }
            }
            tool.end_drag();
            editor.gizmo_dragging = false;
            return;
        }
        if let Some(g2d) = gizmo_2d
            && g2d.dragging
        {
            if let Some(&sel) = editor.selected_entities.first() {
                crate::history::commit_undo_history(editor, world, sel);
            }
            g2d.end_drag();
            editor.gizmo_dragging = false;
            return;
        }
        let (mx, my) = input.cursor_pos();
        let (local_mx, local_my, local_size) =
            map_window_to_viewport(mx, my, window_size, last_viewport_rect, scale_factor);
        if let (Some(gizmo_system), Some(&sel), Some(ray)) = (
            gizmo_3d,
            editor.selected_entities.first(),
            create_ray(camera, local_size, local_mx, local_my),
        ) {
            if let Ok(pos0) = world.get_copied::<Position>(sel) {
                let camera_pos = camera.position.to_vec();
                let cam_forward = camera.get_forward();
                let gizmo_screen = gizmo_screen_params(camera, local_size);

                gizmo_system.space = editor.gizmo_space;
                if let Ok(r) = world.get_copied::<Rotation>(sel) {
                    gizmo_system.entity_rotation = Quaternion::new(r.w, r.x, r.y, r.z);
                }

                gizmo_system.handle_input(ae_gizmos::GizmoInputParams {
                    ray_origin: ray.origin.to_vec(),
                    ray_dir: ray.direction,
                    gizmo_pos: Vector3::new(pos0.x, pos0.y, pos0.z),
                    camera_pos,
                    cam_forward,
                    screen: &gizmo_screen,
                    left_just_pressed: false,
                    left_pressed: false,
                    left_released: true,
                });
            }
            crate::history::commit_undo_history(editor, world, sel);
        }
        editor.gizmo_dragging = false;
    }
}

fn collider_2d_local_bounds(col: &ae_plugin_api::Collider2D) -> ([f32; 3], [f32; 3]) {
    let (mut min_xy, mut max_xy) = shape_2d_bounds(&col.shape);
    min_xy[0] += col.offset[0];
    max_xy[0] += col.offset[0];
    min_xy[1] += col.offset[1];
    max_xy[1] += col.offset[1];
    ([min_xy[0], min_xy[1], -0.25], [max_xy[0], max_xy[1], 0.25])
}

pub(super) fn shape_2d_bounds(shape: &ae_plugin_api::ColliderShape2D) -> ([f32; 2], [f32; 2]) {
    match shape {
        ae_plugin_api::ColliderShape2D::Cuboid {
            half_extents,
            edge_radius,
        } => {
            let hx = half_extents[0].abs() + edge_radius.max(0.0);
            let hy = half_extents[1].abs() + edge_radius.max(0.0);
            ([-hx, -hy], [hx, hy])
        }
        ae_plugin_api::ColliderShape2D::Circle {
            radius,
            edge_radius,
        } => {
            let r = radius.abs() + edge_radius.max(0.0);
            ([-r, -r], [r, r])
        }
        ae_plugin_api::ColliderShape2D::Capsule {
            half_height,
            radius,
            horizontal,
            edge_radius,
        } => {
            let r = radius.abs() + edge_radius.max(0.0);
            let hh = half_height.abs();
            if *horizontal {
                ([-(hh + r), -r], [hh + r, r])
            } else {
                ([-r, -(hh + r)], [r, hh + r])
            }
        }
        ae_plugin_api::ColliderShape2D::Segment { a, b, edge_radius } => {
            let r = edge_radius.max(0.0);
            (
                [a[0].min(b[0]) - r, a[1].min(b[1]) - r],
                [a[0].max(b[0]) + r, a[1].max(b[1]) + r],
            )
        }
        ae_plugin_api::ColliderShape2D::Triangle {
            a,
            b,
            c,
            edge_radius,
        } => {
            let r = edge_radius.max(0.0);
            (
                [a[0].min(b[0]).min(c[0]) - r, a[1].min(b[1]).min(c[1]) - r],
                [a[0].max(b[0]).max(c[0]) + r, a[1].max(b[1]).max(c[1]) + r],
            )
        }
        ae_plugin_api::ColliderShape2D::ConvexPolygon {
            points,
            edge_radius,
        }
        | ae_plugin_api::ColliderShape2D::Polygon {
            points,
            edge_radius,
        }
        | ae_plugin_api::ColliderShape2D::Polyline {
            vertices: points,
            edge_radius,
            ..
        } => {
            let Some(first) = points.first() else {
                return ([-0.5, -0.5], [0.5, 0.5]);
            };
            let mut min_x = first[0];
            let mut max_x = first[0];
            let mut min_y = first[1];
            let mut max_y = first[1];
            for p in points {
                min_x = min_x.min(p[0]);
                max_x = max_x.max(p[0]);
                min_y = min_y.min(p[1]);
                max_y = max_y.max(p[1]);
            }
            let r = edge_radius.max(0.0);
            ([min_x - r, min_y - r], [max_x + r, max_y + r])
        }
        _ => ([-0.5, -0.5], [0.5, 0.5]),
    }
}

pub(crate) fn intersect_model_aabb(
    ray: &picking::Ray,
    model: cgmath::Matrix4<f32>,
    min: [f32; 3],
    max: [f32; 3],
) -> Option<f32> {
    let ray_mag = ray.direction.magnitude();
    if !ray_mag.is_finite() || ray_mag <= 1e-6 {
        return None;
    }

    let inv_model = model.invert().unwrap_or_else(|| {
        cgmath::Matrix4::from_translation(Vector3::new(model.w.x, model.w.y, model.w.z))
            .invert()
            .unwrap_or_else(cgmath::Matrix4::identity)
    });

    let l_org_v4 = inv_model * ray.origin.to_homogeneous();
    if !l_org_v4.w.is_finite() || l_org_v4.w.abs() <= 1e-6 {
        return None;
    }

    let l_dir_v4 =
        inv_model * cgmath::Vector4::new(ray.direction.x, ray.direction.y, ray.direction.z, 0.0);
    let l_dir = l_dir_v4.truncate();
    let l_mag = l_dir.magnitude();
    if !l_mag.is_finite() || l_mag <= 1e-6 {
        return None;
    }

    let l_max_dist = ray.max_dist / ray_mag * l_mag;
    if !l_max_dist.is_finite() {
        return None;
    }

    let local_ray = picking::Ray {
        origin: Point3::from_vec(l_org_v4.truncate() / l_org_v4.w),
        direction: l_dir / l_mag,
        max_dist: l_max_dist,
    };
    let t_local = picking::intersect_aabb(&local_ray, min, max)?;
    let t_world = t_local * (ray_mag / l_mag);
    t_world.is_finite().then_some(t_world)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_intersect_model_aabb_rejects_degenerate_rays_and_singular_matrices() {
        let valid_ray = picking::Ray {
            origin: Point3::new(0.0, 0.0, 5.0),
            direction: Vector3::new(0.0, 0.0, -1.0),
            max_dist: 100.0,
        };
        let t = intersect_model_aabb(&valid_ray, cgmath::Matrix4::identity(), [-0.5; 3], [0.5; 3])
            .expect("valid center hit");
        assert!((t - 4.5).abs() < 1e-4);

        // Zero-length ray direction must return None cleanly instead of NaN.
        let zero_ray = picking::Ray {
            origin: Point3::new(0.0, 0.0, 5.0),
            direction: Vector3::new(0.0, 0.0, 0.0),
            max_dist: 100.0,
        };
        assert_eq!(
            intersect_model_aabb(&zero_ray, cgmath::Matrix4::identity(), [-0.5; 3], [0.5; 3]),
            None
        );

        // Zero-scale singular matrix falls back safely to translation picking without NaN.
        let zero_scale = cgmath::Matrix4::from_scale(0.0);
        let fallback_hit = intersect_model_aabb(&valid_ray, zero_scale, [-0.5; 3], [0.5; 3]);
        assert!(fallback_hit.is_some_and(f32::is_finite));

        // Explicit NaN matrix position must return None cleanly instead of propagating NaN.
        let mut nan_mat = cgmath::Matrix4::identity();
        nan_mat.w.x = f32::NAN;
        assert_eq!(
            intersect_model_aabb(&valid_ray, nan_mat, [-0.5; 3], [0.5; 3]),
            None
        );
    }
}
