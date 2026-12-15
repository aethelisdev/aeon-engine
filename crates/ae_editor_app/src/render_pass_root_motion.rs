// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side Edit-mode 3D `RootMotion` trajectory and `MotionWarp` viewport wireframe assembly.
//!
//! Combines script debug lines with sampled continuous [`AnimationClipAsset::root_motion_track`]
//! paths transformed into world space around the primary selected entity, reusing scratch buffers on
//! `EditorGizmos` for zero heap allocations on warm frames.

use ae_animation::{AnimationClipAsset, sample_root_motion_track};
use ae_gizmos::{DebugLineVertex, DebugShapes, RootMotionTrailPoint, RootMotionWarpGizmoMarker};
use ae_transform::glam::{Quat, Vec3};

const TRAJECTORY_SAMPLE_STEPS: usize = 24;

/// Input parameters describing the selected entity's active clip pose for trajectory sampling.
pub(crate) struct RootMotionPreviewParams<'a> {
    /// Active clip asset snapshot (none disables trajectory generation).
    pub clip: Option<&'a AnimationClipAsset>,
    /// Selected entity world-space `[x, y, z]` position in meters.
    pub origin_pos: [f32; 3],
    /// Selected entity world-space `[x, y, z, w]` orientation quaternion.
    pub origin_rot_xyzw: [f32; 4],
    /// Normalized scrubbed cursor phase in `[0.0, 1.0]`.
    pub scrub_norm: f32,
}

/// Samples `params.clip`'s continuous root-motion trajectory and active warp targets relative to
/// `params.origin_pos` / `params.origin_rot_xyzw`, merging them cleanly after `script_lines`
/// inside `out_vertices`.
///
/// Zero heap allocations once `trail_scratch`, `warp_scratch`, and `out_vertices` are warm.
pub(crate) fn populate_dynamic_debug_and_root_motion_lines(
    script_lines: &[DebugLineVertex],
    params: RootMotionPreviewParams<'_>,
    trail_scratch: &mut Vec<RootMotionTrailPoint>,
    warp_scratch: &mut Vec<RootMotionWarpGizmoMarker>,
    out_vertices: &mut Vec<DebugLineVertex>,
) {
    out_vertices.clear();
    out_vertices.extend_from_slice(script_lines);

    let Some(clip_asset) = params.clip else {
        return;
    };
    if clip_asset.root_motion_track.is_none()
        || !clip_asset.duration_secs.is_finite()
        || clip_asset.duration_secs <= 1e-4
    {
        return;
    }

    let base_pos = Vec3::from_array(params.origin_pos);
    let base_rot = Quat::from_xyzw(
        params.origin_rot_xyzw[0],
        params.origin_rot_xyzw[1],
        params.origin_rot_xyzw[2],
        params.origin_rot_xyzw[3],
    );
    let safe_rot = if base_rot.is_finite() && base_rot.length_squared() > 1e-6 {
        base_rot.normalize()
    } else {
        Quat::IDENTITY
    };
    if !base_pos.is_finite() {
        return;
    }

    trail_scratch.clear();
    for step in 0..=TRAJECTORY_SAMPLE_STEPS {
        let norm_t = (step as f32) / (TRAJECTORY_SAMPLE_STEPS as f32);
        trail_scratch.push(sample_world_trail_point(
            clip_asset, base_pos, safe_rot, norm_t,
        ));
    }

    let clamped_scrub = if params.scrub_norm.is_finite() {
        params.scrub_norm.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let cursor_pt = sample_world_trail_point(clip_asset, base_pos, safe_rot, clamped_scrub);

    warp_scratch.clear();
    for warp in &clip_asset.warp_windows {
        let mid_norm = ((warp.start_norm + warp.end_norm) * 0.5).clamp(0.0, 1.0);
        let warp_pt = sample_world_trail_point(clip_asset, base_pos, safe_rot, mid_norm);
        warp_scratch.push(RootMotionWarpGizmoMarker {
            world_pos: warp_pt.world_pos,
            active_at_playhead: clamped_scrub >= warp.start_norm && clamped_scrub <= warp.end_norm,
        });
    }

    DebugShapes::generate_root_motion_trajectory(
        out_vertices,
        trail_scratch,
        Some(cursor_pt),
        warp_scratch,
    );
}

#[inline]
fn sample_world_trail_point(
    clip: &AnimationClipAsset,
    base_pos: Vec3,
    base_rot: Quat,
    norm_t: f32,
) -> RootMotionTrailPoint {
    let time_secs = norm_t.clamp(0.0, 1.0) * clip.duration_secs.max(1e-4);
    let (local_pos, local_rot) = sample_root_motion_track(clip, time_secs);
    let world_pos = base_pos + base_rot * local_pos;
    let fwd = (base_rot * local_rot) * Vec3::Z;
    let horiz = Vec3::new(fwd.x, 0.0, fwd.z);
    let forward_xz = if horiz.length_squared() > 1e-6 {
        horiz.normalize()
    } else {
        Vec3::Z
    };
    RootMotionTrailPoint {
        world_pos: world_pos.to_array(),
        forward_xz: forward_xz.to_array(),
        norm_time: norm_t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_animation::{Keyframe, RootMotionTrack, RotationTrack, VectorTrack};
    use ae_animator::{StableClipId, WarpWindowAsset};

    #[test]
    fn test_populate_root_motion_trajectory_world_space_and_warp_crosshairs() {
        let clip = AnimationClipAsset {
            guid: StableClipId(77),
            name: "Dash".to_string(),
            duration_secs: 2.0,
            root_motion_track: Some(RootMotionTrack {
                translation: VectorTrack {
                    keyframes: vec![
                        Keyframe {
                            time: 0.0,
                            value: Vec3::ZERO,
                        },
                        Keyframe {
                            time: 2.0,
                            value: Vec3::new(0.0, 0.0, 4.0),
                        },
                    ],
                    interpolation: ae_animation::Interpolation::Linear,
                },
                rotation: RotationTrack::default(),
            }),
            warp_windows: vec![WarpWindowAsset {
                target_name: "Strike".to_string(),
                start_norm: 0.25,
                end_norm: 0.75,
                warp_translation: true,
                warp_rotation: true,
            }],
            ..Default::default()
        };

        let mut trail = Vec::new();
        let mut warps = Vec::new();
        let mut verts = Vec::new();
        // Rotate entity 90 degrees yaw (+X world forward) at world position (10, 0, 5)
        let rot_y90 = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        populate_dynamic_debug_and_root_motion_lines(
            &[],
            RootMotionPreviewParams {
                clip: Some(&clip),
                origin_pos: [10.0, 0.0, 5.0],
                origin_rot_xyzw: rot_y90.to_array(),
                scrub_norm: 0.5,
            },
            &mut trail,
            &mut warps,
            &mut verts,
        );

        assert_eq!(trail.len(), TRAJECTORY_SAMPLE_STEPS + 1);
        assert!((trail.last().unwrap().world_pos[0] - 14.0).abs() < 1e-3);
        assert_eq!(warps.len(), 1);
        assert!(warps[0].active_at_playhead);
        assert!(!verts.is_empty());
        assert_eq!(verts.len() % 2, 0);

        // Negative fault check: NaN scrub + non-finite origin must produce zero vertices cleanly
        populate_dynamic_debug_and_root_motion_lines(
            &[],
            RootMotionPreviewParams {
                clip: Some(&clip),
                origin_pos: [f32::NAN, 0.0, 0.0],
                origin_rot_xyzw: [0.0, 0.0, 0.0, 1.0],
                scrub_norm: f32::NAN,
            },
            &mut trail,
            &mut warps,
            &mut verts,
        );
        assert!(verts.is_empty());
    }
}
