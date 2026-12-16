// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai 2D physics FIFO queueing, intra-callback write-through shadow reads, and negative
//! boundary integration tests.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{
    Collider2D, CollisionManifoldEvent2D, CollisionStay2D, ContactPoint2D, JointBroken2D,
    PairEvent2D, ScriptAttachment, ScriptLanguageKind, ScriptStack, TriggerStay2D,
};
use ae_scripting::{
    Physics2DBodySnapshot, Physics2DOverlapHit, Physics2DQueryBackend, Physics2DQueryFilter,
    Physics2DRayHit, Physics2DReadCache, Physics2DScriptCommand, ScriptManager, ScriptTickInputs,
};
use ae_scripting_rhai::RhaiBackend;
use std::sync::Arc;

#[test]
fn test_rhai_physics_2d_fifo_write_through_shadow_and_negative_rejection() {
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/p2d_shadow.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ent = world.spawn((stack,));
    let bits = ent.to_bits().get();

    let mut cache = Physics2DReadCache::new();
    cache.insert_snapshot(
        bits,
        Physics2DBodySnapshot {
            position: [0.0, 0.0],
            angle_rad: 0.0,
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
            is_sleeping: true,
            simulated: true,
            gravity_scale: 1.0,
            has_rigid_body: true,
            is_grounded: true,
            ceiling_blocked: false,
            time_since_grounded: 0.0,
            target_joint_anchor: Some([1.0, 1.0]),
            reaction_force: [0.0, 12.0],
            reaction_torque: 0.5,
        },
    );
    manager.extensions_mut().insert(cache);

    let src = br#"
fn on_fixed_update(e, dt) {
    set_velocity_2d(e, 6.0, -3.0, 1.25);
    let v = get_velocity_2d(e);
    let ang = get_angular_velocity_2d(e);
    let slp0 = is_sleeping_2d(e);

    move_position_2d(e, 14.0, 7.0);
    let p = get_position_2d(e);

    set_target_joint_2d(e, 9.0, 4.0);
    let tj = get_target_joint_2d(e);

    sleep_2d(e);
    let slp1 = is_sleeping_2d(e);
    let v_after_sleep = get_velocity_2d(e);

    wake_up_2d(e);
    let slp2 = is_sleeping_2d(e);

    let g = is_grounded_2d(e);
    let rxn = get_joint_reaction_2d(e);
    log_info("P2D:" + v.x + "," + v.y + "," + ang + "|" + slp0 + "," + slp1 + "," + slp2 + "|" + p.x + "," + p.y + "|" + tj.x + "," + tj.y + "|" + v_after_sleep.x + "|" + g + "|" + rxn.y);
}
"#;

    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/p2d_shadow.rhai").then(|| src.to_vec())
    };
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        &mut loader,
        1.0 / 60.0,
    );
    manager.step_fixed_update(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        1.0 / 60.0,
    );

    let logs = manager.drain_logs();
    assert_eq!(logs.len(), 1);
    assert_eq!(
        logs[0].message,
        "P2D:6.0,-3.0,1.25|false,true,false|14.0,7.0|9.0,4.0|0.0|true|12.0"
    );

    let cmds = manager.drain_extension_commands::<Physics2DScriptCommand>();
    assert_eq!(
        cmds,
        vec![
            Physics2DScriptCommand::SetVelocity2D {
                entity_bits: bits,
                linear: [6.0, -3.0],
                angular: 1.25,
            },
            Physics2DScriptCommand::MovePosition2D {
                entity_bits: bits,
                position: [14.0, 7.0],
            },
            Physics2DScriptCommand::SetTargetJoint2D {
                entity_bits: bits,
                slot_token: 0,
                target: [9.0, 4.0],
            },
            Physics2DScriptCommand::Sleep2D { entity_bits: bits },
            Physics2DScriptCommand::WakeUp2D { entity_bits: bits },
        ]
    );
}

#[test]
fn test_rhai_physics_2d_rejects_nan_inputs_cleanly() {
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        2,
        "Scripts/p2d_nan.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ent = world.spawn((stack,));

    let src = br#"
fn on_update(e, dt) {
    let nan = 0.0 / 0.0;
    set_velocity_2d(e, nan, 1.0, 0.0);
}
"#;
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/p2d_nan.rhai").then(|| src.to_vec())
    };
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        &mut loader,
        1.0 / 60.0,
    );
    assert!(
        manager
            .drain_extension_commands::<Physics2DScriptCommand>()
            .is_empty()
    );
    let logs = manager.drain_logs();
    assert!(
        !logs.is_empty(),
        "non-finite input must fault cleanly without panicking"
    );
    let _ = ent;
}

struct DenseOverlapBackend {
    count: u64,
}

impl Physics2DQueryBackend for DenseOverlapBackend {
    fn raycast_2d(
        &self,
        _: [f32; 2],
        _: [f32; 2],
        _: f32,
        _: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        None
    }

    fn linecast_2d(
        &self,
        _: [f32; 2],
        _: [f32; 2],
        _: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        None
    }

    fn circle_cast_2d(
        &self,
        _: [f32; 2],
        _: f32,
        _: [f32; 2],
        _: f32,
        _: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        None
    }

    fn box_cast_2d(
        &self,
        _: [f32; 2],
        _: [f32; 2],
        _: f32,
        _: [f32; 2],
        _: f32,
        _: Physics2DQueryFilter,
    ) -> Option<Physics2DRayHit> {
        None
    }

    fn overlap_point_2d(&self, _: [f32; 2], _: Physics2DQueryFilter) -> Vec<Physics2DOverlapHit> {
        self.all()
    }

    fn overlap_circle_2d(
        &self,
        _: [f32; 2],
        _: f32,
        _: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.all()
    }

    fn overlap_box_2d(
        &self,
        _: [f32; 2],
        _: [f32; 2],
        _: f32,
        _: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.all()
    }

    fn overlap_capsule_2d(
        &self,
        _: [f32; 2],
        _: [f32; 2],
        _: f32,
        _: Physics2DQueryFilter,
    ) -> Vec<Physics2DOverlapHit> {
        self.all()
    }

    fn closest_point_2d(&self, _: u64, _: [f32; 2]) -> Option<[f32; 2]> {
        None
    }

    fn distance_2d(&self, _: u64, _: u64) -> Option<f32> {
        None
    }

    fn is_touching_2d(&self, _: u64, _: u64) -> bool {
        false
    }
}

impl DenseOverlapBackend {
    fn all(&self) -> Vec<Physics2DOverlapHit> {
        (1..=self.count)
            .rev()
            .map(|id| Physics2DOverlapHit {
                collider_entity_bits: id,
                body_entity_bits: Some(id),
                is_sensor: false,
            })
            .collect()
    }
}

#[test]
fn test_rhai_overlap_telemetry_cap_reset_and_all_four_shapes() {
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/ov_cap.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let _ent = world.spawn((stack,));

    let mut cache = Physics2DReadCache::new();
    cache.set_query_backend(Some(Arc::new(DenseOverlapBackend { count: 75 })));
    manager.extensions_mut().insert(cache);

    let src = br#"
fn on_update(e, dt) {
    let modes = "" + QUERY_SOLIDS_ONLY + ":" + QUERY_ALL + ":" + QUERY_SENSORS_ONLY;
    let b = overlap_box_2d(0.0, 0.0, 2.0, 2.0, 0.0, -1, QUERY_ALL);
    let tot_box = overlap_last_total_count();
    let trunc_box = overlap_last_truncated();
    let c = overlap_capsule_2d(0.0, 0.0, 1.0, 0.0, 0.5, -1, QUERY_ALL);
    // Invalid radius MUST reset telemetry to (0, false) before failing validation.
    let bad = overlap_circle_2d(0.0, 0.0, -2.0, -1, QUERY_ALL);
    let tot_after_bad = overlap_last_total_count();
    let trunc_after_bad = overlap_last_truncated();
    log_info("OV:" + modes + "|" + b.len() + "," + tot_box + "," + trunc_box + "," + b[0].bits() + "|" + c.len() + "|" + bad.len() + "," + tot_after_bad + "," + trunc_after_bad);
}
"#;
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/ov_cap.rhai").then(|| src.to_vec())
    };
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        &mut loader,
        1.0 / 60.0,
    );

    let logs = manager.drain_logs();
    assert!(
        logs.iter()
            .any(|l| l.message == "OV:0:1:2|64,75,true,1|64|0,0,false"),
        "expected RHAI_OVERLAP_CAP=64, sorted bits[0]=1, total=75, reset on invalid input; got {logs:?}"
    );
}

#[test]
fn test_rhai_dynamic_joints_strict_opts_map_stay_hooks_and_joint_broken() {
    let mut manager = ScriptManager::new();
    manager.register_backend(Box::new(RhaiBackend::new()));

    let mut world = World::new();
    let mut stack = ScriptStack::new();
    stack.push(ScriptAttachment::new(
        1,
        "Scripts/dyn_joints.rhai",
        ScriptLanguageKind::Rhai,
    ));
    let ent = world.spawn((Collider2D::default(), stack));
    let other = world.spawn((Collider2D::default(),));
    let bits = ent.to_bits().get();
    let other_bits = other.to_bits().get();

    let mut cache = Physics2DReadCache::new();
    cache.insert_snapshot(
        bits,
        Physics2DBodySnapshot {
            has_rigid_body: true,
            ..Physics2DBodySnapshot::default()
        },
    );
    cache.insert_snapshot(
        other_bits,
        Physics2DBodySnapshot {
            has_rigid_body: true,
            ..Physics2DBodySnapshot::default()
        },
    );
    cache.insert_collider_enabled(bits, true);
    manager.extensions_mut().insert(cache);

    let src = br#"
let stay_col = 0;
let stay_trig = 0;
let broken_tok = 0;

fn on_collision_stay(e, other, normal, impulse) { stay_col += 1; }
fn on_trigger_stay(e, other) { stay_trig += 1; }
fn on_joint_broken_2d(e, connected, slot_id, pf, pt) { broken_tok = slot_id; }

fn on_fixed_update(e, dt) {
    // Unknown option key (`lower_rd` typo) MUST fail strictly returning 0 + error log!
    let typo_tok = attach_joint_2d(e, e, #{ kind: "revolute", lower_rd: -1.0 });
    let neg_bf = attach_joint_2d(e, 0, #{ kind: "fixed", break_force: -10.0 });
    let tok = attach_joint_2d(e, 0, #{ kind: "revolute", break_force: 100.0, enable_motor: true, motor_speed: 3.0, max_motor_torque: 20.0 });
    let alive0 = is_joint_2d_alive(e, tok);
    set_joint_motor_2d(e, tok, true, 5.0, 25.0);
    set_collider_2d_enabled(e, false);
    let col0 = get_collider_2d_enabled(e);
    detach_joint_2d(e, tok);
    let alive1 = is_joint_2d_alive(e, tok);
    log_info("DJ:" + typo_tok + "," + neg_bf + "," + (tok > 0) + "," + alive0 + "," + alive1 + "," + col0 + "," + stay_col + "," + stay_trig + "," + broken_tok);
}
"#;
    let mut bus = DynamicEventBus::new();
    let mut loader = |p: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (p == "Scripts/dyn_joints.rhai").then(|| src.to_vec())
    };
    manager.step_variable_frame(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        &mut loader,
        1.0 / 60.0,
    );

    let mut manifold = CollisionManifoldEvent2D::new(ent, Some(ent), other, Some(other));
    manifold.push_contact(ContactPoint2D {
        point: [0.5, 0.0],
        normal: [0.0, 1.0],
        relative_velocity: [0.0, 0.0],
        normal_impulse: 2.0,
        tangent_impulse: 0.0,
        separation: 0.0,
    });
    bus.send(CollisionStay2D(manifold));
    bus.send(TriggerStay2D(PairEvent2D {
        collider_a: ent,
        body_a: Some(ent),
        collider_b: other,
        body_b: Some(other),
    }));
    bus.send(JointBroken2D {
        joint_entity: ent,
        body_a: ent,
        body_b: Some(other),
        peak_force: 120.0,
        peak_torque: 0.0,
        dynamic_joint_id: Some(555),
    });
    manager.queue_physics_events_from_bus(&bus);
    manager.step_fixed_update(
        &mut ScriptTickInputs {
            world: &mut world,
            physics: None,
            input: None,
            event_bus: &mut bus,
            platform: None,
        },
        1.0 / 60.0,
    );

    let logs = manager.drain_logs();
    assert!(
        logs.iter()
            .any(|l| l.message.contains("lower_rd")
                && l.level == ae_scripting::ScriptLogLevel::Error),
        "unknown opts_map key must emit explicit ScriptLogLevel::Error naming the key: {logs:?}"
    );
    assert!(
        logs.iter()
            .any(|l| l.message == "DJ:0,0,true,true,false,false,1,1,555"),
        "expected dynamic joint shadow + stay/broken callbacks, got {logs:?}"
    );

    let cmds = manager.drain_extension_commands::<Physics2DScriptCommand>();
    assert!(cmds.iter().any(|c| matches!(
        c,
        Physics2DScriptCommand::SetColliderEnabled2D { entity_bits, enabled: false } if *entity_bits == bits
    )));
    assert!(cmds.iter().any(|c| matches!(
        c,
        Physics2DScriptCommand::AttachDynamicJoint2D { owner_bits, .. } if *owner_bits == bits
    )));
    assert!(cmds.iter().any(|c| matches!(
        c,
        Physics2DScriptCommand::DetachDynamicJoint2D { owner_bits, .. } if *owner_bits == bits
    )));
}
