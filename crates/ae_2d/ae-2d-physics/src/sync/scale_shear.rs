// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 2D transform decomposition, signed scale extraction, and affine shear detection/sanitization.

use std::collections::BTreeSet;

use ae_ecs::{Entity, World};
use ae_plugin_api::{GlobalTransform, Parent, Position, Rotation, Scale, TransformDirty};
use ae_transform::{cgmath, compose_local_matrix};
use glam::Vec2;

use crate::determinism::{atan2_f32, sqrt_f32};

const MIN_SCALE_MAG: f32 = 1e-4;
const SHEAR_COS_THRESHOLD: f32 = 1e-3;
const MAX_PARENT_DEPTH: usize = 1024;

/// Extracted planar world transform components for a 2D ECS entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlanarTransform2D {
    /// World XY translation.
    pub position: Vec2,
    /// Planar Z rotation angle in radians (derived from orthonormalized X basis axis).
    pub angle_rad: f32,
    /// Signed planar scale `(scale_x, scale_y)` preserving mirroring (`scale_x = -1.0`).
    pub scale: Vec2,
    /// True when rotated ancestors + non-uniform scaling introduced non-orthogonal affine shear.
    pub had_shear: bool,
}

impl Default for PlanarTransform2D {
    fn default() -> Self {
        Self {
            position: Vec2::ZERO,
            angle_rad: 0.0,
            scale: Vec2::ONE,
            had_shear: false,
        }
    }
}

/// Extracts planar `(position, angle_rad, signed_scale, had_shear)` from an entity's world matrix.
#[must_use]
pub fn resolve_entity_planar_transform(world: &World, entity: Entity) -> Option<PlanarTransform2D> {
    let mat = resolve_world_matrix_no_cache_alloc(world, entity)?;
    decompose_planar_matrix(&mat)
}

fn has_dirty_transform_chain(world: &World, entity: Entity) -> bool {
    let mut cursor = Some(entity);
    let mut steps = 0usize;
    while let Some(cur) = cursor {
        if world.has::<TransformDirty>(cur) {
            return true;
        }
        steps += 1;
        if steps >= MAX_PARENT_DEPTH {
            break;
        }
        cursor = world.get_copied::<Parent>(cur).ok().map(|p| p.0);
    }
    false
}

/// Resolves world 4x4 matrix from valid `GlobalTransform` (when no ancestor has [`TransformDirty`])
/// or composes up the local transform / ancestor chain cleanly without stale-cache reads.
#[must_use]
fn resolve_world_matrix_no_cache_alloc(
    world: &World,
    entity: Entity,
) -> Option<cgmath::Matrix4<f32>> {
    if !world.contains(entity) {
        return None;
    }
    if !has_dirty_transform_chain(world, entity)
        && let Ok(gt) = world.get_copied::<GlobalTransform>(entity)
    {
        return Some(gt.0);
    }

    let mut mat = compose_local_matrix(
        world.get_copied::<Position>(entity).ok(),
        world.get_copied::<Rotation>(entity).ok(),
        world.get_copied::<Scale>(entity).ok(),
    );

    let mut steps = 0usize;
    let mut cursor = world.get_copied::<Parent>(entity).ok().map(|p| p.0);
    while let Some(ancestor) = cursor {
        if !world.contains(ancestor) || steps >= MAX_PARENT_DEPTH {
            break;
        }
        steps += 1;
        if !has_dirty_transform_chain(world, ancestor)
            && let Ok(gt) = world.get_copied::<GlobalTransform>(ancestor)
        {
            mat = gt.0 * mat;
            break;
        }
        let parent_local = compose_local_matrix(
            world.get_copied::<Position>(ancestor).ok(),
            world.get_copied::<Rotation>(ancestor).ok(),
            world.get_copied::<Scale>(ancestor).ok(),
        );
        mat = parent_local * mat;
        cursor = world.get_copied::<Parent>(ancestor).ok().map(|p| p.0);
    }
    Some(mat)
}

/// Decomposes a 4x4 matrix into 2D position, orthonormal Z angle, signed scale, and shear flag.
///
/// Rejects non-finite matrices safely by returning `None`. When rotated parents and non-uniform
/// child scales create 2D shear (`|dot(x_hat, y_hat)| > 1e-3`), preserves X basis orientation and
/// orthonormalizes Y while projecting Y scale orthogonally so Rapier never receives skewed geometry.
#[must_use]
pub fn decompose_planar_matrix(mat: &cgmath::Matrix4<f32>) -> Option<PlanarTransform2D> {
    let tx = mat.w.x;
    let ty = mat.w.y;
    let c0x = mat.x.x;
    let c0y = mat.x.y;
    let c1x = mat.y.x;
    let c1y = mat.y.y;

    if !tx.is_finite()
        || !ty.is_finite()
        || !c0x.is_finite()
        || !c0y.is_finite()
        || !c1x.is_finite()
        || !c1y.is_finite()
    {
        return None;
    }

    let len0 = sqrt_f32(c0x * c0x + c0y * c0y).max(MIN_SCALE_MAG);
    let len1 = sqrt_f32(c1x * c1x + c1y * c1y).max(MIN_SCALE_MAG);

    let u0x = c0x / len0;
    let u0y = c0y / len0;
    let u1x = c1x / len1;
    let u1y = c1y / len1;

    let ortho_dot = (u0x * u1x + u0y * u1y).abs();
    let had_shear = ortho_dot > SHEAR_COS_THRESHOLD;

    // Preserve right-handed basis orientation; a negative 2D determinant encodes a mirrored X axis.
    let det = c0x * c1y - c0y * c1x;
    let (sx, bx_x, bx_y) = if det < 0.0 {
        (-len0, -u0x, -u0y)
    } else {
        (len0, u0x, u0y)
    };

    // Orthogonalize Y scale onto the true normal (-bx_y, bx_x) so sheared matrices do not skew shapes.
    let sy = if had_shear {
        let proj = (-bx_y * c1x + bx_x * c1y).abs();
        proj.max(MIN_SCALE_MAG)
    } else {
        len1
    };

    let angle_rad = atan2_f32(bx_y, bx_x);
    if !angle_rad.is_finite() || !sx.is_finite() || !sy.is_finite() {
        return None;
    }

    Some(PlanarTransform2D {
        position: Vec2::new(tx, ty),
        angle_rad: if angle_rad == -0.0 { 0.0 } else { angle_rad },
        scale: Vec2::new(sx, sy),
        had_shear,
    })
}

/// Logs one deterministic shear warning per affected entity when rotated non-uniform parent scaling occurs.
pub fn record_and_warn_shear_once(
    warned_entities: &mut BTreeSet<u64>,
    entity_bits: u64,
    had_shear: bool,
) {
    if had_shear {
        if warned_entities.insert(entity_bits) {
            log::warn!(
                "Entity {entity_bits} has non-orthogonal 2D shear from rotated non-uniform scaling; orthonormalizing collider basis for Rapier2D."
            );
        }
    } else {
        warned_entities.remove(&entity_bits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ecs::Entity;
    use ae_transform::cgmath::SquareMatrix;

    #[test]
    fn dirty_transform_bypasses_stale_global_transform_including_parent_chain() {
        let mut world = World::new();
        let parent = world.spawn((
            Position::new(25.0, 0.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            GlobalTransform(cgmath::Matrix4::from_translation(cgmath::Vector3::new(
                5.0, 0.0, 0.0,
            ))),
            TransformDirty,
        ));
        let child = world.spawn((
            Parent(parent),
            Position::new(3.0, 1.0, 0.0),
            Rotation::identity(),
            Scale::one(),
            GlobalTransform(cgmath::Matrix4::from_translation(cgmath::Vector3::new(
                8.0, 1.0, 0.0,
            ))),
        ));

        let tf = resolve_entity_planar_transform(&world, child).expect("child planar transform");
        assert!(
            (tf.position.x - 28.0).abs() < 1e-5 && (tf.position.y - 1.0).abs() < 1e-5,
            "stale parent GlobalTransform was mistakenly reused: {:?}",
            tf.position
        );

        let _ = world.remove_one::<TransformDirty>(parent);
        let clean_gt = resolve_entity_planar_transform(&world, child).expect("clean cache read");
        assert!(
            (clean_gt.position.x - 8.0).abs() < 1e-5,
            "clean GlobalTransform should be used when neither child nor parent is dirty"
        );
    }

    #[test]
    fn reject_non_finite_matrix_and_missing_entity() {
        let nan_mat = cgmath::Matrix4::from_translation(cgmath::Vector3::new(f32::NAN, 0.0, 0.0));
        assert_eq!(decompose_planar_matrix(&nan_mat), None);
        assert_eq!(
            resolve_entity_planar_transform(&World::new(), Entity::DANGLING),
            None
        );
        let mut identity = cgmath::Matrix4::identity();
        identity.y.y = 1.0;
        assert!(decompose_planar_matrix(&identity).is_some());
    }
}
