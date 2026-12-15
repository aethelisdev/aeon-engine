// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests verifying FIFO queueing, write-through shadow overlays, and negative bounds on `physics_2d`.

use super::types::{
    Physics2DBodySnapshot, Physics2DReadCache, Physics2DScriptCommand, Physics2DWriteShadow,
    resolve_body_snapshot,
};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue, ExtensionReadRegistry};
use crate::host_bridge::{
    PlayerLookupCache, ScriptDirectOutput, ScriptPropertyLookup, ScriptReadView,
};
use crate::scheduler::HostScheduler;
use crate::symbols::SymbolInterner;
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::ScriptPropertyValue;

struct DummyPropLookup;
impl ScriptPropertyLookup for DummyPropLookup {
    fn get_script_property(
        &self,
        _entity_bits: u64,
        _prop_name: &str,
    ) -> Option<ScriptPropertyValue> {
        None
    }
}

#[test]
fn test_write_through_shadow_same_frame_consistency() {
    let mut world = World::new();
    let e = world.spawn(());
    let bits = e.to_bits().get();

    let mut cache = Physics2DReadCache::new();
    cache.insert_snapshot(
        bits,
        Physics2DBodySnapshot {
            position: [1.0, 2.0],
            angle_rad: 0.25,
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
            is_sleeping: true,
            simulated: true,
            is_grounded: true,
            ceiling_blocked: false,
            time_since_grounded: 0.0,
            target_joint_anchor: Some([4.0, 5.0]),
            reaction_force: [0.0, 9.81],
            reaction_torque: 0.0,
        },
    );

    let mut shadow = Physics2DWriteShadow::default();
    let set_vel = Physics2DScriptCommand::SetVelocity2D {
        entity_bits: bits,
        linear: [7.5, -3.0],
        angular: 1.25,
    };
    shadow.record_command(&set_vel);

    let merged = resolve_body_snapshot(bits, Some(&cache), Some(&shadow)).expect("snapshot");
    assert_eq!(merged.linear_velocity, [7.5, -3.0]);
    assert_eq!(merged.angular_velocity, 1.25);
    assert!(
        !merged.is_sleeping,
        "non-zero velocity write must wake shadow"
    );
    assert_eq!(merged.position, [1.0, 2.0]);
    assert!(merged.is_grounded);

    shadow.record_command(&Physics2DScriptCommand::MovePosition2D {
        entity_bits: bits,
        position: [12.0, -4.0],
    });
    shadow.record_command(&Physics2DScriptCommand::SetTargetJoint2D {
        entity_bits: bits,
        target: [9.0, 10.0],
    });
    let after_move = resolve_body_snapshot(bits, Some(&cache), Some(&shadow)).expect("snapshot");
    assert_eq!(after_move.position, [12.0, -4.0]);
    assert_eq!(after_move.target_joint_anchor, Some([9.0, 10.0]));

    shadow.record_command(&Physics2DScriptCommand::Sleep2D { entity_bits: bits });
    let asleep = resolve_body_snapshot(bits, Some(&cache), Some(&shadow)).expect("snapshot");
    assert!(asleep.is_sleeping);
    assert_eq!(asleep.linear_velocity, [0.0, 0.0]);
    assert_eq!(asleep.angular_velocity, 0.0);

    shadow.record_command(&Physics2DScriptCommand::WakeUp2D { entity_bits: bits });
    let awake = resolve_body_snapshot(bits, Some(&cache), Some(&shadow)).expect("snapshot");
    assert!(!awake.is_sleeping);
}

#[test]
fn test_host_context_rejects_nan_and_preserves_fifo_order() {
    let mut world = World::new();
    let e = world.spawn(());
    let bits = e.to_bits().get();

    let mut symbols = SymbolInterner::new();
    let mut scheduler = HostScheduler::default();
    let mut commands = Vec::new();
    let mut ext_commands = ExtensionCommandQueue::new();
    let mut debug_shapes = Vec::new();
    let mut logs = Vec::new();
    let mut pending_calls = Vec::new();
    let mut extensions = ExtensionReadRegistry::new();
    extensions.insert(Physics2DReadCache::new());
    let props = DummyPropLookup;
    let _bus = DynamicEventBus::new();

    let mut ctx = crate::host_bridge::ScriptHostContext::direct(
        ScriptReadView {
            world: &world,
            physics: None,
            input: None,
            properties: &props,
            global_symbols: None,
            extensions: Some(&extensions),
            player_cache: PlayerLookupCache::Uncached,
            delta_time: 1.0 / 60.0,
            fixed_delta_time: 1.0 / 60.0,
            total_time: 0.0,
            frame_count: 1,
            self_entity_bits: bits,
            self_attachment_id: 1,
        },
        ScriptDirectOutput {
            symbols: &mut symbols,
            scheduler: &mut scheduler,
            commands: &mut commands,
            ext_commands: &mut ext_commands,
            debug_shapes: &mut debug_shapes,
            logs: &mut logs,
            pending_calls: &mut pending_calls,
        },
    );

    // Negative cases: invalid entity (0) and non-finite inputs must all be rejected cleanly.
    ctx.p2d_set_velocity(0, [1.0, 2.0], 0.0);
    ctx.p2d_set_velocity(bits, [f32::NAN, 2.0], 0.0);
    ctx.p2d_move_position(bits, [1.0, f32::INFINITY]);
    ctx.p2d_move_rotation(bits, f32::NEG_INFINITY);
    ctx.p2d_step_manual(-0.5);
    assert!(ctx.p2d_get_velocity(0, None).is_none());
    assert!(!ctx.p2d_is_touching(0, bits));

    // Valid FIFO commands.
    ctx.p2d_set_velocity(bits, [3.0, 4.0], 0.5);
    ctx.p2d_move_position(bits, [8.0, 9.0]);
    ctx.p2d_sleep(bits);

    let drained = ext_commands.drain::<Physics2DScriptCommand>();
    assert_eq!(
        drained,
        vec![
            Physics2DScriptCommand::SetVelocity2D {
                entity_bits: bits,
                linear: [3.0, 4.0],
                angular: 0.5,
            },
            Physics2DScriptCommand::MovePosition2D {
                entity_bits: bits,
                position: [8.0, 9.0],
            },
            Physics2DScriptCommand::Sleep2D { entity_bits: bits },
        ]
    );

    // ExtensionCommand boxed push_resolved roundtrip.
    let mut boxed: Box<dyn ExtensionCommand> =
        Box::new(Physics2DScriptCommand::WakeUp2D { entity_bits: bits });
    boxed.remap_symbols(&mut |s| s);
    boxed.push_resolved(&symbols, &mut ext_commands);
    assert_eq!(
        ext_commands.drain::<Physics2DScriptCommand>(),
        vec![Physics2DScriptCommand::WakeUp2D { entity_bits: bits }]
    );
}
