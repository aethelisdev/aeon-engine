// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2027 AethelisDEV / Aeon Engine. All rights reserved.

//! Rapier3D `PhysicsHooks` preventing dynamic bodies from sticking to vertical walls.

use rapier3d::prelude::{ContactModificationContext, PhysicsHooks, RigidBody};

/// Maximum `|normal.y|` for a contact normal to be treated as a steep vertical wall (`> 60°`).
const WALL_NORMAL_MAX_Y: f32 = 0.5;

/// Zero-sized `PhysicsHooks` handler that removes tangential friction when a dynamic body
/// contacts a steep vertical static or kinematic wall, while preserving floor, ramp, and
/// dynamic-to-dynamic friction.
#[derive(Debug, Default, Clone, Copy)]
pub struct WallSlideHooks3D;

impl PhysicsHooks for WallSlideHooks3D {
    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        let b1_dyn = context
            .rigid_body1
            .and_then(|h| context.bodies.get(h))
            .is_some_and(RigidBody::is_dynamic);
        let b2_dyn = context
            .rigid_body2
            .and_then(|h| context.bodies.get(h))
            .is_some_and(RigidBody::is_dynamic);
        // Only suppress friction on dynamic-vs-static/kinematic vertical wall pairs so stacked
        // or colliding dynamic bodies retain normal contact friction.
        if b1_dyn == b2_dyn {
            return;
        }
        let Some(rigid) = context.rigid_mut() else {
            return;
        };
        if rigid.normal.length_squared() > 0.1 && rigid.normal.y.abs() < WALL_NORMAL_MAX_Y {
            *rigid.friction = 0.0;
        }
    }
}
