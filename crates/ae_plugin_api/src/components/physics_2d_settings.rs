// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Global 2D physics simulation settings, 32-layer collision matrix, and shared material assets.

use crate::identity::AssetGuid;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Number of discrete collision layers supported in the 2D physics collision matrix.
pub const PHYSICS_2D_LAYER_COUNT: usize = 32;

/// Compile-time determinism guarantee reported by the active 2D physics build configuration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeterminismProfile2D {
    /// Compiled with software transcendental math and single-threaded solver execution (`enhanced-determinism`).
    #[default]
    Strict,
    /// Compiled with optional multi-threaded solver throughput; cross-platform bit identity is not guaranteed.
    Fast,
}

/// Controls whether the 2D physics world steps automatically on fixed timesteps or only via script calls.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicsSimulationMode2D {
    /// Fixed-timestep accumulator steps the 2D world automatically up to `max_steps_per_frame`.
    #[default]
    FixedAuto,
    /// World advances only when `Simulate2D(dt)` is explicitly requested by gameplay or scripts.
    ScriptManual,
}

/// Rule combining friction or restitution between two colliding 2D materials.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CombineRule2D {
    /// Uses the arithmetic mean `(a + b) * 0.5`.
    #[default]
    Average,
    /// Uses the smaller of the two coefficients `min(a, b)`.
    Min,
    /// Multiplies the two coefficients `a * b`.
    Multiply,
    /// Uses the larger of the two coefficients `max(a, b)`.
    Max,
}

/// Surface response and mass density coefficients for a 2D collider.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColliderMaterial2D {
    /// Coulomb surface friction coefficient (`>= 0.0`).
    pub friction: f32,
    /// Bounciness coefficient in `[0.0, 1.0]` (clamped on sync if higher).
    pub restitution: f32,
    /// Combine rule used for friction against another collider.
    pub friction_combine: CombineRule2D,
    /// Combine rule used for restitution against another collider.
    pub restitution_combine: CombineRule2D,
    /// Planar area mass density (`>= 0.0`).
    pub density: f32,
}

impl Default for ColliderMaterial2D {
    fn default() -> Self {
        Self {
            friction: 0.4,
            restitution: 0.0,
            friction_combine: CombineRule2D::Average,
            restitution_combine: CombineRule2D::Average,
            density: 1.0,
        }
    }
}

impl ColliderMaterial2D {
    /// Returns a sanitized copy with finite non-negative friction/density and clamped restitution.
    #[must_use]
    pub fn sanitized(self) -> Self {
        let friction = if self.friction.is_finite() {
            self.friction.max(0.0)
        } else {
            0.4
        };
        let restitution = if self.restitution.is_finite() {
            self.restitution.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let density = if self.density.is_finite() {
            self.density.max(0.0)
        } else {
            1.0
        };
        Self {
            friction,
            restitution,
            friction_combine: self.friction_combine,
            restitution_combine: self.restitution_combine,
            density,
        }
    }
}

/// Shared 2D physics material asset supporting multi-collider hot-reload propagation via `revision`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhysicsMaterial2DAsset {
    /// Material friction coefficient.
    pub friction: f32,
    /// Material bounciness coefficient.
    pub restitution: f32,
    /// Friction combination mode.
    pub friction_combine: CombineRule2D,
    /// Restitution combination mode.
    pub restitution_combine: CombineRule2D,
    /// Material area density.
    pub density: f32,
    /// Monotonic revision counter bumped whenever asset properties are edited.
    pub revision: u64,
}

impl Default for PhysicsMaterial2DAsset {
    fn default() -> Self {
        let base = ColliderMaterial2D::default();
        Self {
            friction: base.friction,
            restitution: base.restitution,
            friction_combine: base.friction_combine,
            restitution_combine: base.restitution_combine,
            density: base.density,
            revision: 1,
        }
    }
}

impl PhysicsMaterial2DAsset {
    /// Converts this shared asset into a sanitized [`ColliderMaterial2D`].
    #[must_use]
    pub fn to_material(&self) -> ColliderMaterial2D {
        ColliderMaterial2D {
            friction: self.friction,
            restitution: self.restitution,
            friction_combine: self.friction_combine,
            restitution_combine: self.restitution_combine,
            density: self.density,
        }
        .sanitized()
    }

    /// Increments `revision` monotonically to trigger hot-reload across referencing colliders.
    pub fn bump_revision(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }
}

/// Project-wide 2D physics simulation resource stored in `CoreWorld`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Physics2DSettings {
    /// Global world gravity vector in world units per second squared.
    pub gravity: [f32; 2],
    /// World units per physical meter (e.g. `100.0` for 100 px/m); drives Rapier tolerance scaling.
    pub length_unit: f32,
    /// Number of constraint solver substeps per physics step (`IntegrationParameters::num_solver_iterations`).
    pub solver_iterations: usize,
    /// Number of internal PGS sweeps per solver substep (`IntegrationParameters::num_internal_pgs_iterations`).
    pub pgs_iterations: usize,
    /// Number of internal stabilization iterations (`IntegrationParameters::num_internal_stabilization_iterations`).
    pub stabilization_iterations: usize,
    /// Outer fixed-step pipeline subdivisions for stiff joints or high velocities (`pipeline_dt = dt / substeps`).
    pub substeps: u32,
    /// Maximum continuous collision detection substeps (`0` disables world CCD).
    pub max_ccd_substeps: usize,
    /// Hard cap on fixed steps per render frame to prevent frame-time spiral-of-death.
    pub max_steps_per_frame: u32,
    /// Automatic fixed-step vs script-driven manual stepping mode.
    pub simulation_mode: PhysicsSimulationMode2D,
    /// Read-only build determinism profile matching active backend Cargo features.
    pub build_determinism: DeterminismProfile2D,
    /// When true, external ECS transform changes synchronize into spatial queries before step/query calls.
    pub auto_sync_transforms: bool,
    /// Default trigger inclusion behavior for spatial queries when no filter overrides it.
    pub queries_hit_triggers: bool,
    /// Controls whether ray/shape casts return hits when starting inside a collider.
    pub queries_start_in_colliders: bool,
    /// Symmetric 32x32 bitmask collision matrix (`layer_matrix[i]` bit `j` == layer `i` collides with `j`).
    pub layer_matrix: [u32; PHYSICS_2D_LAYER_COUNT],
    /// Display labels assigned to each of the 32 2D collision layers.
    pub layer_names: [String; PHYSICS_2D_LAYER_COUNT],
    /// Fallback surface material applied when a collider specifies neither asset nor local override.
    pub default_material: ColliderMaterial2D,
    /// Registry of shared hot-reloadable 2D physics material assets keyed by [`AssetGuid`].
    pub materials: BTreeMap<AssetGuid, PhysicsMaterial2DAsset>,
}

impl Default for Physics2DSettings {
    fn default() -> Self {
        let mut layer_names = std::array::from_fn(|_| String::new());
        layer_names[0] = "Default".to_string();
        Self {
            gravity: [0.0, -9.81],
            length_unit: 1.0,
            solver_iterations: 4,
            pgs_iterations: 1,
            stabilization_iterations: 1,
            substeps: 1,
            max_ccd_substeps: 1,
            max_steps_per_frame: 4,
            simulation_mode: PhysicsSimulationMode2D::FixedAuto,
            build_determinism: DeterminismProfile2D::Strict,
            auto_sync_transforms: true,
            queries_hit_triggers: true,
            queries_start_in_colliders: true,
            layer_matrix: [u32::MAX; PHYSICS_2D_LAYER_COUNT],
            layer_names,
            default_material: ColliderMaterial2D::default(),
            materials: BTreeMap::new(),
        }
    }
}

impl Physics2DSettings {
    /// Symmetrically enables or disables broad-phase collision between `layer_a` and `layer_b`.
    ///
    /// Ignores indices `>= 32` without panicking.
    pub fn set_layers_collide(&mut self, layer_a: u8, layer_b: u8, collide: bool) {
        let (a, b) = (usize::from(layer_a), usize::from(layer_b));
        if a >= PHYSICS_2D_LAYER_COUNT || b >= PHYSICS_2D_LAYER_COUNT {
            return;
        }
        let bit_a = 1_u32 << b;
        let bit_b = 1_u32 << a;
        if collide {
            self.layer_matrix[a] |= bit_a;
            self.layer_matrix[b] |= bit_b;
        } else {
            self.layer_matrix[a] &= !bit_a;
            self.layer_matrix[b] &= !bit_b;
        }
    }

    /// Returns whether `layer_a` and `layer_b` collide according to the symmetric matrix (`false` out of range).
    #[must_use]
    pub fn layers_collide(&self, layer_a: u8, layer_b: u8) -> bool {
        let (a, b) = (usize::from(layer_a), usize::from(layer_b));
        if a >= PHYSICS_2D_LAYER_COUNT || b >= PHYSICS_2D_LAYER_COUNT {
            return false;
        }
        (self.layer_matrix[a] & (1_u32 << b)) != 0
    }

    /// Computes the effective broad-phase interaction mask for `layer` intersected with `filter_override`.
    #[must_use]
    pub fn effective_collision_mask(&self, layer: u8, filter_override: Option<u32>) -> u32 {
        let matrix_mask = self
            .layer_matrix
            .get(usize::from(layer))
            .copied()
            .unwrap_or(0);
        match filter_override {
            Some(override_mask) => matrix_mask & override_mask,
            None => matrix_mask,
        }
    }

    /// Resolves effective material in priority order: local override -> shared asset -> default material.
    #[must_use]
    pub fn resolve_material(
        &self,
        material_asset: Option<AssetGuid>,
        material_override: Option<ColliderMaterial2D>,
    ) -> ColliderMaterial2D {
        if let Some(local) = material_override {
            return local.sanitized();
        }
        if let Some(guid) = material_asset
            && let Some(asset) = self.materials.get(&guid)
        {
            return asset.to_material();
        }
        self.default_material.sanitized()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_layer_matrix_symmetry_and_negative_bounds() {
        let mut settings = Physics2DSettings::default();
        assert!(settings.layers_collide(2, 5));

        settings.set_layers_collide(2, 5, false);
        assert!(!settings.layers_collide(2, 5));
        assert!(!settings.layers_collide(5, 2));
        assert_eq!(
            settings.effective_collision_mask(2, Some(u32::MAX)) & (1 << 5),
            0
        );
        assert_eq!(
            settings.effective_collision_mask(2, Some(1 << 3)) & (1 << 3),
            1 << 3
        );

        // Out-of-bounds layer indices must safely no-op and report non-colliding.
        settings.set_layers_collide(32, 0, false);
        settings.set_layers_collide(0, 255, false);
        assert!(!settings.layers_collide(32, 0));
        assert!(!settings.layers_collide(0, 255));
        assert_eq!(settings.effective_collision_mask(32, None), 0);
    }

    #[test]
    fn test_material_asset_priority_sanitization_and_serde_roundtrip() {
        let mut settings = Physics2DSettings::default();
        let ice_guid = AssetGuid::from_raw(42);
        let mut ice = PhysicsMaterial2DAsset {
            friction: 0.02,
            restitution: 0.1,
            friction_combine: CombineRule2D::Min,
            restitution_combine: CombineRule2D::Max,
            density: 0.9,
            revision: 1,
        };
        ice.bump_revision();
        assert_eq!(ice.revision, 2);
        settings.materials.insert(ice_guid, ice);

        // Shared asset resolves when no local override is present.
        assert_eq!(
            settings.resolve_material(Some(ice_guid), None).friction,
            0.02
        );
        // Local override wins and sanitizes NaN / out-of-range inputs safely.
        let dirty_override = ColliderMaterial2D {
            friction: f32::NAN,
            restitution: 5.0,
            friction_combine: CombineRule2D::Multiply,
            restitution_combine: CombineRule2D::Average,
            density: -10.0,
        };
        let resolved = settings.resolve_material(Some(ice_guid), Some(dirty_override));
        assert_eq!(resolved.friction, 0.4);
        assert_eq!(resolved.restitution, 1.0);
        assert_eq!(resolved.density, 0.0);

        let bin = postcard::to_allocvec(&settings).expect("encode settings");
        let decoded: Physics2DSettings = postcard::from_bytes(&bin).expect("decode settings");
        assert_eq!(settings, decoded);
    }
}
