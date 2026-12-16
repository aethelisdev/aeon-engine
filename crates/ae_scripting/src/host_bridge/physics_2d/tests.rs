// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests verifying FIFO queueing, write-through shadow overlays, and negative bounds on `physics_2d`.

use super::cache::{Physics2DReadCache, resolve_body_snapshot};
use super::commands::Physics2DScriptCommand;
use super::shadow::Physics2DWriteShadow;
use super::types::Physics2DBodySnapshot;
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
            has_rigid_body: true,
            position: [1.0, 2.0],
            angle_rad: 0.25,
            linear_velocity: [0.0, 0.0],
            angular_velocity: 0.0,
            is_sleeping: true,
            simulated: true,
            gravity_scale: 1.0,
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
        slot_token: 0,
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
            self_lane_idx: 0,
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

#[test]
fn test_dynamic_joint_token_allocation_wraparound_and_validation() {
    use super::cache::{
        allocate_dynamic_joint_token, resolve_collider_enabled, resolve_joint_alive,
    };
    use super::types::{
        DynamicJointScriptSpec2D, MAX_DYNAMIC_JOINT_LANE, MAX_DYNAMIC_JOINT_SEQ,
        pack_dynamic_joint_token,
    };

    let mut world = World::new();
    let owner = world.spawn(()).to_bits().get();
    let target = world.spawn(()).to_bits().get();
    let static_col = world.spawn(()).to_bits().get();

    let mut cache = Physics2DReadCache::new();
    cache.push_snapshot_unsorted(owner, Physics2DBodySnapshot::default());
    cache.push_snapshot_unsorted(target, Physics2DBodySnapshot::default());
    cache.push_snapshot_unsorted(
        static_col,
        Physics2DBodySnapshot {
            has_rigid_body: false,
            ..Physics2DBodySnapshot::default()
        },
    );
    cache.push_collider_enabled_unsorted(owner, true);
    let existing = pack_dynamic_joint_token(1, 3, 0).expect("valid token");
    cache.push_dynamic_joint_unsorted(owner, existing);
    cache.set_dynamic_joint_epoch(1, true);
    cache.finish_populate();

    let mut shadow = Physics2DWriteShadow::default();
    assert_eq!(
        allocate_dynamic_joint_token(owner, owner, 3, Some(&cache), &mut shadow),
        0,
        "owner == target must reject"
    );
    assert_eq!(
        allocate_dynamic_joint_token(owner, static_col, 3, Some(&cache), &mut shadow),
        0,
        "body-less target collider must reject"
    );
    assert_eq!(
        allocate_dynamic_joint_token(
            owner,
            target,
            MAX_DYNAMIC_JOINT_LANE + 1,
            Some(&cache),
            &mut shadow
        ),
        0,
        "20-bit lane overflow must return 0 without masking"
    );

    // After epoch wraparound, seq=0 collides with `existing` so allocator must skip to seq=1.
    let tok = allocate_dynamic_joint_token(owner, target, 3, Some(&cache), &mut shadow);
    assert_eq!(tok, pack_dynamic_joint_token(1, 3, 1).expect("seq=1"));

    shadow.record_command(&Physics2DScriptCommand::AttachDynamicJoint2D {
        owner_bits: owner,
        target_bits: target,
        slot_token: tok,
        spec: DynamicJointScriptSpec2D::default(),
    });
    assert!(resolve_joint_alive(owner, tok, Some(&cache), Some(&shadow)));
    assert!(resolve_joint_alive(
        owner,
        existing,
        Some(&cache),
        Some(&shadow)
    ));

    shadow.record_command(&Physics2DScriptCommand::DetachDynamicJoint2D {
        owner_bits: owner,
        slot_token: tok,
    });
    assert!(!resolve_joint_alive(
        owner,
        tok,
        Some(&cache),
        Some(&shadow)
    ));

    assert_eq!(
        resolve_collider_enabled(owner, Some(&cache), Some(&shadow)),
        Some(true)
    );
    shadow.record_command(&Physics2DScriptCommand::SetColliderEnabled2D {
        entity_bits: owner,
        enabled: false,
    });
    assert_eq!(
        resolve_collider_enabled(owner, Some(&cache), Some(&shadow)),
        Some(false)
    );

    // Sequence exhaustion check.
    shadow.advance_dynamic_joint_seq(MAX_DYNAMIC_JOINT_SEQ + 1);
    assert_eq!(
        allocate_dynamic_joint_token(owner, 0, 3, Some(&cache), &mut shadow),
        0
    );
}

#[test]
fn test_collider_size_offset_and_gravity_scale_write_through_resolution() {
    use super::cache::{resolve_collider_offset, resolve_collider_size, resolve_gravity_scale};
    use super::types::Physics2DColliderSnapshot;

    let mut world = World::new();
    let owner = world.spawn(()).to_bits().get();
    let poly_ent = world.spawn(()).to_bits().get();
    let static_col = world.spawn(()).to_bits().get();

    let mut cache = Physics2DReadCache::new();
    cache.push_snapshot_unsorted(
        owner,
        Physics2DBodySnapshot {
            has_rigid_body: true,
            gravity_scale: 1.5,
            ..Physics2DBodySnapshot::default()
        },
    );
    cache.push_collider_unsorted(
        owner,
        Physics2DColliderSnapshot {
            enabled: true,
            size: Some([1.0, 2.0]),
            offset: [0.25, -0.5],
        },
    );
    cache.push_collider_unsorted(
        poly_ent,
        Physics2DColliderSnapshot {
            enabled: true,
            size: None,
            offset: [0.0, 0.0],
        },
    );
    cache.push_collider_unsorted(
        static_col,
        Physics2DColliderSnapshot {
            enabled: true,
            size: Some([4.0, 1.0]),
            offset: [0.0, 0.0],
        },
    );
    cache.finish_populate();

    let mut shadow = Physics2DWriteShadow::default();
    assert_eq!(
        resolve_collider_size(owner, Some(&cache), Some(&shadow)),
        Some([1.0, 2.0])
    );
    assert_eq!(
        resolve_collider_offset(owner, Some(&cache), Some(&shadow)),
        Some([0.25, -0.5])
    );
    assert_eq!(
        resolve_gravity_scale(owner, Some(&cache), Some(&shadow)),
        Some(1.5)
    );
    assert_eq!(
        resolve_collider_size(poly_ent, Some(&cache), Some(&shadow)),
        None
    );
    assert_eq!(
        resolve_gravity_scale(static_col, Some(&cache), Some(&shadow)),
        None
    );

    shadow.record_command(&Physics2DScriptCommand::SetColliderSize2D {
        entity_bits: owner,
        size: [3.0, 5.0],
    });
    shadow.record_command(&Physics2DScriptCommand::SetColliderOffset2D {
        entity_bits: owner,
        offset: [1.0, 0.5],
    });
    shadow.record_command(&Physics2DScriptCommand::SetGravityScale2D {
        entity_bits: owner,
        gravity_scale: -0.75,
    });
    // Even if a SetColliderSize2D hits a Polygon shadow manually, merge refuses size on `None`.
    shadow.record_command(&Physics2DScriptCommand::SetColliderSize2D {
        entity_bits: poly_ent,
        size: [9.0, 9.0],
    });

    assert_eq!(
        resolve_collider_size(owner, Some(&cache), Some(&shadow)),
        Some([3.0, 5.0])
    );
    assert_eq!(
        resolve_collider_offset(owner, Some(&cache), Some(&shadow)),
        Some([1.0, 0.5])
    );
    assert_eq!(
        resolve_gravity_scale(owner, Some(&cache), Some(&shadow)),
        Some(-0.75)
    );
    assert_eq!(
        resolve_collider_size(poly_ent, Some(&cache), Some(&shadow)),
        None
    );
}
