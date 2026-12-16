// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.
use super::core::{ActiveAxis, GizmoMode, GizmoScreenParams, TransformGizmo};
use super::math::{ray_plane, ray_segment_closest};
/// Gizmo picking — raycast intersection against gizmo axes and plane handles.
use cgmath::{InnerSpace, Rotation as _, Vector3};

impl TransformGizmo {
    /// Determines which axis handle the mouse ray is hovering over.
    ///
    /// Updates `self.hovered_axis` and returns the detected axis.
    pub fn check_intersection(
        &mut self,
        ray_origin: Vector3<f32>,
        ray_dir: Vector3<f32>,
        gizmo_pos: Vector3<f32>,
        camera_pos: Vector3<f32>,
        cam_forward: Vector3<f32>,
        screen: &GizmoScreenParams,
    ) -> ActiveAxis {
        if matches!(self.mode, GizmoMode::Pan | GizmoMode::Select) {
            return ActiveAxis::None;
        }

        let forward = cam_forward.normalize();
        let dist_cam = (camera_pos - gizmo_pos).dot(forward).abs().max(1e-6);

        let axis_len_world = screen.axis_length_world(dist_cam);
        let pick_radius_world = screen.pick_radius_world(dist_cam);

        let mut best_axis = ActiveAxis::None;
        let mut min_dist = pick_radius_world;

        if self.mode == GizmoMode::Rotate {
            let radius = axis_len_world;
            let planes = [
                (ActiveAxis::X, self.oriented_axis(Vector3::unit_x())),
                (ActiveAxis::Y, self.oriented_axis(Vector3::unit_y())),
                (ActiveAxis::Z, self.oriented_axis(Vector3::unit_z())),
            ];

            let view_dir_world = (camera_pos - gizmo_pos).normalize();
            let mut min_cam_dist = f32::MAX;

            for (axis, normal) in &planes {
                let denom = ray_dir.dot(*normal);
                if denom.abs() >= 0.25 {
                    // Standard ring plane intersection for face-on and moderate angles
                    if let Some(hit) = ray_plane(ray_origin, ray_dir, gizmo_pos, *normal) {
                        let d_center = (hit - gizmo_pos).magnitude();
                        if (d_center - radius).abs() < pick_radius_world * 2.5 {
                            // Ensure hit point is on the front hemisphere facing the camera
                            let to_hit = (hit - gizmo_pos).normalize();
                            if to_hit.dot(view_dir_world) >= -0.05 {
                                let cam_d = (hit - camera_pos).magnitude();
                                if cam_d < min_cam_dist {
                                    min_cam_dist = cam_d;
                                    best_axis = *axis;
                                }
                            }
                        }
                    }
                } else {
                    // Edge-on view fallback: ray is near-parallel to ring plane (|denom| < 0.25).
                    // Test intersection against camera view plane passing through gizmo center.
                    if let Some(hit_cam) = ray_plane(ray_origin, ray_dir, gizmo_pos, forward) {
                        let local_hit = hit_cam - gizmo_pos;
                        let dist_to_ring_plane = local_hit.dot(*normal).abs();
                        let dist_from_center = local_hit.magnitude();

                        if dist_to_ring_plane < pick_radius_world * 2.2
                            && dist_from_center >= radius * 0.2
                            && dist_from_center <= radius + pick_radius_world * 1.5
                        {
                            let cam_d = (hit_cam - camera_pos).magnitude();
                            if cam_d < min_cam_dist {
                                min_cam_dist = cam_d;
                                best_axis = *axis;
                            }
                        }
                    }
                }
            }

            // Feature B: Outer screen-space rotation ring picking in view plane.
            // Only select Screen axis when explicitly hovering on the outer perimeter,
            // strictly preventing it from hijacking clicks near the inner 3D axis rings.
            let outer_radius = radius * 1.15;
            if let Some(hit) = ray_plane(ray_origin, ray_dir, gizmo_pos, forward) {
                let d_center = (hit - gizmo_pos).magnitude();
                if (d_center - outer_radius).abs() < pick_radius_world * 1.3
                    && d_center > radius + pick_radius_world * 0.3
                {
                    let cam_d = (hit - camera_pos).magnitude();
                    if cam_d < min_cam_dist {
                        best_axis = ActiveAxis::Screen;
                    }
                }
            }
        } else {
            let axes = [
                (ActiveAxis::X, self.oriented_axis(Vector3::unit_x())),
                (ActiveAxis::Y, self.oriented_axis(Vector3::unit_y())),
                (ActiveAxis::Z, self.oriented_axis(Vector3::unit_z())),
            ];

            for (axis, dir) in &axes {
                let p1 = gizmo_pos + *dir * axis_len_world;
                let (dist, _) = ray_segment_closest(ray_origin, ray_dir, gizmo_pos, p1);

                if dist < min_dist {
                    min_dist = dist;
                    best_axis = *axis;
                }
            }

            if self.mode == GizmoMode::Translate {
                let radius = 0.03;
                let offset_world = (radius * 8.0) * axis_len_world;
                let size_world = (radius * 6.0) * axis_len_world;

                let planes = [
                    (ActiveAxis::PlaneXY, self.oriented_axis(Vector3::unit_z())),
                    (ActiveAxis::PlaneXZ, self.oriented_axis(Vector3::unit_y())),
                    (ActiveAxis::PlaneYZ, self.oriented_axis(Vector3::unit_x())),
                ];

                let mut closest_cam_dist = f32::MAX;

                for (p_axis, normal) in &planes {
                    if let Some(hit) = ray_plane(ray_origin, ray_dir, gizmo_pos, *normal) {
                        let local = hit - gizmo_pos;
                        let mut in_quad = false;
                        match p_axis {
                            ActiveAxis::PlaneXY => {
                                if local.x >= offset_world
                                    && local.x <= offset_world + size_world
                                    && local.y >= offset_world
                                    && local.y <= offset_world + size_world
                                {
                                    in_quad = true;
                                }
                            }
                            ActiveAxis::PlaneXZ => {
                                if local.x >= offset_world
                                    && local.x <= offset_world + size_world
                                    && local.z >= offset_world
                                    && local.z <= offset_world + size_world
                                {
                                    in_quad = true;
                                }
                            }
                            ActiveAxis::PlaneYZ
                                if local.y >= offset_world
                                    && local.y <= offset_world + size_world
                                    && local.z >= offset_world
                                    && local.z <= offset_world + size_world =>
                            {
                                in_quad = true;
                            }
                            _ => {}
                        }

                        if in_quad {
                            let cam_dist = (hit - camera_pos).magnitude();
                            if cam_dist < closest_cam_dist {
                                closest_cam_dist = cam_dist;
                                best_axis = *p_axis;
                            }
                        }
                    }
                }
            }

            // Center Free-Transform O-Ring Check (Scale & Translate modes)
            // Only activates when the user hovers tightly at the center root origin,
            // giving natural priority to axis handles when moving along the arrows.
            if (self.mode == GizmoMode::Scale || self.mode == GizmoMode::Translate)
                && let Some(hit) = ray_plane(ray_origin, ray_dir, gizmo_pos, forward)
            {
                let dist_center_plane = (hit - gizmo_pos).magnitude();
                let o_ring_radius = axis_len_world * 0.12;
                let is_tight_center = dist_center_plane < o_ring_radius * 0.75;
                let is_near_center_and_not_on_axis =
                    dist_center_plane < o_ring_radius && min_dist > pick_radius_world * 0.6;

                if is_tight_center || is_near_center_and_not_on_axis {
                    best_axis = ActiveAxis::Free;
                }
            }
        }

        self.hovered_axis = best_axis;
        best_axis
    }

    /// Returns the given world-axis direction rotated by the entity's rotation
    /// when in Local space mode, or the original direction in World mode.
    pub(crate) fn oriented_axis(&self, world_dir: Vector3<f32>) -> Vector3<f32> {
        match self.space {
            super::space::GizmoSpace::Local => self.entity_rotation.rotate_vector(world_dir),
            super::space::GizmoSpace::World => world_dir,
        }
    }
}
