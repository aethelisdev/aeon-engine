// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Sandboxed Rhai scripting value types, execution quotas, and host ABI structs.

/// Sandbox execution and resource limits enforced across every compiled Rhai script evaluation.
///
/// Prevents infinite loops (`max_operations`), deep recursion (`max_call_levels`), and
/// unbounded string/array/map heap allocations inside entity callbacks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RhaiSandboxLimits {
    /// Maximum AST operations permitted within a single lifecycle/callback invocation.
    pub max_operations: u64,
    /// Maximum nested script function call depth permitted per invocation.
    pub max_call_levels: usize,
    /// Maximum AST expression nesting depth inside top-level and function bodies.
    pub max_expr_depth: usize,
    /// Maximum UTF-8 byte length of a single Rhai string literal or runtime concatenation.
    pub max_string_bytes: usize,
    /// Maximum element count in a Rhai dynamic array.
    pub max_array_size: usize,
    /// Maximum key-value entries in a Rhai object map.
    pub max_map_size: usize,
}

impl Default for RhaiSandboxLimits {
    fn default() -> Self {
        Self {
            max_operations: 50_000,
            max_call_levels: 32,
            max_expr_depth: 128,
            max_string_bytes: 16 * 1024,
            max_array_size: 4_096,
            max_map_size: 512,
        }
    }
}

/// Strongly typed entity reference exposed safely to Rhai scripts (`entity.bits()`, `.is_valid()`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct EntityHandle {
    /// Packed non-zero `ae_ecs::Entity` bits, or `0` when invalid/null.
    pub bits: u64,
}

impl EntityHandle {
    /// Sentinel invalid entity handle (`bits == 0`).
    pub const INVALID: Self = Self { bits: 0 };

    /// Constructs a handle wrapping raw packed entity bits.
    #[must_use]
    pub const fn new(bits: u64) -> Self {
        Self { bits }
    }

    /// Returns `true` when `bits` is non-zero (`ae_ecs::Entity` reserves bit non-zero invariant).
    #[must_use]
    pub const fn is_valid(self) -> bool {
        self.bits != 0
    }
}

/// Ergonomic 3D vector exposed to Rhai (`vec3(x, y, z)`, operator overloads, and linear algebra helpers).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RhaiVec3 {
    /// X Cartesian component.
    pub x: f32,
    /// Y Cartesian component.
    pub y: f32,
    /// Z Cartesian component.
    pub z: f32,
}

impl RhaiVec3 {
    /// Zero vector `(0, 0, 0)`.
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    /// Unit vector `(1, 1, 1)`.
    pub const ONE: Self = Self {
        x: 1.0,
        y: 1.0,
        z: 1.0,
    };

    /// Constructs a finite vector from XYZ coordinates.
    #[must_use]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    /// Converts into `[f32; 3]` array for engine command submission.
    #[must_use]
    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    /// Converts from `[f32; 3]`.
    #[must_use]
    pub const fn from_array(v: [f32; 3]) -> Self {
        Self {
            x: v[0],
            y: v[1],
            z: v[2],
        }
    }

    /// Euclidean vector magnitude.
    #[must_use]
    pub fn length(self) -> f32 {
        glam::Vec3::new(self.x, self.y, self.z).length()
    }

    /// Unit-length direction vector or [`Self::ZERO`] for near-zero magnitudes.
    #[must_use]
    pub fn normalized(self) -> Self {
        let v = glam::Vec3::new(self.x, self.y, self.z).normalize_or_zero();
        Self::new(v.x, v.y, v.z)
    }

    /// Euclidean dot product `self · other`.
    #[must_use]
    pub fn dot(self, other: Self) -> f32 {
        glam::Vec3::new(self.x, self.y, self.z).dot(glam::Vec3::new(other.x, other.y, other.z))
    }

    /// Right-handed 3D cross product `self × other`.
    #[must_use]
    pub fn cross(self, other: Self) -> Self {
        let v = glam::Vec3::new(self.x, self.y, self.z)
            .cross(glam::Vec3::new(other.x, other.y, other.z));
        Self::new(v.x, v.y, v.z)
    }

    /// Linearly interpolates between `self` and `target` by factor `t`.
    #[must_use]
    pub fn lerp(self, target: Self, t: f32) -> Self {
        let v = glam::Vec3::new(self.x, self.y, self.z)
            .lerp(glam::Vec3::new(target.x, target.y, target.z), t);
        Self::new(v.x, v.y, v.z)
    }
}

/// RGBA color value exposed to Rhai (`color_rgba(r, g, b, a)`) and Inspector color pickers.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RhaiColorRgba {
    /// Linear/sRGB red channel `[0.0, 1.0+]`.
    pub r: f32,
    /// Linear/sRGB green channel `[0.0, 1.0+]`.
    pub g: f32,
    /// Linear/sRGB blue channel `[0.0, 1.0+]`.
    pub b: f32,
    /// Opacity alpha channel `[0.0, 1.0]`.
    pub a: f32,
}

impl RhaiColorRgba {
    /// Constructs a color tuple.
    #[must_use]
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Returns `[r, g, b, a]`.
    #[must_use]
    pub const fn to_array(self) -> [f32; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// Persistent 128-bit entity GUID wrapper exposed to Rhai (`entity_guid(...)`) for prefab-safe lookups.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct RhaiEntityGuid {
    /// Raw 128-bit persistent identifier matching `ae_plugin_api::EntityGuid`.
    pub raw: u128,
}

/// Asset/prefab virtual path parameter wrapper exposed to Rhai (`asset_path("...")`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct RhaiAssetPath {
    /// Normalized virtual asset path.
    pub path: String,
}

/// Enumerated Inspector parameter value holding active variant index and declared variant names.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RhaiEnumValue {
    /// Zero-based selected variant index.
    pub selected: u32,
    /// Ordered display variant labels.
    pub variants: Vec<String>,
}

/// Bulk entity TRS transform element mirroring `ae_scripting_wasm::BatchTransformEntry` for high-throughput
/// `batch_get_transforms` / `batch_set_transforms` loops.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatchTransform {
    /// Target entity handle.
    pub entity: EntityHandle,
    /// Local XYZ translation.
    pub position: RhaiVec3,
    /// Normalized local rotation quaternion `[x, y, z, w]`.
    pub rotation_quat: [f32; 4],
    /// Local XYZ scale factors.
    pub scale: RhaiVec3,
}

impl Default for BatchTransform {
    fn default() -> Self {
        Self {
            entity: EntityHandle::INVALID,
            position: RhaiVec3::ZERO,
            rotation_quat: [0.0, 0.0, 0.0, 1.0],
            scale: RhaiVec3::ONE,
        }
    }
}

/// Closest physics ray intersection result returned to Rhai (`physics_raycast`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RhaiRaycastHit {
    /// `true` when the ray intersected a collider within `max_distance`.
    pub hit: bool,
    /// Hit entity handle (invalid when `hit == false`).
    pub entity: EntityHandle,
    /// World-space contact point.
    pub point: RhaiVec3,
    /// World-space outward surface normal.
    pub normal: RhaiVec3,
    /// Ray distance from origin to `point`.
    pub distance: f32,
}

/// Ergonomic 2D vector exposed to Rhai (`vec2(x, y)` with `.x`, `.y`, and arithmetic).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RhaiVec2 {
    /// X Cartesian component.
    pub x: f32,
    /// Y Cartesian component.
    pub y: f32,
}

impl RhaiVec2 {
    /// Zero 2D vector `(0, 0)`.
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    /// Unit 2D vector `(1, 1)`.
    pub const ONE: Self = Self { x: 1.0, y: 1.0 };

    /// Constructs a `RhaiVec2` from finite array `[x, y]`.
    #[must_use]
    pub const fn from_array(v: [f32; 2]) -> Self {
        Self { x: v[0], y: v[1] }
    }

    /// Converts to raw `[f32; 2]` array.
    #[must_use]
    pub const fn to_array(self) -> [f32; 2] {
        [self.x, self.y]
    }

    /// Euclidean vector magnitude.
    #[must_use]
    pub fn length(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }
}

/// Closest or swept 2D physics query hit returned to Rhai (`raycast_2d`, `circle_cast_2d`, etc.).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RhaiRaycastHit2D {
    /// `true` when a 2D collider was hit.
    pub hit: bool,
    /// Hit collider entity handle (`EntityHandle::INVALID` when `hit == false`).
    pub entity: EntityHandle,
    /// Owning rigid-body entity handle (`EntityHandle::INVALID` if body-less static collider).
    pub body: EntityHandle,
    /// World-space contact coordinate.
    pub point: RhaiVec2,
    /// World-space outward contact normal.
    pub normal: RhaiVec2,
    /// Swept shape centroid at impact time.
    pub centroid: RhaiVec2,
    /// Distance from origin to contact.
    pub distance: f32,
    /// Normalized sweep fraction `[0.0, 1.0]`.
    pub fraction: f32,
}

/// Immutable per-frame timing scalars captured on call entry with zero heap or channel cost.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct RhaiTimeSnapshot {
    /// Variable delta time (`dt`) in seconds.
    pub dt: f32,
    /// Fixed physics step size in seconds.
    pub fixed_dt: f32,
    /// Total Play-mode elapsed simulation time in seconds.
    pub elapsed_time: f32,
    /// Zero-based Play-mode frame index.
    pub frame_count: u64,
}
