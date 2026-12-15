// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 5th-degree quintic polynomial pose inertialization and deterministic [`PoseRuntimeSnapshot`]
//! persistence decoupled cleanly from `ae_animator::AnimatorSnapshot`.

use crate::clip::safe_normalize_quat;
use crate::pose::{BlendProfile, POSE_WEIGHT_EPSILON, PoseBuffer, SnapshotPose};
use ae_animator::{ClipSlotId, InertializationRequest};
use glam::{Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Current schema version for [`PoseRuntimeSnapshot`] binary payloads.
pub const POSE_RUNTIME_SNAPSHOT_VERSION: u32 = 1;

const SNAPSHOT_MAGIC: [u8; 4] = *b"AEPR";
const MIN_DURATION: f32 = 1e-4;
const MAX_LINEAR_VEL: f32 = 200.0;
const MAX_ANGULAR_VEL: f32 = 64.0;

/// Errors returned when serializing or validating a [`PoseRuntimeSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PoseSnapshotError {
    /// Byte slice shorter than the mandatory 12-byte magic/version/checksum header.
    TruncatedHeader,
    /// Four-byte magic tag does not match `AEPR`.
    InvalidMagic,
    /// Snapshot `format_version` is newer than [`POSE_RUNTIME_SNAPSHOT_VERSION`].
    UnsupportedVersion {
        /// Version encoded inside the payload header.
        found: u32,
        /// Maximum schema version supported by this binary.
        max_supported: u32,
    },
    /// CRC32 payload integrity check failed.
    ChecksumMismatch {
        /// Checksum read from the payload header.
        expected: u32,
        /// Recomputed CRC32 over payload bytes.
        actual: u32,
    },
    /// Underlying `postcard` codec rejected malformed payload structure.
    CodecFailure(String),
}

impl fmt::Display for PoseSnapshotError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedHeader => write!(f, "PoseRuntimeSnapshot header is truncated"),
            Self::InvalidMagic => write!(f, "PoseRuntimeSnapshot magic header mismatch"),
            Self::UnsupportedVersion {
                found,
                max_supported,
            } => write!(
                f,
                "PoseRuntimeSnapshot format_version {found} exceeds supported {max_supported}"
            ),
            Self::ChecksumMismatch { expected, actual } => write!(
                f,
                "PoseRuntimeSnapshot CRC32 mismatch (expected {expected:#010x}, got {actual:#010x})"
            ),
            Self::CodecFailure(msg) => write!(f, "PoseRuntimeSnapshot codec error: {msg}"),
        }
    }
}

impl std::error::Error for PoseSnapshotError {}

/// Evaluates the $C^1$-continuous 5th-degree quintic decay polynomial vanishing smoothly at `duration`:
///
/// $$q(u) = x_0 (1 - 10 u^3 + 15 u^4 - 6 u^5) + (v_0 T)(u - 6 u^3 + 8 u^4 - 3 u^5), \quad u = \frac{t}{T}$$
///
/// Satisfies $q(0) = x_0$, $q'(0) = v_0$, $q''(0) = 0$, and $q(T) = q'(T) = q''(T) = 0$.
#[inline]
#[must_use]
pub fn eval_quintic_decay(x0: f32, v0: f32, elapsed: f32, duration: f32) -> f32 {
    if !x0.is_finite() || !duration.is_finite() || duration <= MIN_DURATION {
        return 0.0;
    }
    if !elapsed.is_finite() || elapsed <= 0.0 {
        return x0;
    }
    if elapsed >= duration {
        return 0.0;
    }
    let safe_v0 = if v0.is_finite() { v0 } else { 0.0 };
    let u = (elapsed / duration).clamp(0.0, 1.0);
    let u2 = u * u;
    let u3 = u2 * u;
    let u4 = u3 * u;
    let u5 = u4 * u;
    let h_x = 1.0 - 10.0 * u3 + 15.0 * u4 - 6.0 * u5;
    let h_v = u - 6.0 * u3 + 8.0 * u4 - 3.0 * u5;
    x0 * h_x + (safe_v0 * duration) * h_v
}

/// Evaluates quintic decay across a 3D vector offset component-wise.
#[inline]
#[must_use]
pub fn eval_quintic_vec3(x0: Vec3, v0: Vec3, elapsed: f32, duration: f32) -> Vec3 {
    Vec3::new(
        eval_quintic_decay(x0.x, v0.x, elapsed, duration),
        eval_quintic_decay(x0.y, v0.y, elapsed, duration),
        eval_quintic_decay(x0.z, v0.z, elapsed, duration),
    )
}

/// Per-joint active inertialization offset parameters captured at transition cut time.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JointInertialState {
    /// Initial translation difference `src.translation - dst.translation` (`m`).
    pub trans_offset: Vec3,
    /// Initial linear offset velocity (`m/s`).
    pub trans_vel: Vec3,
    /// Unit shortest-arc axis from `dst.rotation` to `src.rotation`.
    pub rot_axis: Vec3,
    /// Initial shortest-arc angle in radians (`>= 0.0`).
    pub rot_angle: f32,
    /// Signed initial angular speed projected onto `rot_axis` (`rad/s`).
    pub rot_angular_vel: f32,
    /// Initial scale ratio delta `src.scale - dst.scale`.
    pub scale_offset: Vec3,
    /// Initial scale offset rate (`1/s`).
    pub scale_vel: Vec3,
    /// Per-joint decay duration in seconds (scaled by active [`BlendProfile`]).
    pub duration: f32,
}

impl Default for JointInertialState {
    fn default() -> Self {
        Self {
            trans_offset: Vec3::ZERO,
            trans_vel: Vec3::ZERO,
            rot_axis: Vec3::Y,
            rot_angle: 0.0,
            rot_angular_vel: 0.0,
            scale_offset: Vec3::ZERO,
            scale_vel: Vec3::ZERO,
            duration: 0.0,
        }
    }
}

/// Per-morph-channel active inertialization offset parameters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct MorphInertialState {
    /// Initial weight difference `src - dst`.
    pub offset: f32,
    /// Initial weight velocity (`1/s`).
    pub velocity: f32,
    /// Decay duration in seconds.
    pub duration: f32,
}

/// Stateful per-entity 5th-degree polynomial inertialization solver supporting staggered per-joint
/// [`BlendProfile`] timings, chained mid-transition cuts, and deterministic snapshot capture.
///
/// Notice `previous_pose` holds the pre-cut final animated pose (and velocity history) without
/// depending on crossfade dual-pose evaluation streams.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InertializationSolver {
    /// Whether an inertial decay curve is currently active across any joint or morph target.
    pub active: bool,
    /// Elapsed time since the latest inertialized transition triggered (`s`).
    pub elapsed: f32,
    /// Maximum active duration across all joints and morph channels (`s`).
    pub max_duration: f32,
    /// Active per-joint polynomial offsets & velocities.
    pub joints: Vec<JointInertialState>,
    /// Active per-morph-channel polynomial offsets & velocities.
    pub morphs: Vec<MorphInertialState>,
    /// Last evaluated final pose + finite-difference velocities captured after inertialization.
    pub last_snapshot: SnapshotPose,
    /// Pose from the step prior to `last_snapshot` used to seed continuous velocities on cut.
    pub has_history: bool,
}

impl InertializationSolver {
    /// Allocates an empty inertialization solver warmed up on first pose evaluation.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets active offsets and frame history cleanly (e.g., on entity spawn or mode reset).
    pub fn clear(&mut self) {
        self.active = false;
        self.elapsed = 0.0;
        self.max_duration = 0.0;
        self.joints.clear();
        self.morphs.clear();
        self.has_history = false;
    }

    /// Captures cut-frame `(src - dst)` pose offsets and velocities from the previous frame's
    /// final pose when an [`InertializationRequest`] fires.
    pub fn trigger_transition(
        &mut self,
        request: InertializationRequest,
        target_pose: &PoseBuffer,
        profile: Option<&BlendProfile>,
    ) {
        if !self.has_history || !request.duration.is_finite() || request.duration <= MIN_DURATION {
            return;
        }

        let j_count = target_pose.joints.len();
        let m_count = target_pose.morph_weights.len();
        self.joints.resize(j_count, JointInertialState::default());
        self.morphs.resize(m_count, MorphInertialState::default());

        let mut max_dur = 0.0f32;
        for idx in 0..j_count {
            let src = self
                .last_snapshot
                .pose
                .joints
                .get(idx)
                .copied()
                .unwrap_or(target_pose.joints[idx]);
            let dst = target_pose.joints[idx];
            let dur = profile
                .map_or(request.duration, |p| {
                    p.effective_duration(idx, request.duration)
                })
                .max(0.0);
            max_dur = max_dur.max(dur);

            let lin_v = self
                .last_snapshot
                .linear_velocities
                .get(idx)
                .copied()
                .unwrap_or(Vec3::ZERO)
                .clamp_length_max(MAX_LINEAR_VEL);
            let ang_v = self
                .last_snapshot
                .angular_velocities
                .get(idx)
                .copied()
                .unwrap_or(Vec3::ZERO)
                .clamp_length_max(MAX_ANGULAR_VEL);
            let sc_v = self
                .last_snapshot
                .scale_velocities
                .get(idx)
                .copied()
                .unwrap_or(Vec3::ZERO)
                .clamp_length_max(MAX_LINEAR_VEL);

            let q_src = safe_normalize_quat(src.rotation);
            let q_dst = safe_normalize_quat(dst.rotation);
            let mut q_off = q_src * q_dst.conjugate();
            if q_off.w < 0.0 {
                q_off = -q_off;
            }
            let (raw_axis, raw_angle) = q_off.to_axis_angle();
            let axis = if raw_axis.is_finite() && raw_axis.length_squared() > 1e-8 {
                raw_axis.normalize()
            } else {
                Vec3::Y
            };
            let angle = if raw_angle.is_finite() {
                raw_angle
            } else {
                0.0
            };

            self.joints[idx] = JointInertialState {
                trans_offset: sanitize_vec3(src.translation - dst.translation),
                trans_vel: lin_v,
                rot_axis: axis,
                rot_angle: angle,
                rot_angular_vel: ang_v.dot(axis),
                scale_offset: sanitize_vec3(src.scale - dst.scale),
                scale_vel: sc_v,
                duration: dur,
            };
        }

        for idx in 0..m_count {
            let src_m = self
                .last_snapshot
                .pose
                .morph_weights
                .get(idx)
                .copied()
                .unwrap_or(target_pose.morph_weights[idx]);
            let vel_m = self
                .last_snapshot
                .morph_velocities
                .get(idx)
                .copied()
                .unwrap_or(0.0);
            self.morphs[idx] = MorphInertialState {
                offset: if (src_m - target_pose.morph_weights[idx]).is_finite() {
                    src_m - target_pose.morph_weights[idx]
                } else {
                    0.0
                },
                velocity: if vel_m.is_finite() { vel_m } else { 0.0 },
                duration: request.duration,
            };
        }

        self.elapsed = 0.0;
        self.max_duration = max_dur.max(request.duration);
        self.active = self.max_duration > MIN_DURATION;
    }

    /// Advances active quintic decay offsets by `dt` seconds, blends residual offsets onto
    /// `pose` in place, and records updated pose/velocity history using zero heap allocations once
    /// initialized.
    pub fn advance_and_apply(
        &mut self,
        dt: f32,
        pose: &mut PoseBuffer,
        prev_pose_scratch: &mut PoseBuffer,
    ) {
        let safe_dt = if dt.is_finite() && dt > 0.0 { dt } else { 0.0 };
        if self.has_history {
            prev_pose_scratch.copy_from(&self.last_snapshot.pose);
        }

        if self.active {
            self.elapsed += safe_dt;
            if self.elapsed >= self.max_duration {
                self.active = false;
            } else {
                self.apply_offsets_in_place(pose);
            }
        }

        let prev_opt = if self.has_history {
            Some(&*prev_pose_scratch)
        } else {
            None
        };
        self.last_snapshot
            .capture_with_velocity(prev_opt, pose, safe_dt);
        self.has_history = true;
    }

    fn apply_offsets_in_place(&self, pose: &mut PoseBuffer) {
        let j_count = pose.joints.len().min(self.joints.len());
        for (dst, st) in pose.joints[..j_count]
            .iter_mut()
            .zip(&self.joints[..j_count])
        {
            if st.duration <= MIN_DURATION || self.elapsed >= st.duration {
                continue;
            }
            dst.translation +=
                eval_quintic_vec3(st.trans_offset, st.trans_vel, self.elapsed, st.duration);
            let scale_off =
                eval_quintic_vec3(st.scale_offset, st.scale_vel, self.elapsed, st.duration);
            dst.scale = Vec3::new(
                (dst.scale.x + scale_off.x).max(POSE_WEIGHT_EPSILON),
                (dst.scale.y + scale_off.y).max(POSE_WEIGHT_EPSILON),
                (dst.scale.z + scale_off.z).max(POSE_WEIGHT_EPSILON),
            );
            let angle =
                eval_quintic_decay(st.rot_angle, st.rot_angular_vel, self.elapsed, st.duration);
            if angle.abs() > 1e-6 {
                let q_off = Quat::from_axis_angle(st.rot_axis, angle);
                dst.rotation = safe_normalize_quat(q_off * safe_normalize_quat(dst.rotation));
            }
        }

        let m_count = pose.morph_weights.len().min(self.morphs.len());
        for (dst_m, st) in pose.morph_weights[..m_count]
            .iter_mut()
            .zip(&self.morphs[..m_count])
        {
            if st.duration <= MIN_DURATION || self.elapsed >= st.duration {
                continue;
            }
            *dst_m += eval_quintic_decay(st.offset, st.velocity, self.elapsed, st.duration);
        }
    }
}

/// Deterministic persisted normalized-time record for one evaluated clip stream, enabling bit-exact
/// root-motion delta extraction after snapshot restore.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RootSampleCursorSnapshot {
    /// Owning montage slot raw ID (`u32::MAX` when emitted from state/blend-tree playback).
    pub slot_key: u32,
    /// Layer slot index emitting this clip sample.
    pub layer_index: u32,
    /// Controller clip slot identifier.
    pub clip_slot: ClipSlotId,
    /// Persistent clip asset GUID bound to this slot at capture time.
    pub asset_guid: u64,
    /// Previous normalized playback timestamp in `[0.0, 1.0)`.
    pub prev_norm_time: f32,
}

/// Serializable 3D pose runtime state (`Inertialization` offsets, pre-cut pose velocities, and
/// continuous root-motion timestamp trackers) paired alongside `ae_animator::AnimatorSnapshot` inside
/// `ae_plugin_api::AnimatorComponentSnapshot`.
///
/// Deliberately excludes `ClipSamplingCursor` (`cursor_hint` is strictly a runtime cache so snapshots
/// can never mask keyframe cursor bugs).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PoseRuntimeSnapshot {
    /// Schema format version (`POSE_RUNTIME_SNAPSHOT_VERSION`).
    pub format_version: u32,
    /// Active quintic inertialization state and pre-cut finite-difference pose history.
    pub inertializer: InertializationSolver,
    /// Deterministically sorted root-motion normalized-time history per active clip source.
    pub prev_root_samples: Vec<RootSampleCursorSnapshot>,
}

impl Default for PoseRuntimeSnapshot {
    fn default() -> Self {
        Self {
            format_version: POSE_RUNTIME_SNAPSHOT_VERSION,
            inertializer: InertializationSolver::new(),
            prev_root_samples: Vec::new(),
        }
    }
}

impl PoseRuntimeSnapshot {
    /// Serializes this snapshot into a versioned CRC32-verified binary payload (`AEPR` header).
    pub fn to_bytes(&self) -> Result<Vec<u8>, PoseSnapshotError> {
        let payload = postcard::to_stdvec(self)
            .map_err(|e| PoseSnapshotError::CodecFailure(e.to_string()))?;
        let mut out = Vec::with_capacity(12 + payload.len());
        out.extend_from_slice(&SNAPSHOT_MAGIC);
        out.extend_from_slice(&self.format_version.to_le_bytes());
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(&payload);
        out.extend_from_slice(&hasher.finalize().to_le_bytes());
        out.extend_from_slice(&payload);
        Ok(out)
    }

    /// Validates header magic, schema version, and CRC32 integrity before decoding bytes into a
    /// [`PoseRuntimeSnapshot`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PoseSnapshotError> {
        if bytes.len() < 12 {
            return Err(PoseSnapshotError::TruncatedHeader);
        }
        if bytes[0..4] != SNAPSHOT_MAGIC {
            return Err(PoseSnapshotError::InvalidMagic);
        }
        let version = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        if version > POSE_RUNTIME_SNAPSHOT_VERSION {
            return Err(PoseSnapshotError::UnsupportedVersion {
                found: version,
                max_supported: POSE_RUNTIME_SNAPSHOT_VERSION,
            });
        }
        let expected_crc = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let payload = &bytes[12..];
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(payload);
        let actual_crc = hasher.finalize();
        if actual_crc != expected_crc {
            return Err(PoseSnapshotError::ChecksumMismatch {
                expected: expected_crc,
                actual: actual_crc,
            });
        }
        let mut decoded: Self = postcard::from_bytes(payload)
            .map_err(|e| PoseSnapshotError::CodecFailure(e.to_string()))?;
        if decoded.format_version > POSE_RUNTIME_SNAPSHOT_VERSION {
            return Err(PoseSnapshotError::UnsupportedVersion {
                found: decoded.format_version,
                max_supported: POSE_RUNTIME_SNAPSHOT_VERSION,
            });
        }
        decoded.format_version = version;
        Ok(decoded)
    }
}

#[inline]
fn sanitize_vec3(v: Vec3) -> Vec3 {
    if v.is_finite() { v } else { Vec3::ZERO }
}
