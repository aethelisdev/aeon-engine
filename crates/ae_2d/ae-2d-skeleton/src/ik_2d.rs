// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Inverse Kinematics: Analytic Two-Bone 2D & Constrained Cyclic FABRIK 2D
//!
//! Solves planar 2D limb chains deterministically without dynamic per-tick allocations inside
//! [`PoseBuffer2D`], supporting bend-direction polarity (`bend_sign`), soft reach clamping,
//! and per-joint angular limits.

use crate::skeleton::{
    Affine2D, Bone2DWorld, PoseBuffer2D, Skeleton2D, lerp_angle_rad, normalize_angle_rad,
    sanitize_f32,
};
use serde::{Deserialize, Serialize};

/// Analytic planar Law-of-Cosines Two-Bone 2D IK descriptor targeting a `(root, mid, end)` limb.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TwoBoneIk2D {
    /// Topological index of the hip/shoulder bone.
    pub root_bone: usize,
    /// Topological index of the knee/elbow hinge bone (child of `root_bone`).
    pub mid_bone: usize,
    /// Topological index of the foot/hand tip bone (child of `mid_bone`).
    pub end_bone: usize,
    /// Target model-space `[x, y]` coordinate for `end_bone`'s origin.
    pub target_pos: [f32; 2],
    /// Bend direction polarity (`>= 0.0` counter-clockwise bend, `< 0.0` clockwise bend).
    pub bend_sign: f32,
    /// Blend strength in `[0.0, 1.0]`.
    pub weight: f32,
    /// Maximum reach extension ratio in `[0.5, 0.9999]` avoiding hyper-extended popping.
    pub max_extension_ratio: f32,
}

impl TwoBoneIk2D {
    /// Solves the 2D analytic two-bone IK chain directly on `pose` and refreshes skinning matrices.
    ///
    /// Gracefully no-ops when indices are invalid, `weight <= 0`, limb lengths are degenerate,
    /// or `target_pos` is non-finite (`NaN`/`±inf`).
    pub fn solve(&self, skeleton: &Skeleton2D, pose: &mut PoseBuffer2D) {
        let w = sanitize_f32(self.weight, 0.0).clamp(0.0, 1.0);
        if w <= 1e-5 || !self.target_pos[0].is_finite() || !self.target_pos[1].is_finite() {
            return;
        }
        let n = skeleton.len().min(pose.world.len());
        if self.root_bone >= n || self.mid_bone >= n || self.end_bone >= n {
            return;
        }

        let root_pos = pose.world[self.root_bone].pos;
        let mid_pos = pose.world[self.mid_bone].pos;
        let end_pos = pose.world[self.end_bone].pos;

        let len_a = dist2(root_pos, mid_pos);
        let len_b = dist2(mid_pos, end_pos);
        if len_a <= 1e-5 || len_b <= 1e-5 {
            return;
        }

        let to_target = [
            self.target_pos[0] - root_pos[0],
            self.target_pos[1] - root_pos[1],
        ];
        let raw_dist = (to_target[0] * to_target[0] + to_target[1] * to_target[1]).sqrt();
        if raw_dist <= 1e-6 {
            return;
        }

        let min_reach = (len_a - len_b).abs().max(1e-4);
        let max_ratio = sanitize_f32(self.max_extension_ratio, 0.999).clamp(0.5, 0.9999);
        let max_reach = ((len_a + len_b) * max_ratio).max(min_reach);
        let clamped_dist = raw_dist.clamp(min_reach, max_reach);

        let base_dir_ang = to_target[1].atan2(to_target[0]);
        let cos_root_offset = ((len_a * len_a + clamped_dist * clamped_dist - len_b * len_b)
            / (2.0 * len_a * clamped_dist))
            .clamp(-1.0, 1.0);
        let sin_sign = if self.bend_sign >= 0.0 { 1.0 } else { -1.0 };
        let offset_ang = cos_root_offset.acos() * sin_sign;

        let solved_root_ang = normalize_angle_rad(base_dir_ang - offset_ang);
        let (sr, cr) = solved_root_ang.sin_cos();
        let solved_mid_pos = [root_pos[0] + cr * len_a, root_pos[1] + sr * len_a];

        let dir_to_target = [
            root_pos[0] + (to_target[0] / raw_dist) * clamped_dist,
            root_pos[1] + (to_target[1] / raw_dist) * clamped_dist,
        ];
        let solved_mid_ang =
            (dir_to_target[1] - solved_mid_pos[1]).atan2(dir_to_target[0] - solved_mid_pos[0]);

        let final_root_ang =
            lerp_angle_rad(pose.world[self.root_bone].angle_rad, solved_root_ang, w);
        let (fr_s, fr_c) = final_root_ang.sin_cos();
        let final_mid_pos = [root_pos[0] + fr_c * len_a, root_pos[1] + fr_s * len_a];
        let final_mid_ang = lerp_angle_rad(pose.world[self.mid_bone].angle_rad, solved_mid_ang, w);
        let (fm_s, fm_c) = final_mid_ang.sin_cos();
        let final_end_pos = [
            final_mid_pos[0] + fm_c * len_b,
            final_mid_pos[1] + fm_s * len_b,
        ];

        pose.world[self.root_bone] = Bone2DWorld {
            pos: root_pos,
            angle_rad: final_root_ang,
            matrix: Affine2D::from_trs(root_pos, final_root_ang, [1.0, 1.0]),
        };
        pose.world[self.mid_bone] = Bone2DWorld {
            pos: final_mid_pos,
            angle_rad: final_mid_ang,
            matrix: Affine2D::from_trs(final_mid_pos, final_mid_ang, [1.0, 1.0]),
        };
        let end_ang = pose.world[self.end_bone].angle_rad;
        pose.world[self.end_bone] = Bone2DWorld {
            pos: final_end_pos,
            angle_rad: end_ang,
            matrix: Affine2D::from_trs(final_end_pos, end_ang, [1.0, 1.0]),
        };

        skeleton.refresh_skin_matrices_from_world(pose);
    }
}

/// Optional relative angle cone bounds `[min_rad, max_rad]` for a joint inside [`FabrikChain2D`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FabrikJointConstraint2D {
    /// Minimum signed relative bend angle in radians relative to parent segment.
    pub min_rel_rad: f32,
    /// Maximum signed relative bend angle in radians relative to parent segment.
    pub max_rel_rad: f32,
}

impl Default for FabrikJointConstraint2D {
    fn default() -> Self {
        Self {
            min_rel_rad: -std::f32::consts::PI,
            max_rel_rad: std::f32::consts::PI,
        }
    }
}

/// Reusable scratch buffer eliminating per-frame heap allocations across 2D FABRIK IK solves.
#[derive(Debug, Clone, Default)]
pub struct IkScratch2D {
    positions: Vec<[f32; 2]>,
    lengths: Vec<f32>,
}

/// Iterative multi-bone planar FABRIK 2D IK chain with optional per-joint angle constraints.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FabrikChain2D {
    /// Ordered bone chain from root (`[0]`) to tip effector (`[N - 1]`).
    pub bones: Vec<usize>,
    /// Optional per-segment angular constraints aligned with `bones`.
    pub constraints: Vec<Option<FabrikJointConstraint2D>>,
    /// World/model-space desired position of the tip bone.
    pub target_pos: [f32; 2],
    /// Convergence stop tolerance in scene units.
    pub tolerance: f32,
    /// Maximum forward/backward passes per solve.
    pub max_iterations: u32,
    /// Blend strength in `[0.0, 1.0]`.
    pub weight: f32,
}

impl FabrikChain2D {
    /// Solves the 2D FABRIK chain into `pose` using `scratch`, preserving root origin.
    pub fn solve(&self, skeleton: &Skeleton2D, pose: &mut PoseBuffer2D, scratch: &mut IkScratch2D) {
        let w = sanitize_f32(self.weight, 0.0).clamp(0.0, 1.0);
        if w <= 1e-5
            || self.bones.len() < 2
            || !self.target_pos[0].is_finite()
            || !self.target_pos[1].is_finite()
        {
            return;
        }
        let max_bone = skeleton.len().min(pose.world.len());
        if self.bones.iter().any(|&b| b >= max_bone) {
            return;
        }

        scratch.positions.clear();
        scratch.lengths.clear();
        for &b in &self.bones {
            scratch.positions.push(pose.world[b].pos);
        }
        let count = scratch.positions.len();
        let mut total_len = 0.0_f32;
        for i in 0..(count - 1) {
            let l = dist2(scratch.positions[i], scratch.positions[i + 1]).max(1e-5);
            scratch.lengths.push(l);
            total_len += l;
        }
        let root_anchor = scratch.positions[0];
        let to_target_dist = dist2(root_anchor, self.target_pos);
        let tol = sanitize_f32(self.tolerance, 1e-3).max(1e-5);
        let iters = self.max_iterations.clamp(1, 32);

        if to_target_dist >= total_len {
            let dir = unit_dir(root_anchor, self.target_pos);
            for i in 0..(count - 1) {
                scratch.positions[i + 1] = [
                    scratch.positions[i][0] + dir[0] * scratch.lengths[i],
                    scratch.positions[i][1] + dir[1] * scratch.lengths[i],
                ];
            }
        } else {
            for _ in 0..iters {
                if dist2(scratch.positions[count - 1], self.target_pos) <= tol {
                    break;
                }
                // Backward pass: tip -> root
                scratch.positions[count - 1] = self.target_pos;
                for i in (0..(count - 1)).rev() {
                    let d = unit_dir(scratch.positions[i + 1], scratch.positions[i]);
                    scratch.positions[i] = [
                        scratch.positions[i + 1][0] + d[0] * scratch.lengths[i],
                        scratch.positions[i + 1][1] + d[1] * scratch.lengths[i],
                    ];
                }
                // Forward pass: root -> tip with relative angular cone limits
                scratch.positions[0] = root_anchor;
                let mut parent_ang = skeleton.bones()[self.bones[0]]
                    .parent
                    .map_or(pose.world[self.bones[0]].angle_rad, |p| {
                        pose.world[p].angle_rad
                    });
                for i in 0..(count - 1) {
                    let d = unit_dir(scratch.positions[i], scratch.positions[i + 1]);
                    let mut seg_ang = d[1].atan2(d[0]);
                    if let Some(Some(limit)) = self.constraints.get(i) {
                        let lo = sanitize_f32(limit.min_rel_rad, -std::f32::consts::PI);
                        let hi = sanitize_f32(limit.max_rel_rad, std::f32::consts::PI).max(lo);
                        let rel = normalize_angle_rad(seg_ang - parent_ang).clamp(lo, hi);
                        seg_ang = normalize_angle_rad(parent_ang + rel);
                    }
                    let (sa, ca) = seg_ang.sin_cos();
                    scratch.positions[i + 1] = [
                        scratch.positions[i][0] + ca * scratch.lengths[i],
                        scratch.positions[i][1] + sa * scratch.lengths[i],
                    ];
                    parent_ang = seg_ang;
                }
            }
        }

        // Write blended angles and world positions cleanly into pose
        let mut cur_pos = pose.world[self.bones[0]].pos;
        for i in 0..(count - 1) {
            let b_idx = self.bones[i];
            let seg_vec = [
                scratch.positions[i + 1][0] - scratch.positions[i][0],
                scratch.positions[i + 1][1] - scratch.positions[i][1],
            ];
            let solved_ang = seg_vec[1].atan2(seg_vec[0]);
            let blended_ang = lerp_angle_rad(pose.world[b_idx].angle_rad, solved_ang, w);
            pose.world[b_idx] = Bone2DWorld {
                pos: cur_pos,
                angle_rad: blended_ang,
                matrix: Affine2D::from_trs(cur_pos, blended_ang, [1.0, 1.0]),
            };
            let (s, c) = blended_ang.sin_cos();
            cur_pos = [
                cur_pos[0] + c * scratch.lengths[i],
                cur_pos[1] + s * scratch.lengths[i],
            ];
        }
        let tip_idx = self.bones[count - 1];
        let tip_ang = pose.world[tip_idx].angle_rad;
        pose.world[tip_idx] = Bone2DWorld {
            pos: cur_pos,
            angle_rad: tip_ang,
            matrix: Affine2D::from_trs(cur_pos, tip_ang, [1.0, 1.0]),
        };

        skeleton.refresh_skin_matrices_from_world(pose);
    }
}

#[inline]
fn dist2(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = b[0] - a[0];
    let dy = b[1] - a[1];
    (dx * dx + dy * dy).sqrt()
}

#[inline]
fn unit_dir(from: [f32; 2], to: [f32; 2]) -> [f32; 2] {
    let dx = to[0] - from[0];
    let dy = to[1] - from[1];
    let len = (dx * dx + dy * dy).sqrt();
    if len <= 1e-8 || !len.is_finite() {
        [1.0, 0.0]
    } else {
        [dx / len, dy / len]
    }
}
