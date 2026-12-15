// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Shared `PhysicsMaterial2DAsset` revision tracking and hot-reload propagation to Rapier colliders.

use ae_plugin_api::{AssetGuid, Collider2D, ColliderMaterial2D, CombineRule2D, Physics2DSettings};
use rapier2d::dynamics::CoefficientCombineRule;
use rapier2d::geometry::Collider;
use rapier2d::prelude::{ColliderHandle, ColliderSet, RigidBodySet};
use serde::{Deserialize, Serialize};

/// Maps an engine [`CombineRule2D`] enum to Rapier's [`CoefficientCombineRule`].
#[must_use]
pub fn to_rapier_combine_rule(rule: CombineRule2D) -> CoefficientCombineRule {
    match rule {
        CombineRule2D::Average => CoefficientCombineRule::Average,
        CombineRule2D::Min => CoefficientCombineRule::Min,
        CombineRule2D::Multiply => CoefficientCombineRule::Multiply,
        CombineRule2D::Max => CoefficientCombineRule::Max,
    }
}

/// Snapshot of a collider's bound material source and resolved coefficients for O(1) dirty detection.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MaterialBinding2D {
    /// Referenced shared asset GUID, if any.
    pub asset: Option<AssetGuid>,
    /// Asset revision active when material properties were last pushed to Rapier.
    pub last_revision: u64,
    /// Last sanitized material coefficients applied to the collider.
    pub resolved: ColliderMaterial2D,
}

impl MaterialBinding2D {
    /// Captures the effective resolved material and current asset revision for `collider`.
    #[must_use]
    pub fn resolve(collider: &Collider2D, settings: &Physics2DSettings) -> Self {
        let rev = collider
            .material_asset
            .and_then(|guid| settings.materials.get(&guid))
            .map_or(0, |asset| asset.revision);
        let resolved =
            settings.resolve_material(collider.material_asset, collider.material_override);
        Self {
            asset: collider.material_asset,
            last_revision: rev,
            resolved,
        }
    }

    /// Recomputes and returns `Some(new_binding)` when the material asset revision, asset GUID,
    /// local override, or fallback default material changed.
    #[must_use]
    pub fn check_dirty(&self, collider: &Collider2D, settings: &Physics2DSettings) -> Option<Self> {
        let candidate = Self::resolve(collider, settings);
        if candidate != *self {
            Some(candidate)
        } else {
            None
        }
    }
}

/// Applies sanitized [`ColliderMaterial2D`] fields onto a live Rapier `Collider` and optionally wakes
/// its parent rigid body so resting bodies respond to hot-reloaded surface changes (e.g. friction drop).
pub fn apply_material_to_collider(
    collider_set: &mut ColliderSet,
    rigid_body_set: &mut RigidBodySet,
    handle: ColliderHandle,
    material: ColliderMaterial2D,
    wake_parent: bool,
) {
    let Some(col) = collider_set.get_mut(handle) else {
        return;
    };
    col.set_friction(material.friction);
    col.set_friction_combine_rule(to_rapier_combine_rule(material.friction_combine));
    col.set_restitution(material.restitution);
    col.set_restitution_combine_rule(to_rapier_combine_rule(material.restitution_combine));
    col.set_density(material.density);
    if wake_parent
        && let Some(parent_rb) = col.parent()
        && let Some(rb) = rigid_body_set.get_mut(parent_rb)
    {
        rb.wake_up(true);
    }
}

/// Builds a Rapier [`Collider`] builder initialized with resolved material properties.
pub fn configure_collider_material(col: &mut Collider, material: ColliderMaterial2D) {
    col.set_friction(material.friction);
    col.set_friction_combine_rule(to_rapier_combine_rule(material.friction_combine));
    col.set_restitution(material.restitution);
    col.set_restitution_combine_rule(to_rapier_combine_rule(material.restitution_combine));
    col.set_density(material.density);
}
