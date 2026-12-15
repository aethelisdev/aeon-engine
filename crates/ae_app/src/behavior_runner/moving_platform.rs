// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Moving platform and elevator subsystem with waypoint ping-pong interpolation.
//!
//! Computes platform bounds from actual [`Collider`] and [`Scale`] dimensions and carries
//! any standing character/player passengers rather than hardcoding single-player extents.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    CharacterController, Collider, ColliderShape, MovingPlatform, PlayerTag, Position, Scale,
};

struct MovedPlatformSpan {
    center: [f32; 3],
    half_extents: [f32; 3],
    step: [f32; 3],
}

pub(super) fn resolve_half_extents(scale: Option<&Scale>, col: Option<&Collider>) -> [f32; 3] {
    let (sx, sy, sz) = scale.map_or((1.0, 1.0, 1.0), |s| (s.x.abs(), s.y.abs(), s.z.abs()));
    match col.map(|c| c.shape) {
        Some(ColliderShape::Box { half_extents }) => [
            half_extents[0] * sx,
            half_extents[1] * sy,
            half_extents[2] * sz,
        ],
        Some(ColliderShape::Sphere { radius }) => {
            let r = radius * sx.max(sy).max(sz);
            [r, r, r]
        }
        Some(ColliderShape::Capsule {
            half_height,
            radius,
            ..
        }) => {
            let r = radius * sx.max(sz);
            [r, (half_height + radius) * sy, r]
        }
        _ => [sx * 0.5, sy * 0.5, sz * 0.5],
    }
}

/// Updates waypoint interpolation for moving platforms and translates standing passengers
/// whose positions overlap the platform's top surface bounds.
pub fn update_moving_platforms(world: &mut World, dt: f32, dirty_entities: &mut Vec<Entity>) {
    let mut moved_platforms = Vec::new();

    for (ent, pos, platform, scale_opt, col_opt) in world.query_mut::<(
        Entity,
        &mut Position,
        &mut MovingPlatform,
        Option<&Scale>,
        Option<&Collider>,
    )>() {
        let target = if platform.ping_pong_forward {
            platform.target_position
        } else {
            platform.original_position
        };
        let speed = platform.speed;

        let dx = target[0] - pos.x;
        let dy = target[1] - pos.y;
        let dz = target[2] - pos.z;
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();

        if dist < 0.05 {
            platform.ping_pong_forward = !platform.ping_pong_forward;
            continue;
        }

        let step = (speed * dt).min(dist);
        let inv_dist = 1.0 / dist;
        let step_x = dx * inv_dist * step;
        let step_y = dy * inv_dist * step;
        let step_z = dz * inv_dist * step;

        let prev_center = [pos.x, pos.y, pos.z];
        pos.x += step_x;
        pos.y += step_y;
        pos.z += step_z;
        dirty_entities.push(ent);

        moved_platforms.push(MovedPlatformSpan {
            center: prev_center,
            half_extents: resolve_half_extents(scale_opt, col_opt),
            step: [step_x, step_y, step_z],
        });
    }

    if moved_platforms.is_empty() {
        return;
    }

    for (ent, pos, kcc_opt, player_opt) in world.query_mut::<(
        Entity,
        &mut Position,
        Option<&CharacterController>,
        Option<&PlayerTag>,
    )>() {
        if kcc_opt.is_none() && player_opt.is_none() {
            continue;
        }
        for plat in &moved_platforms {
            let on_xz = (pos.x - plat.center[0]).abs() <= plat.half_extents[0] + 0.35
                && (pos.z - plat.center[2]).abs() <= plat.half_extents[2] + 0.35;
            let on_y = pos.y >= plat.center[1] - 0.25
                && pos.y <= plat.center[1] + plat.half_extents[1] + 0.5;
            if on_xz && on_y {
                pos.x += plat.step[0];
                pos.y += plat.step[1];
                pos.z += plat.step[2];
                dirty_entities.push(ent);
                break;
            }
        }
    }
}
