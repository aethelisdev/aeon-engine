// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! 2D hierarchical affine hit-test transforms (`inv_world_matrix_2d`), CPU-only opt-in
//! `alpha_hit_test_threshold` sampling, `UiLayerStack` blocking filter, and 3D `WorldSpace`/XR
//! ray-to-canvas plane projection.

use crate::layers::{LocalPlayerId, UiLayerStack};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    AssetGuid, Parent, UiCanvasGroup, UiElement, UiImage, UiRect, UiRenderTransform,
};
use ae_ui_core::alpha_mask::CpuAlphaHitMaskRegistry;
use ae_ui_core::layout_solver::SolvedCanvasLayout;
use ae_ui_core::trace::UiHitTestRejectReason;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;

const DETERMINANT_EPSILON: f32 = 1e-7;
const MAX_GROUP_DEPTH: usize = 256;

/// Column-basis 2D affine transformation matrix `[a, b, c, d, tx, ty]`:
///
/// `x' = a * x + c * y + tx`
/// `y' = b * x + d * y + ty`
///
/// Used both to compose parent-to-child [`UiRenderTransform`] chains into `world_matrix_2d` and
/// to pull screen-space pointers back into local un-rotated element coordinates via `inv_world_matrix_2d`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AffineMatrix2D {
    /// Column 0 X scale/rotation (`m00`).
    pub a: f32,
    /// Column 0 Y skew/rotation (`m10`).
    pub b: f32,
    /// Column 1 X skew/rotation (`m01`).
    pub c: f32,
    /// Column 1 Y scale/rotation (`m11`).
    pub d: f32,
    /// X translation in logical pixels.
    pub tx: f32,
    /// Y translation in logical pixels.
    pub ty: f32,
}

impl Default for AffineMatrix2D {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl AffineMatrix2D {
    /// Identity 2D affine matrix (`I`).
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    /// Constructs a pure translation affine matrix.
    #[must_use]
    pub const fn from_translation(tx: f32, ty: f32) -> Self {
        Self {
            a: 1.0,
            b: 0.0,
            c: 0.0,
            d: 1.0,
            tx,
            ty,
        }
    }

    /// Builds a 2D affine matrix from a [`UiRenderTransform`] pivoted inside `bounds`.
    ///
    /// Order matches CSS/UMG post-layout render transform:
    /// `T(pivot_px + translation) * R(rotation_deg) * Shear(shear_deg) * S(scale) * T(-pivot_px)`.
    #[must_use]
    pub fn from_render_transform(bounds: UiRect, transform: UiRenderTransform) -> Self {
        let px = bounds.min_x + bounds.width() * clean_finite(transform.pivot[0], 0.5);
        let py = bounds.min_y + bounds.height() * clean_finite(transform.pivot[1], 0.5);
        let tx = clean_finite(transform.translation[0], 0.0);
        let ty = clean_finite(transform.translation[1], 0.0);
        let sx = clean_finite(transform.scale[0], 1.0);
        let sy = clean_finite(transform.scale[1], 1.0);
        let rot_rad = clean_finite(transform.rotation_deg, 0.0).to_radians();
        let shx = clean_finite(transform.shear[0], 0.0)
            .clamp(-85.0, 85.0)
            .to_radians()
            .tan();
        let shy = clean_finite(transform.shear[1], 0.0)
            .clamp(-85.0, 85.0)
            .to_radians()
            .tan();

        let (sin_r, cos_r) = rot_rad.sin_cos();

        // Linear part M = R * Shear * Scale:
        // Shear = [1, tan(shx); tan(shy), 1]
        // Linear = R * [sx, shx * sy; shy * sx, sy]
        let l00 = sx * (cos_r - sin_r * shy);
        let l10 = sx * (sin_r + cos_r * shy);
        let l01 = sy * (cos_r * shx - sin_r);
        let l11 = sy * (sin_r * shx + cos_r);

        // Full affine: v' = Linear * (v - pivot) + pivot + translation
        let full_tx = px + tx - (l00 * px + l01 * py);
        let full_ty = py + ty - (l10 * px + l11 * py);

        Self {
            a: l00,
            b: l10,
            c: l01,
            d: l11,
            tx: full_tx,
            ty: full_ty,
        }
    }

    /// Composes `self * rhs` (`self` applied after `rhs`).
    #[must_use]
    pub fn compose(self, rhs: Self) -> Self {
        Self {
            a: self.a * rhs.a + self.c * rhs.b,
            b: self.b * rhs.a + self.d * rhs.b,
            c: self.a * rhs.c + self.c * rhs.d,
            d: self.b * rhs.c + self.d * rhs.d,
            tx: self.a * rhs.tx + self.c * rhs.ty + self.tx,
            ty: self.b * rhs.tx + self.d * rhs.ty + self.ty,
        }
    }

    /// Transforms a 2D point `[x, y]`, returning non-finite fallback if any input is non-finite.
    #[must_use]
    pub fn transform_point(self, pt: [f32; 2]) -> [f32; 2] {
        [
            self.a * pt[0] + self.c * pt[1] + self.tx,
            self.b * pt[0] + self.d * pt[1] + self.ty,
        ]
    }

    /// Computes the exact inverse matrix, returning `None` when degenerate (`|det| <= 1e-7` or
    /// non-finite entries).
    #[must_use]
    pub fn try_inverse(self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if !det.is_finite() || det.abs() <= DETERMINANT_EPSILON {
            return None;
        }
        let inv_det = 1.0 / det;
        let a = self.d * inv_det;
        let b = -self.b * inv_det;
        let c = -self.c * inv_det;
        let d = self.a * inv_det;
        let tx = -(a * self.tx + c * self.ty);
        let ty = -(b * self.tx + d * self.ty);

        if [a, b, c, d, tx, ty].into_iter().all(f32::is_finite) {
            Some(Self { a, b, c, d, tx, ty })
        } else {
            None
        }
    }
}

/// Forward and inverse hierarchical 2D affine transforms cached per solved UI entity.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ResolvedHitTransform {
    /// Combined ancestor-to-node 2D affine transform mapping local coordinates to screen space.
    pub world_matrix_2d: AffineMatrix2D,
    /// Exact inverse matrix pulling screen-space pointers back into un-rotated local coordinates.
    pub inv_world_matrix_2d: Option<AffineMatrix2D>,
}

/// Computes parent-to-child hierarchical `world_matrix_2d` and `inv_world_matrix_2d` across all
/// nodes inside `layout` in a single pre-order pass.
#[must_use]
pub fn compute_hierarchy_transforms_2d(
    layout: &SolvedCanvasLayout,
) -> BTreeMap<Entity, ResolvedHitTransform> {
    let mut map = BTreeMap::new();
    for &entity in layout.ordered_entities() {
        let Some(node) = layout.get(entity) else {
            continue;
        };
        let parent_world = node
            .parent
            .and_then(|p| {
                map.get(&p)
                    .map(|t: &ResolvedHitTransform| t.world_matrix_2d)
            })
            .unwrap_or(AffineMatrix2D::IDENTITY);
        let local = AffineMatrix2D::from_render_transform(node.rect, node.render_transform);
        let world_matrix_2d = parent_world.compose(local);
        let inv_world_matrix_2d = world_matrix_2d.try_inverse();
        map.insert(
            entity,
            ResolvedHitTransform {
                world_matrix_2d,
                inv_world_matrix_2d,
            },
        );
    }
    map
}

/// 3D world-space or XR controller ray tested against a `WorldSpace` UI canvas quad.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldSpaceRay {
    /// Ray origin `[x, y, z]` in world meters.
    pub origin: [f32; 3],
    /// Ray direction vector `[x, y, z]` (normalized internally before intersection).
    pub direction: [f32; 3],
    /// Maximum raycast range in world meters (`> 0.0`).
    pub max_distance: f32,
}

/// 3D plane descriptor of a `WorldSpace` UI canvas mapping world intersections into `[0..width,
/// 0..height]` logical canvas pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldSpaceCanvasPlane {
    /// Top-left `(0, 0)` corner of the UI canvas quad in 3D world meters.
    pub top_left_world: [f32; 3],
    /// Unit right tangent vector (`+X` UI pixel direction) in world space.
    pub right_axis: [f32; 3],
    /// Unit down tangent vector (`+Y` UI pixel direction) in world space.
    pub down_axis: [f32; 3],
    /// Logical UI pixels per 1.0 world meter (e.g., `100.0`).
    pub pixels_per_unit: f32,
    /// Canvas logical dimensions `[width, height]` in UI pixels.
    pub canvas_size_px: [f32; 2],
    /// When `false`, rays hitting the back face of the quad are rejected cleanly.
    pub double_sided: bool,
}

/// Successful intersection of a [`WorldSpaceRay`] against a [`WorldSpaceCanvasPlane`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WorldSpaceRayHit {
    /// Projected 2D logical canvas pixel coordinates `[x, y]` ready for UI hit-testing.
    pub canvas_px: [f32; 2],
    /// Distance from ray origin to the canvas plane intersection in world meters.
    pub distance_m: f32,
}

/// Intersects a 3D world/XR ray with a [`WorldSpaceCanvasPlane`], returning the projected 2D UI
/// canvas coordinates `[x, y]` when within distance and quad bounds.
///
/// Returns `None` safely on non-finite vectors, parallel rays, behind-ray hits, or backface rays
/// when `plane.double_sided == false`.
#[must_use]
pub fn project_world_ray_to_canvas_px(
    ray: &WorldSpaceRay,
    plane: &WorldSpaceCanvasPlane,
) -> Option<WorldSpaceRayHit> {
    if !ray.max_distance.is_finite()
        || ray.max_distance <= 0.0
        || !plane.pixels_per_unit.is_finite()
        || plane.pixels_per_unit <= 0.0
        || !plane.canvas_size_px[0].is_finite()
        || !plane.canvas_size_px[1].is_finite()
        || plane.canvas_size_px[0] <= 0.0
        || plane.canvas_size_px[1] <= 0.0
    {
        return None;
    }

    let origin = Vec3::from_array(ray.origin);
    let raw_dir = Vec3::from_array(ray.direction);
    let top_left = Vec3::from_array(plane.top_left_world);
    let right_raw = Vec3::from_array(plane.right_axis);
    let down_raw = Vec3::from_array(plane.down_axis);

    if !origin.is_finite()
        || !raw_dir.is_finite()
        || !top_left.is_finite()
        || !right_raw.is_finite()
        || !down_raw.is_finite()
    {
        return None;
    }

    let dir = raw_dir.try_normalize()?;
    let right = right_raw.try_normalize()?;
    let down = down_raw.try_normalize()?;
    let normal = right.cross(down).try_normalize()?;

    let denom = dir.dot(normal);
    if denom.abs() <= DETERMINANT_EPSILON {
        return None;
    }
    if !plane.double_sided && denom > 0.0 {
        // Outward normal (right x down) faces front viewer, so front-facing rays satisfy dir.dot(normal) < 0.
        return None;
    }

    let t = (top_left - origin).dot(normal) / denom;
    if !t.is_finite() || t < 0.0 || t > ray.max_distance {
        return None;
    }

    let hit_world = origin + dir * t;
    let delta = hit_world - top_left;
    let px_x = delta.dot(right) * plane.pixels_per_unit;
    let px_y = delta.dot(down) * plane.pixels_per_unit;

    if px_x < 0.0 || px_y < 0.0 || px_x > plane.canvas_size_px[0] || px_y > plane.canvas_size_px[1]
    {
        return None;
    }

    Some(WorldSpaceRayHit {
        canvas_px: [px_x, px_y],
        distance_m: t,
    })
}

/// Optional dependencies supplied to [`hit_test_advanced`] for rotated, layer-gated, and
/// CPU-alpha-masked pointer hit testing.
#[derive(Default)]
pub struct UiAdvancedHitContext<'a> {
    /// Target local player slot evaluated for per-player modal blocking layers.
    pub player: LocalPlayerId,
    /// Optional presentation layer stack gating pointer hits behind modals/menus.
    pub layers: Option<&'a UiLayerStack>,
    /// Optional precomputed inverse 2D affine matrices (`compute_hierarchy_transforms_2d`).
    pub transforms: Option<&'a BTreeMap<Entity, ResolvedHitTransform>>,
    /// Optional opt-in CPU-baked 1-bit alpha hit masks (strictly zero GPU readback).
    pub alpha_masks: Option<&'a CpuAlphaHitMaskRegistry>,
    /// Mapping from `UiImage::sprite_id` (`u64`) to its texture `AssetGuid` inside `alpha_masks`.
    pub sprite_asset_guids: Option<&'a BTreeMap<u64, AssetGuid>>,
}

/// Candidate probe record produced by [`hit_test_advanced`] explaining why each node won or lost.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiAdvancedHitProbe {
    /// Evaluated ECS entity ID.
    pub entity: Entity,
    /// Effective local pointer coordinates `[x, y]` after multiplying by `inv_world_matrix_2d`.
    pub local_pointer: Option<[f32; 2]>,
    /// `true` when this entity absorbed the pointer hit.
    pub matched: bool,
    /// Rejection cause when [`Self::matched`] is `false`.
    pub rejection: Option<UiHitTestRejectReason>,
}

/// Outcome returned by [`hit_test_advanced`].
#[derive(Debug, Clone, Default)]
pub struct UiAdvancedHitOutcome {
    /// Winning frontmost entity containing the pointer, if any.
    pub hit_entity: Option<Entity>,
    /// Pointer coordinates transformed into [`Self::hit_entity`]'s un-rotated local canvas space.
    pub local_pointer: Option<[f32; 2]>,
    /// Ordered front-to-back diagnostic probes for inspected candidates.
    pub probes: Vec<UiAdvancedHitProbe>,
}

/// Evaluates front-to-back pointer hit-testing over `layout` with:
/// - `UiLayerStack` modal/menu blocking occlusion,
/// - `UiCanvasGroup::blocks_raycasts`,
/// - hierarchical `inv_world_matrix_2d` inverse affine transforms for rotated/scaled widgets,
/// - `hit_test_padding` bounds expansion, and
/// - opt-in CPU-cached `alpha_hit_test_threshold` sampling (`CpuAlphaHitMaskRegistry`).
#[must_use]
pub fn hit_test_advanced(
    world: &World,
    layout: &SolvedCanvasLayout,
    pointer: [f32; 2],
    ctx: &UiAdvancedHitContext<'_>,
) -> UiAdvancedHitOutcome {
    let mut outcome = UiAdvancedHitOutcome::default();
    if !pointer[0].is_finite() || !pointer[1].is_finite() {
        return outcome;
    }

    let mut candidates: Vec<(i32, usize, Entity)> = layout
        .ordered_entities()
        .iter()
        .enumerate()
        .map(|(order_idx, &entity)| {
            let z_index = world
                .get_copied::<UiElement>(entity)
                .map_or(0, |e| e.z_index);
            (z_index, order_idx, entity)
        })
        .collect();

    candidates.sort_by(|a, b| match b.0.cmp(&a.0) {
        Ordering::Equal => b.1.cmp(&a.1),
        other => other,
    });

    for (_z_index, _order, entity) in candidates {
        if let Some(layers) = ctx.layers
            && !layers.is_entity_unblocked_for_player(world, ctx.player, entity)
        {
            continue;
        }

        let Some(node) = layout.get(entity) else {
            continue;
        };
        let Ok(elem) = world.get_copied::<UiElement>(entity) else {
            continue;
        };

        if !node.visible {
            outcome.probes.push(UiAdvancedHitProbe {
                entity,
                local_pointer: None,
                matched: false,
                rejection: Some(UiHitTestRejectReason::Invisible),
            });
            continue;
        }
        if !elem.raycast_target || !group_blocks_raycasts(world, entity) {
            outcome.probes.push(UiAdvancedHitProbe {
                entity,
                local_pointer: None,
                matched: false,
                rejection: Some(UiHitTestRejectReason::RaycastDisabled),
            });
            continue;
        }

        let local_ptr = if let Some(xforms) = ctx.transforms {
            if let Some(xform) = xforms.get(&entity) {
                let Some(inv) = xform.inv_world_matrix_2d else {
                    outcome.probes.push(UiAdvancedHitProbe {
                        entity,
                        local_pointer: None,
                        matched: false,
                        rejection: Some(UiHitTestRejectReason::NonFiniteOrCollapsedBounds),
                    });
                    continue;
                };
                inv.transform_point(pointer)
            } else {
                pointer
            }
        } else {
            pointer
        };

        if !local_ptr[0].is_finite()
            || !local_ptr[1].is_finite()
            || node.hit_test_rect.width() <= 0.0
            || node.hit_test_rect.height() <= 0.0
        {
            outcome.probes.push(UiAdvancedHitProbe {
                entity,
                local_pointer: Some(local_ptr),
                matched: false,
                rejection: Some(UiHitTestRejectReason::NonFiniteOrCollapsedBounds),
            });
            continue;
        }

        if !node.hit_test_rect.contains(local_ptr) {
            outcome.probes.push(UiAdvancedHitProbe {
                entity,
                local_pointer: Some(local_ptr),
                matched: false,
                rejection: Some(UiHitTestRejectReason::OutsideBounds),
            });
            continue;
        }

        if !passes_cpu_alpha_mask(
            world,
            entity,
            elem.alpha_hit_test_threshold,
            node.rect,
            local_ptr,
            ctx,
        ) {
            outcome.probes.push(UiAdvancedHitProbe {
                entity,
                local_pointer: Some(local_ptr),
                matched: false,
                rejection: Some(UiHitTestRejectReason::OutsideBounds),
            });
            continue;
        }

        outcome.probes.push(UiAdvancedHitProbe {
            entity,
            local_pointer: Some(local_ptr),
            matched: true,
            rejection: None,
        });
        outcome.hit_entity = Some(entity);
        outcome.local_pointer = Some(local_ptr);
        return outcome;
    }

    outcome
}

fn group_blocks_raycasts(world: &World, entity: Entity) -> bool {
    let mut cursor = Some(entity);
    let mut steps = 0_usize;
    while let Some(curr) = cursor {
        if let Ok(group) = world.get_copied::<UiCanvasGroup>(curr) {
            if !group.blocks_raycasts {
                return false;
            }
            if group.ignore_parent_groups {
                break;
            }
        }
        steps += 1;
        if steps >= MAX_GROUP_DEPTH {
            break;
        }
        cursor = world.get_copied::<Parent>(curr).ok().map(|p| p.0);
    }
    true
}

fn passes_cpu_alpha_mask(
    world: &World,
    entity: Entity,
    threshold: Option<f32>,
    visual_rect: UiRect,
    local_ptr: [f32; 2],
    ctx: &UiAdvancedHitContext<'_>,
) -> bool {
    let Some(t) = threshold else {
        return true;
    };
    if !t.is_finite() {
        return false;
    }
    let (Some(masks), Some(guids)) = (ctx.alpha_masks, ctx.sprite_asset_guids) else {
        return true;
    };
    let Ok(image) = world.get_copied::<UiImage>(entity) else {
        return true;
    };
    let Some(sprite_id) = image.sprite_id else {
        return true;
    };
    let Some(&asset_guid) = guids.get(&sprite_id) else {
        return true;
    };
    let w = visual_rect.width();
    let h = visual_rect.height();
    if w <= 0.0 || h <= 0.0 {
        return false;
    }
    let rx = ((local_ptr[0] - visual_rect.min_x) / w).clamp(0.0, 1.0);
    let ry = ((local_ptr[1] - visual_rect.min_y) / h).clamp(0.0, 1.0);
    let u = image.uv_rect[0] + rx * (image.uv_rect[2] - image.uv_rect[0]);
    let v = image.uv_rect[1] + ry * (image.uv_rect[3] - image.uv_rect[1]);
    masks.test_hit_or_default(asset_guid, u, v)
}

#[inline]
const fn clean_finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() { v } else { fallback }
}
