// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Strongly typed stable asset GUIDs, dense runtime slot indices, and format versioning tokens.

use serde::{Deserialize, Serialize};

/// Current binary/JSON schema version supported by [`crate::AnimatorControllerAsset`] and
/// [`crate::AnimatorOverrideAsset`].
pub const ANIMATOR_FORMAT_VERSION: u32 = 1;

/// Deterministic 64-bit FNV-1a hash helper for deriving stable GUIDs from canonical asset names.
///
/// External exporters and editors may assign arbitrary non-zero `u64` identifiers; this helper
/// offers a reproducible fallback when generating controller assets programmatically.
#[must_use]
pub const fn stable_guid_from_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < bytes.len() {
        hash ^= bytes[i] as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
        i += 1;
    }
    if hash == 0 { 1 } else { hash }
}

/// Serialization compression codec tag embedded in animator and clip assets from day one.
///
/// Keeping the codec discriminant in every serialized header prevents breaking older assets when
/// quantized codecs are introduced in later phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum AnimationCodecId {
    /// Uncompressed 32-bit IEEE floating-point channels.
    #[default]
    UncompressedF32,
    /// Constant-track stripped channels retaining a single keyframe for static tracks.
    ConstantStripped,
    /// Reserved 48-bit smallest-three quaternion and 16-bit vector quantization codec hook.
    Quantized48Bit,
}

macro_rules! define_u64_guid {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            Serialize,
            Deserialize,
            Default,
        )]
        pub struct $name(pub u64);

        impl $name {
            /// Sentinel invalid or unassigned identifier (`0`).
            pub const INVALID: Self = Self(0);

            /// Returns `true` when this identifier holds a valid non-zero GUID.
            #[inline]
            #[must_use]
            pub const fn is_valid(self) -> bool {
                self.0 != 0
            }
        }
    };
}

macro_rules! define_u32_slot {
    ($name:ident, $doc:literal) => {
        #[doc = $doc]
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
        )]
        pub struct $name(pub u32);

        impl $name {
            /// Sentinel unassigned dense runtime index (`u32::MAX`).
            pub const INVALID: Self = Self(u32::MAX);

            /// Returns `true` when this slot maps to a valid compiled table entry.
            #[inline]
            #[must_use]
            pub const fn is_valid(self) -> bool {
                self.0 != u32::MAX
            }

            /// Returns the underlying table index as `usize` when valid.
            #[inline]
            #[must_use]
            pub const fn index(self) -> Option<usize> {
                if self.0 == u32::MAX {
                    None
                } else {
                    Some(self.0 as usize)
                }
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::INVALID
            }
        }
    };
}

define_u64_guid!(
    StableParamId,
    "Persistent 64-bit asset GUID identifying an animator parameter across hot-reloads."
);
define_u64_guid!(
    StableNodeId,
    "Persistent 64-bit asset GUID identifying a state or sub-state machine node across hot-reloads."
);
define_u64_guid!(
    StableMachineId,
    "Persistent 64-bit asset GUID identifying a state machine container."
);
define_u64_guid!(
    StableClipId,
    "Persistent 64-bit asset GUID identifying a logical clip slot."
);
define_u64_guid!(
    StableEventId,
    "Persistent 64-bit asset GUID identifying an animation event or event window."
);
define_u64_guid!(
    StableCurveId,
    "Persistent 64-bit asset GUID identifying a custom float curve channel."
);
define_u64_guid!(
    StableLayerId,
    "Persistent 64-bit asset GUID identifying an evaluation layer."
);
define_u64_guid!(
    StableMontageId,
    "Persistent 64-bit asset GUID identifying a montage asset."
);

define_u32_slot!(
    ParamId,
    "Dense runtime index into the compiled parameter array (zero string lookup)."
);
define_u32_slot!(
    StateId,
    "Dense runtime index into a compiled state machine's state array."
);
define_u32_slot!(
    StateMachineId,
    "Dense runtime index into the compiled state machine table."
);
define_u32_slot!(
    ClipSlotId,
    "Dense runtime index into a clip binding / override table (zero string lookup)."
);
define_u32_slot!(
    SyncGroupId,
    "Dense runtime index identifying a phase-locked synchronization group."
);
define_u32_slot!(
    SlotId,
    "Dense runtime index identifying a layer montage injection slot."
);
define_u32_slot!(
    EventId,
    "Dense runtime index identifying a compiled animation event."
);
define_u32_slot!(
    CurveId,
    "Dense runtime index identifying a compiled float curve channel."
);
define_u32_slot!(
    LayerId,
    "Dense runtime index identifying a compiled animator layer."
);
define_u32_slot!(
    MaskId,
    "Dense runtime index identifying a compiled bone/joint weight mask."
);
define_u32_slot!(
    BlendProfileId,
    "Dense runtime index identifying a per-bone transition timing profile."
);
define_u32_slot!(
    PoseGraphId,
    "Dense runtime index reserved for future pose-node graph evaluation."
);
define_u32_slot!(
    WarpTargetId,
    "Dense runtime index identifying a motion warping target."
);
define_u32_slot!(
    SlotGroupId,
    "Dense runtime index identifying a montage conflict/overlap group."
);
define_u32_slot!(
    MontageId,
    "Dense runtime index identifying a compiled montage asset."
);
define_u32_slot!(
    SectionId,
    "Dense runtime index identifying a section inside a compiled montage."
);
