// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Planar Skeletal Hierarchy, Inverse Bind Matrices & Reusable Pose Buffer
//!
//! Represents topological 2D bones (`parent < index`), evaluates forward kinematics cleanly in
//! linear topological order with zero heap allocations, and maintains inverse-bind 2D affine
//! matrices for real-time sprite mesh skinning.

use serde::{Deserialize, Serialize};

/// Compact row-independent 2D planar affine transform `[xx, xy, yx, yy, tx, ty]`:
/// `out_x = xx * x + xy * y + tx`, `out_y = yx * x + yy * y + ty`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Affine2D {
    /// Linear 2x2 column components `(xx, xy, yx, yy)` + translation `(tx, ty)`.
    pub m: [f32; 6],
}

impl Default for Affine2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Affine2D {
    /// Identity 2D affine matrix (`scale = (1, 1), angle = 0, translation = (0, 0)`).
    pub const IDENTITY: Self = Self {
        m: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };

    /// Constructs an affine matrix directly from 2D translation, CCW rotation (rad), and scale.
    #[must_use]
    #[inline]
    pub fn from_trs(pos: [f32; 2], angle_rad: f32, scale: [f32; 2]) -> Self {
        let tx = sanitize_f32(pos[0], 0.0);
        let ty = sanitize_f32(pos[1], 0.0);
        let ang = sanitize_f32(angle_rad, 0.0);
        let sx = sanitize_f32(scale[0], 1.0);
        let sy = sanitize_f32(scale[1], 1.0);
        let (s, c) = ang.sin_cos();
        Self {
            m: [c * sx, -s * sy, s * sx, c * sy, tx, ty],
        }
    }

    /// Multiplies `self * rhs` cleanly.
    #[must_use]
    #[inline]
    pub fn concat(self, rhs: Self) -> Self {
        let a = self.m;
        let b = rhs.m;
        Self {
            m: [
                a[0] * b[0] + a[1] * b[2],
                a[0] * b[1] + a[1] * b[3],
                a[2] * b[0] + a[3] * b[2],
                a[2] * b[1] + a[3] * b[3],
                a[0] * b[4] + a[1] * b[5] + a[4],
                a[2] * b[4] + a[3] * b[5] + a[5],
            ],
        }
    }

    /// Computes the exact planar affine inverse, returning [`Self::IDENTITY`] if degenerate.
    #[must_use]
    pub fn inverse(self) -> Self {
        let [xx, xy, yx, yy, tx, ty] = self.m;
        let det = xx * yy - xy * yx;
        if !det.is_finite() || det.abs() <= 1e-8 {
            return Self::IDENTITY;
        }
        let inv_det = 1.0 / det;
        let ix0 = yy * inv_det;
        let ixy = -xy * inv_det;
        let iyx = -yx * inv_det;
        let iyy = xx * inv_det;
        Self {
            m: [
                ix0,
                ixy,
                iyx,
                iyy,
                -(ix0 * tx + ixy * ty),
                -(iyx * tx + iyy * ty),
            ],
        }
    }

    /// Transforms a 2D point `[x, y]`.
    #[must_use]
    #[inline]
    pub fn transform_point(self, p: [f32; 2]) -> [f32; 2] {
        [
            self.m[0] * p[0] + self.m[1] * p[1] + self.m[4],
            self.m[2] * p[0] + self.m[3] * p[1] + self.m[5],
        ]
    }
}

impl std::ops::Mul for Affine2D {
    type Output = Self;

    #[inline]
    fn mul(self, rhs: Self) -> Self {
        self.concat(rhs)
    }
}

/// Authorable 2D bone definition stored inside a [`Skeleton2D`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bone2D {
    /// Editor and rigging bone name.
    pub name: String,
    /// Strict topological parent index (`parent < self_idx`) or `None` for root bones.
    pub parent: Option<usize>,
    /// Local rest offset relative to parent in local sprite units.
    pub rest_pos: [f32; 2],
    /// Local rest angle in radians (counter-clockwise).
    pub rest_angle_rad: f32,
    /// Local rest scale multiplier.
    pub rest_scale: [f32; 2],
    /// Visual/IK segment length along the bone's local `+X` axis.
    pub length: f32,
}

impl Default for Bone2D {
    fn default() -> Self {
        Self {
            name: String::new(),
            parent: None,
            rest_pos: [0.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 0.25,
        }
    }
}

/// Local 2D bone TRS pose evaluated per frame.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bone2DPose {
    /// Local `[x, y]` offset relative to parent.
    pub pos: [f32; 2],
    /// Local counter-clockwise angle in radians.
    pub angle_rad: f32,
    /// Local `[sx, sy]` scale factors.
    pub scale: [f32; 2],
}

impl Default for Bone2DPose {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Bone2DPose {
    /// Neutral local pose (`pos = [0, 0], angle = 0, scale = [1, 1]`).
    pub const IDENTITY: Self = Self {
        pos: [0.0, 0.0],
        angle_rad: 0.0,
        scale: [1.0, 1.0],
    };
}

/// World/model-space evaluated 2D bone transform decomposed alongside its affine matrix.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Default)]
pub struct Bone2DWorld {
    /// Evaluated origin `[x, y]` in skeleton model space.
    pub pos: [f32; 2],
    /// Accumulated planar rotation angle in radians.
    pub angle_rad: f32,
    /// Planar model-space affine transform matrix.
    pub matrix: Affine2D,
}

/// Topological 2D bone hierarchy with cached rest transforms and inverse bind matrices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skeleton2D {
    bones: Vec<Bone2D>,
    inv_bind: Vec<Affine2D>,
    rest_world: Vec<Bone2DWorld>,
}

impl Skeleton2D {
    /// Constructs a validated [`Skeleton2D`], clamping invalid parent links (`>= idx`) cleanly
    /// and precomputing world rest poses alongside inverse bind matrices.
    #[must_use]
    pub fn new(mut bones: Vec<Bone2D>) -> Self {
        let count = bones.len();
        let mut world_mats = vec![Affine2D::IDENTITY; count];
        let mut rest_world = vec![Bone2DWorld::default(); count];
        let mut inv_bind = vec![Affine2D::IDENTITY; count];

        for (i, bone) in bones.iter_mut().enumerate() {
            if let Some(p) = bone.parent
                && p >= i
            {
                bone.parent = None;
            }
            bone.rest_pos = [
                sanitize_f32(bone.rest_pos[0], 0.0),
                sanitize_f32(bone.rest_pos[1], 0.0),
            ];
            bone.rest_angle_rad = sanitize_f32(bone.rest_angle_rad, 0.0);
            bone.rest_scale = [
                sanitize_f32(bone.rest_scale[0], 1.0),
                sanitize_f32(bone.rest_scale[1], 1.0),
            ];
            bone.length = sanitize_f32(bone.length, 0.0).max(0.0);

            let local = Affine2D::from_trs(bone.rest_pos, bone.rest_angle_rad, bone.rest_scale);
            let (world_mat, world_angle) = if let Some(p) = bone.parent {
                (
                    world_mats[p].concat(local),
                    rest_world[p].angle_rad + bone.rest_angle_rad,
                )
            } else {
                (local, bone.rest_angle_rad)
            };
            world_mats[i] = world_mat;
            rest_world[i] = Bone2DWorld {
                pos: [world_mat.m[4], world_mat.m[5]],
                angle_rad: world_angle,
                matrix: world_mat,
            };
            inv_bind[i] = world_mat.inverse();
        }

        Self {
            bones,
            inv_bind,
            rest_world,
        }
    }

    /// Returns total bone count in topological order.
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.bones.len()
    }

    /// Returns `true` when this skeleton contains zero bones.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.bones.is_empty()
    }

    /// Returns slice of authored [`Bone2D`] descriptors.
    #[must_use]
    #[inline]
    pub fn bones(&self) -> &[Bone2D] {
        &self.bones
    }

    /// Returns precomputed model-space rest transforms.
    #[must_use]
    #[inline]
    pub fn rest_world(&self) -> &[Bone2DWorld] {
        &self.rest_world
    }

    /// Evaluates forward kinematics for `buffer.local` -> `buffer.world` and computes final LBS
    /// `buffer.skin_matrices` (`world * inv_bind`) with zero heap allocation once `buffer` is sized.
    pub fn evaluate_world_into(&self, buffer: &mut PoseBuffer2D) {
        buffer.ensure_bone_count(self.bones.len(), &self.bones);
        for (i, bone) in self.bones.iter().enumerate() {
            let lp = buffer.local[i];
            let local_m = Affine2D::from_trs(lp.pos, lp.angle_rad, lp.scale);
            let (world_m, world_ang) = if let Some(p) = bone.parent {
                (
                    buffer.world[p].matrix.concat(local_m),
                    buffer.world[p].angle_rad + lp.angle_rad,
                )
            } else {
                (local_m, lp.angle_rad)
            };
            buffer.world[i] = Bone2DWorld {
                pos: [world_m.m[4], world_m.m[5]],
                angle_rad: world_ang,
                matrix: world_m,
            };
            buffer.skin_matrices[i] = world_m.concat(self.inv_bind[i]);
        }
    }

    /// Recomputes forward kinematics starting from a modified `buffer.world` pose range (used by 2D IK
    /// after updating world angles/positions cleanly) and updates `buffer.skin_matrices`.
    pub fn refresh_skin_matrices_from_world(&self, buffer: &mut PoseBuffer2D) {
        let count = self.bones.len().min(buffer.world.len());
        buffer.skin_matrices.resize(count, Affine2D::IDENTITY);
        for i in 0..count {
            buffer.skin_matrices[i] = buffer.world[i].matrix.concat(self.inv_bind[i]);
        }
    }
}

/// Persistent reusable 2D bone pose buffer avoiding per-frame allocations across animation ticks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PoseBuffer2D {
    /// Local-space bone TRS poses evaluated by [`super::SkeletalEvaluator2D`].
    pub local: Vec<Bone2DPose>,
    /// Model-space forward-kinematic transforms updated by [`Skeleton2D::evaluate_world_into`].
    pub world: Vec<Bone2DWorld>,
    /// Final 2D affine skinning palette (`world * inv_bind`) consumed by mesh skinning.
    pub skin_matrices: Vec<Affine2D>,
}

impl PoseBuffer2D {
    /// Constructs a pose buffer initialized directly to `skeleton`'s rest pose.
    #[must_use]
    pub fn from_skeleton(skeleton: &Skeleton2D) -> Self {
        let mut buf = Self::default();
        buf.reset_to_rest(skeleton);
        buf
    }

    /// Allocates capacities matching `bones.len()` if needed without shrinking warm allocations.
    pub fn ensure_bone_count(&mut self, count: usize, bones: &[Bone2D]) {
        if self.local.len() != count {
            self.local.resize(count, Bone2DPose::IDENTITY);
            for (i, b) in bones.iter().take(count).enumerate() {
                self.local[i] = Bone2DPose {
                    pos: b.rest_pos,
                    angle_rad: b.rest_angle_rad,
                    scale: b.rest_scale,
                };
            }
        }
        if self.world.len() != count {
            self.world.resize(count, Bone2DWorld::default());
        }
        if self.skin_matrices.len() != count {
            self.skin_matrices.resize(count, Affine2D::IDENTITY);
        }
    }

    /// Resets `local`, `world`, and `skin_matrices` cleanly back to `skeleton` rest pose in-place.
    pub fn reset_to_rest(&mut self, skeleton: &Skeleton2D) {
        let count = skeleton.len();
        self.local.clear();
        self.local.reserve(count);
        for b in skeleton.bones() {
            self.local.push(Bone2DPose {
                pos: b.rest_pos,
                angle_rad: b.rest_angle_rad,
                scale: b.rest_scale,
            });
        }
        self.world.clear();
        self.world.extend_from_slice(skeleton.rest_world());
        self.skin_matrices.resize(count, Affine2D::IDENTITY);
        self.skin_matrices.fill(Affine2D::IDENTITY);
    }
}

#[inline]
pub(crate) fn sanitize_f32(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}

/// Shortest-path planar angular interpolation in radians (`angle_a` -> `angle_b` by `t`).
#[must_use]
#[inline]
pub fn lerp_angle_rad(a: f32, b: f32, t: f32) -> f32 {
    let a = sanitize_f32(a, 0.0);
    let b = sanitize_f32(b, 0.0);
    let u = sanitize_f32(t, 0.0).clamp(0.0, 1.0);
    let diff =
        (b - a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    a + diff * u
}

/// Wraps an arbitrary radian angle cleanly into `[-PI, PI]`.
#[must_use]
#[inline]
pub fn normalize_angle_rad(a: f32) -> f32 {
    let safe = sanitize_f32(a, 0.0);
    (safe + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}
