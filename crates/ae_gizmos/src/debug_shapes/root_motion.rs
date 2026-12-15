// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU-free 3D root-motion trajectory and motion-warping target wireframe builders.
//!
//! Generates paired [`DebugLineVertex`] line segments for Edit-mode clip path visualization,
//! forward yaw ticks, scrubbed playhead markers, and [`MotionWarp`] target crosshairs without
//! any `wgpu` dependency.

use super::shapes::DebugShapes;
use super::vertex::DebugLineVertex;

/// Single world-space waypoint sampled along an extracted root-motion trajectory.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RootMotionTrailPoint {
    /// World-space `[x, y, z]` trajectory sample position in meters.
    pub world_pos: [f32; 3],
    /// Normalized world-space forward yaw direction `[x, y, z]` in meters.
    pub forward_xz: [f32; 3],
    /// Normalized clip timestamp in `[0.0, 1.0]` corresponding to this sample.
    pub norm_time: f32,
}

/// World-space motion-warping anchor crosshair emitted along the root-motion preview.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RootMotionWarpGizmoMarker {
    /// World-space `[x, y, z]` target coordinate in meters.
    pub world_pos: [f32; 3],
    /// True when the active scrubbed playhead timestamp lies inside this warp window.
    pub active_at_playhead: bool,
}

const TRAIL_COLOR: [f32; 3] = [0.18, 0.88, 0.92];
const HEADING_TICK_COLOR: [f32; 3] = [0.35, 0.95, 0.72];
const PLAYHEAD_COLOR: [f32; 3] = [1.0, 0.78, 0.18];
const WARP_ACTIVE_COLOR: [f32; 3] = [0.25, 0.95, 0.55];
const WARP_IDLE_COLOR: [f32; 3] = [0.95, 0.62, 0.22];

impl DebugShapes {
    /// Appends paired wireframe line segments visualizing a 3D root-motion trajectory,
    /// directional heading ticks, an optional scrubbed playhead marker, and motion-warp targets.
    ///
    /// Ignores any sample or marker containing non-finite coordinates (`NaN` / `±inf`) and always
    /// maintains an even vertex count for `LineList` rendering.
    pub fn generate_root_motion_trajectory(
        verts: &mut Vec<DebugLineVertex>,
        points: &[RootMotionTrailPoint],
        active_playhead: Option<RootMotionTrailPoint>,
        warp_markers: &[RootMotionWarpGizmoMarker],
    ) {
        let tick_stride = (points.len() / 8).max(1);
        for (idx, pair) in points.windows(2).enumerate() {
            let a = pair[0];
            let b = pair[1];
            if is_finite_vec3(a.world_pos) && is_finite_vec3(b.world_pos) {
                push_segment(verts, a.world_pos, b.world_pos, TRAIL_COLOR);
                if idx % tick_stride == 0 {
                    push_heading_tick(verts, a.world_pos, a.forward_xz, 0.18, HEADING_TICK_COLOR);
                }
            }
        }

        if let Some(last) = points.last()
            && points.len() >= 2
            && is_finite_vec3(last.world_pos)
        {
            push_heading_tick(
                verts,
                last.world_pos,
                last.forward_xz,
                0.22,
                HEADING_TICK_COLOR,
            );
        }

        if let Some(cursor) = active_playhead
            && is_finite_vec3(cursor.world_pos)
        {
            let p = cursor.world_pos;
            push_segment(verts, p, [p[0], p[1] + 0.45, p[2]], PLAYHEAD_COLOR);
            push_diamond_xz(verts, [p[0], p[1] + 0.02, p[2]], 0.16, PLAYHEAD_COLOR);
            push_heading_tick(
                verts,
                [p[0], p[1] + 0.02, p[2]],
                cursor.forward_xz,
                0.28,
                PLAYHEAD_COLOR,
            );
        }

        for marker in warp_markers {
            if !is_finite_vec3(marker.world_pos) {
                continue;
            }
            let color = if marker.active_at_playhead {
                WARP_ACTIVE_COLOR
            } else {
                WARP_IDLE_COLOR
            };
            push_warp_crosshair(verts, marker.world_pos, 0.22, color);
        }
    }
}

#[inline]
fn is_finite_vec3(v: [f32; 3]) -> bool {
    v[0].is_finite() && v[1].is_finite() && v[2].is_finite()
}

#[inline]
fn push_segment(verts: &mut Vec<DebugLineVertex>, a: [f32; 3], b: [f32; 3], color: [f32; 3]) {
    verts.push(DebugLineVertex { position: a, color });
    verts.push(DebugLineVertex { position: b, color });
}

fn push_heading_tick(
    verts: &mut Vec<DebugLineVertex>,
    origin: [f32; 3],
    forward: [f32; 3],
    length: f32,
    color: [f32; 3],
) {
    if !is_finite_vec3(forward) {
        return;
    }
    let len_sq = forward[0] * forward[0] + forward[1] * forward[1] + forward[2] * forward[2];
    if len_sq <= 1e-8 {
        return;
    }
    let inv = length / len_sq.sqrt();
    let tip = [
        origin[0] + forward[0] * inv,
        origin[1] + forward[1] * inv,
        origin[2] + forward[2] * inv,
    ];
    push_segment(verts, origin, tip, color);
}

fn push_diamond_xz(
    verts: &mut Vec<DebugLineVertex>,
    center: [f32; 3],
    radius: f32,
    color: [f32; 3],
) {
    let corners = [
        [center[0] + radius, center[1], center[2]],
        [center[0], center[1], center[2] + radius],
        [center[0] - radius, center[1], center[2]],
        [center[0], center[1], center[2] - radius],
    ];
    for i in 0..4 {
        push_segment(verts, corners[i], corners[(i + 1) % 4], color);
    }
}

fn push_warp_crosshair(
    verts: &mut Vec<DebugLineVertex>,
    pos: [f32; 3],
    radius: f32,
    color: [f32; 3],
) {
    push_segment(
        verts,
        [pos[0] - radius, pos[1], pos[2]],
        [pos[0] + radius, pos[1], pos[2]],
        color,
    );
    push_segment(
        verts,
        [pos[0], pos[1], pos[2] - radius],
        [pos[0], pos[1], pos[2] + radius],
        color,
    );
    push_segment(
        verts,
        [pos[0], pos[1], pos[2]],
        [pos[0], pos[1] + radius * 1.5, pos[2]],
        color,
    );
    push_diamond_xz(verts, pos, radius * 0.75, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_root_motion_trajectory_builds_even_line_pairs_and_markers() {
        let points = [
            RootMotionTrailPoint {
                world_pos: [0.0, 0.0, 0.0],
                forward_xz: [0.0, 0.0, 1.0],
                norm_time: 0.0,
            },
            RootMotionTrailPoint {
                world_pos: [0.0, 0.0, 1.5],
                forward_xz: [0.2, 0.0, 0.98],
                norm_time: 0.5,
            },
            RootMotionTrailPoint {
                world_pos: [0.5, 0.0, 3.0],
                forward_xz: [0.4, 0.0, 0.91],
                norm_time: 1.0,
            },
        ];
        let cursor = RootMotionTrailPoint {
            world_pos: [0.0, 0.0, 1.5],
            forward_xz: [0.2, 0.0, 0.98],
            norm_time: 0.5,
        };
        let warps = [
            RootMotionWarpGizmoMarker {
                world_pos: [0.5, 0.0, 3.0],
                active_at_playhead: true,
            },
            RootMotionWarpGizmoMarker {
                world_pos: [1.0, 0.0, 4.0],
                active_at_playhead: false,
            },
        ];

        let mut verts = Vec::new();
        DebugShapes::generate_root_motion_trajectory(&mut verts, &points, Some(cursor), &warps);

        assert!(!verts.is_empty());
        assert_eq!(
            verts.len() % 2,
            0,
            "LineList debug vertices must remain strictly paired"
        );
        assert!(verts.iter().any(|v| v.color == WARP_ACTIVE_COLOR));
        assert!(verts.iter().any(|v| v.color == WARP_IDLE_COLOR));
        assert!(verts.iter().any(|v| v.color == PLAYHEAD_COLOR));
    }

    #[test]
    fn test_root_motion_trajectory_ignores_empty_and_non_finite_faults() {
        let mut empty_verts = Vec::new();
        DebugShapes::generate_root_motion_trajectory(&mut empty_verts, &[], None, &[]);
        assert!(empty_verts.is_empty());

        let toxic_points = [
            RootMotionTrailPoint {
                world_pos: [f32::NAN, 0.0, 0.0],
                forward_xz: [f32::INFINITY, 0.0, 1.0],
                norm_time: 0.0,
            },
            RootMotionTrailPoint {
                world_pos: [1.0, 0.0, 1.0],
                forward_xz: [f32::NAN, 0.0, 0.0],
                norm_time: 1.0,
            },
        ];
        let toxic_cursor = RootMotionTrailPoint {
            world_pos: [0.0, f32::NEG_INFINITY, 0.0],
            forward_xz: [0.0, 0.0, 0.0],
            norm_time: f32::NAN,
        };
        let toxic_warps = [RootMotionWarpGizmoMarker {
            world_pos: [f32::INFINITY, 0.0, 0.0],
            active_at_playhead: true,
        }];

        let mut safe_verts = Vec::new();
        DebugShapes::generate_root_motion_trajectory(
            &mut safe_verts,
            &toxic_points,
            Some(toxic_cursor),
            &toxic_warps,
        );
        assert_eq!(safe_verts.len() % 2, 0);
        assert!(
            safe_verts
                .iter()
                .all(|v| is_finite_vec3(v.position) && is_finite_vec3(v.color))
        );
    }
}
