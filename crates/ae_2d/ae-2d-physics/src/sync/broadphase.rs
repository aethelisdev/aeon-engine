// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Broad-phase `InteractionGroups` derivation from `Physics2DSettings::layer_matrix` and per-collider overrides.

use ae_plugin_api::{Collider2D, PHYSICS_2D_LAYER_COUNT, Physics2DSettings};
use rapier2d::geometry::{Group, InteractionGroups, InteractionTestMode};

/// Converts a collider's layer index and optional filter override into Rapier [`InteractionGroups`].
///
/// Incompatible layers are culled directly during broad-phase AABB pair generation before narrow-phase
/// contact computation. Layer indices `>= 32` clamp to `Group::NONE` cleanly.
#[must_use]
pub fn collision_groups_for_collider(
    collider: &Collider2D,
    settings: &Physics2DSettings,
) -> InteractionGroups {
    let membership_bits = if usize::from(collider.layer) < PHYSICS_2D_LAYER_COUNT {
        1_u32 << collider.layer
    } else {
        0
    };
    let filter_bits = settings.effective_collision_mask(collider.layer, collider.filter_override);
    InteractionGroups::new(
        Group::from_bits_truncate(membership_bits),
        Group::from_bits_truncate(filter_bits),
        InteractionTestMode::And,
    )
}
