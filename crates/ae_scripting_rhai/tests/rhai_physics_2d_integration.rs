// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai 2D physics FIFO queueing, intra-callback write-through shadow reads, and negative
//! boundary integration tests.

use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    Physics2DBodySnapshot, Physics2DReadCache, Physics2DScriptCommand, ScriptManager,
    ScriptTickInputs,
};
use ae_scripting_rhai::RhaiBackend;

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
