// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Spike 2: Sloped & rotating `PlatformOneWay` solver modification vs collision event suppression.

use std::sync::Mutex;

use glam::Vec2;
use rapier2d::prelude::*;

struct OneWaySpikeHook {
    platform: ColliderHandle,
    allowed_local_n1: Vec2,
    allowed_angle_rad: f32,
}

impl PhysicsHooks for OneWaySpikeHook {
    fn modify_solver_contacts(&self, context: &mut ContactModificationContext) {
        if context.collider1 == self.platform {
            context.update_as_oneway_platform(self.allowed_local_n1, self.allowed_angle_rad);
        } else if context.collider2 == self.platform {
            context.update_as_oneway_platform(-self.allowed_local_n1, self.allowed_angle_rad);
        }
    }
}

struct SpikeEventCollector {
    raw_collision_events: Mutex<Vec<CollisionEvent>>,
}

impl SpikeEventCollector {
    fn new() -> Self {
        Self {
            raw_collision_events: Mutex::new(Vec::new()),
        }
    }

    fn take(&self) -> Vec<CollisionEvent> {
        let mut guard = self.raw_collision_events.lock().expect("mutex poisoned");
        core::mem::take(&mut *guard)
    }
}

impl EventHandler for SpikeEventCollector {
    fn handle_collision_event(
        &self,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        event: CollisionEvent,
        _contact_pair: Option<&ContactPair>,
    ) {
        if let Ok(mut guard) = self.raw_collision_events.lock() {
            guard.push(event);
        }
    }

    fn handle_contact_force_event(
        &self,
        _dt: Real,
        _bodies: &RigidBodySet,
        _colliders: &ColliderSet,
        _contact_pair: &ContactPair,
        _total_force_magnitude: Real,
    ) {
    }

    fn handle_soft_body_tear_event(&self, _soft_bodies: &SoftBodySet, _event: &SoftBodyTearEvent) {}
}

fn has_active_solved_contact(pair: &ContactPair) -> bool {
    pair.manifolds()
        .iter()
        .any(|m| !m.data.solver_contacts.is_empty())
}

#[test]
fn spike2_oneway_tilted_and_rotating_event_suppression() {
    let gravity = Vec2::new(0.0, -9.81);
    let mut rigid_body_set = RigidBodySet::new();
    let mut collider_set = ColliderSet::new();
    let integration_parameters = IntegrationParameters::default();
    let mut physics_pipeline = PhysicsPipeline::new();
    let mut island_manager = IslandManager::new();
    let mut broad_phase = BroadPhaseBvh::new();
    let mut narrow_phase = NarrowPhase::new();
    let mut impulse_joint_set = ImpulseJointSet::new();
    let mut multibody_joint_set = MultibodyJointSet::new();
    let mut soft_body_set = SoftBodySet::new();
    let mut ccd_solver = CCDSolver::new();

    // Tilted + slowly rotating kinematic one-way platform.
    let tilt_rad = 25.0_f32 * core::f32::consts::PI / 180.0_f32;
    let plat_rb = rigid_body_set.insert(
        RigidBodyBuilder::kinematic_velocity_based()
            .translation(Vec2::new(0.0, 0.0))
            .rotation(tilt_rad)
            .angvel(0.25)
            .build(),
    );
    let plat_col = collider_set.insert_with_parent(
        ColliderBuilder::cuboid(3.0, 0.2)
            .active_hooks(ActiveHooks::MODIFY_SOLVER_CONTACTS)
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .build(),
        plat_rb,
        &mut rigid_body_set,
    );

    // Scenario A: Ball rising from BELOW through rotating sloped platform.
    let under_ball_rb = rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(0.0, -1.5))
            .linvel(Vec2::new(0.0, 12.0))
            .build(),
    );
    let under_ball_col = collider_set.insert_with_parent(
        ColliderBuilder::ball(0.25)
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .build(),
        under_ball_rb,
        &mut rigid_body_set,
    );

    // Scenario B: Ball reaching apex (`v_y == 0` -> downward) while inside platform volume!
    // Must stay forbidden and NOT pop upward.
    let apex_ball_rb = rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(1.0, -0.7))
            .linvel(Vec2::new(0.0, 3.6))
            .build(),
    );
    let apex_ball_col = collider_set.insert_with_parent(
        ColliderBuilder::ball(0.25)
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .build(),
        apex_ball_rb,
        &mut rigid_body_set,
    );

    let hooks = OneWaySpikeHook {
        platform: plat_col,
        allowed_local_n1: Vec2::new(0.0, 1.0),
        allowed_angle_rad: 60.0_f32 * core::f32::consts::PI / 180.0_f32,
    };
    let collector = SpikeEventCollector::new();

    for _ in 0..45 {
        physics_pipeline.step(
            gravity,
            &integration_parameters,
            &mut island_manager,
            &mut broad_phase,
            &mut narrow_phase,
            &mut rigid_body_set,
            &mut collider_set,
            &mut impulse_joint_set,
            &mut multibody_joint_set,
            &mut soft_body_set,
            &mut ccd_solver,
            &hooks,
            &collector,
        );
        assert!(
            !narrow_phase
                .contact_pair(plat_col, under_ball_col)
                .is_some_and(has_active_solved_contact),
            "passing upward must keep solver_contacts empty"
        );
        assert!(
            !narrow_phase
                .contact_pair(plat_col, apex_ball_col)
                .is_some_and(has_active_solved_contact),
            "apex reversal inside platform must stay forbidden"
        );
    }

    // Verify empirical finding: `update_as_oneway_platform` clearing `solver_contacts`
    // suppresses Rapier `CollisionEvent::Started` automatically on pass-through & apex reversal!
    let pass_events = collector.take();
    assert!(
        pass_events.is_empty(),
        "clearing solver_contacts via update_as_oneway_platform suppressed events completely: {pass_events:?}"
    );

    let under_pos = rigid_body_set
        .get(under_ball_rb)
        .expect("under")
        .translation();
    let apex_pos = rigid_body_set
        .get(apex_ball_rb)
        .expect("apex")
        .translation();
    assert!(
        under_pos.y > 0.8,
        "fast rising ball must clear platform, y={}",
        under_pos.y
    );
    assert!(
        apex_pos.y < -0.5,
        "apex-in-platform ball must fall back below platform without popping up, y={}",
        apex_pos.y
    );

    // Scenario C: Ball dropped from ABOVE lands and rests on tilted rotating surface, emitting Started event.
    let top_ball_rb = rigid_body_set.insert(
        RigidBodyBuilder::dynamic()
            .translation(Vec2::new(0.0, 2.0))
            .build(),
    );
    let top_ball_col = collider_set.insert_with_parent(
        ColliderBuilder::ball(0.25)
            .active_events(ActiveEvents::COLLISION_EVENTS)
            .build(),
        top_ball_rb,
        &mut rigid_body_set,
    );

    let mut top_landed = false;
    for _ in 0..45 {
        physics_pipeline.step(
            gravity,
            &integration_parameters,
            &mut island_manager,
            &mut broad_phase,
            &mut narrow_phase,
            &mut rigid_body_set,
            &mut collider_set,
            &mut impulse_joint_set,
            &mut multibody_joint_set,
            &mut soft_body_set,
            &mut ccd_solver,
            &hooks,
            &collector,
        );
        if narrow_phase
            .contact_pair(plat_col, top_ball_col)
            .is_some_and(has_active_solved_contact)
        {
            top_landed = true;
        }
    }
    let top_events = collector.take();
    let top_pos = rigid_body_set.get(top_ball_rb).expect("top").translation();
    assert!(
        top_landed && top_pos.y > -0.2 && !top_events.is_empty(),
        "top landing must collide, stay supported, and emit Started event: landed={top_landed}, y={}, events={top_events:?}",
        top_pos.y
    );
}
