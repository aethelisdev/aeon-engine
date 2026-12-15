// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end verification for `aeon_wasm_sdk`: C-ABI POD layout alignment, binary wire codec
//! parity with `ae_scripting_wasm`, negative malformed wire rejection, `#[track_caller]` log
//! plumbing, and `#[aeon_sequence]` multi-stage coroutine execution.

use aeon_wasm_sdk::ffi::{
    BatchTransformEntry, FrameContext, LightParams, RaycastHit, RaycastHit2D,
    host_test_last_scheduled_timer,
};
use aeon_wasm_sdk::prelude::*;
use aeon_wasm_sdk::wire::decode_property_assignment;

export_runtime_buffers!();

#[aeon_sequence]
fn door_sequence(entity: Entity) {
    set_position(entity, 0.0, 1.0, 0.0);
    wait(1.25);
    set_position(entity, 0.0, 2.0, 0.0);
    wait(0.5);
    set_position(entity, 0.0, 0.0, 0.0);
}

#[test]
fn test_c_abi_pod_layouts_match_engine_exactly() {
    assert_eq!(core::mem::size_of::<FrameContext>(), 48);
    assert_eq!(core::mem::align_of::<FrameContext>(), 8);
    assert_eq!(core::mem::offset_of!(FrameContext, dt), 0);
    assert_eq!(core::mem::offset_of!(FrameContext, fixed_dt), 4);
    assert_eq!(core::mem::offset_of!(FrameContext, elapsed_time), 8);
    assert_eq!(core::mem::offset_of!(FrameContext, frame_count), 16);
    assert_eq!(core::mem::offset_of!(FrameContext, move_xy), 24);
    assert_eq!(core::mem::offset_of!(FrameContext, look_xy), 32);
    assert_eq!(core::mem::offset_of!(FrameContext, mouse_delta_xy), 40);

    assert_eq!(core::mem::size_of::<BatchTransformEntry>(), 48);
    assert_eq!(core::mem::align_of::<BatchTransformEntry>(), 8);
    assert_eq!(core::mem::offset_of!(BatchTransformEntry, position), 8);
    assert_eq!(
        core::mem::offset_of!(BatchTransformEntry, rotation_quat),
        20
    );
    assert_eq!(core::mem::offset_of!(BatchTransformEntry, scale), 36);

    assert_eq!(core::mem::size_of::<RaycastHit>(), 40);
    assert_eq!(core::mem::align_of::<RaycastHit>(), 8);
    assert_eq!(core::mem::size_of::<RaycastHit2D>(), 48);
    assert_eq!(core::mem::align_of::<RaycastHit2D>(), 8);
    assert_eq!(core::mem::offset_of!(RaycastHit2D, point), 16);
    assert_eq!(core::mem::offset_of!(RaycastHit2D, normal), 24);
    assert_eq!(core::mem::offset_of!(RaycastHit2D, centroid), 32);
    assert_eq!(core::mem::offset_of!(RaycastHit2D, distance), 40);
    assert_eq!(core::mem::offset_of!(RaycastHit2D, fraction), 44);
    assert_eq!(core::mem::size_of::<LightParams>(), 16);

    assert_ne!(ae_frame_context_ptr(), 0);
    assert_ne!(ae_host_scratch_ptr(), 0);

    // Host stub 2D negative/default invariants (must return clean None/empty/false on stub host).
    let ent = Entity::from_bits(1);
    set_velocity_2d(ent, 3.0, -4.0, 0.2);
    move_position_2d(ent, 1.0, 2.0);
    set_target_joint_2d(ent, 5.0, 6.0);
    sleep_2d(ent);
    wake_up_2d(ent);
    assert!(get_velocity_2d(ent).is_none());
    assert!(get_position_2d(ent).is_none());
    assert!(is_sleeping_2d(ent).is_none());
    assert!(raycast_2d([0.0, 0.0], [1.0, 0.0], 10.0, Physics2DFilter::default()).is_none());
    assert!(overlap_point_2d([0.0, 0.0], Physics2DFilter::default()).is_empty());
    assert!(overlap_box_2d([0.0, 0.0], [1.0, 1.0], 0.0, Physics2DFilter::default()).is_empty());
    assert!(overlap_capsule_2d([0.0, 0.0], [1.0, 0.0], 0.5, Physics2DFilter::default()).is_empty());
    assert!(get_collider_2d_enabled(ent).is_none());
    set_collider_2d_enabled(ent, false);

    let mut desc = JointAttachDescV1::revolute();
    desc.flags |= WASM_JOINT_FLAG_BREAK_FORCE | WASM_JOINT_FLAG_MOTOR;
    desc.break_force = 250.0;
    desc.enable_motor = true;
    desc.motor_speed = 3.5;
    desc.max_motor_torque = 40.0;
    let raw = desc.encode_le_bytes();
    assert_eq!(raw.len(), WASM_JOINT_DESC_V1_BYTES);
    assert_eq!(u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]), 1);
    assert_eq!(
        u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]),
        WASM_JOINT_KIND_REVOLUTE
    );
    assert_eq!(
        f32::from_le_bytes([raw[52], raw[53], raw[54], raw[55]]),
        250.0
    );
    assert_eq!(
        f32::from_le_bytes([raw[68], raw[69], raw[70], raw[71]]),
        3.5
    );
    assert_eq!(attach_joint_2d(ent, None, &desc), 0);
    assert!(!is_joint_2d_alive(ent, 1));
    detach_joint_2d(ent, 1);
    set_joint_motor_2d(ent, 1, true, 2.0, 15.0);
    set_target_joint_slot_2d(ent, 1, 2.0, 3.0);
}

#[test]
fn test_wire_snapshot_and_schema_golden_bytes_and_malformed_rejection() {
    let mut writer = StateSnapshotWriter::new();
    writer.write_field("hp", &PropertyValue::Int(100));
    let hp_bytes = writer.finish_bytes();
    assert_eq!(
        hp_bytes,
        vec![
            1, 0, 0, 0, // count = 1
            2, 0, b'h', b'p', // key = "hp"
            1,    // VAL_TAG_INT
            100, 0, 0, 0, 0, 0, 0, 0, // i64 = 100
        ]
    );

    let guid = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
    let mut multi = StateSnapshotWriter::new();
    multi.write_field("flag", &PropertyValue::Bool(true));
    multi.write_field("speed", &PropertyValue::Float(7.5));
    multi.write_field("dir", &PropertyValue::Vec3([1.0, 2.0, 3.0]));
    multi.write_field("tint", &PropertyValue::ColorRgba([0.2, 0.4, 0.6, 1.0]));
    multi.write_field("target", &PropertyValue::EntityGuid(guid));
    multi.write_field(
        "mesh",
        &PropertyValue::AssetPath(String::from("Models/a.glb")),
    );
    multi.write_field("mode", &PropertyValue::Enum(2));

    let blob = multi.finish_bytes();
    let parsed: Vec<(&str, PropertyValue)> = StateSnapshotReader::from_bytes(&blob)
        .expect("valid multi-field snapshot")
        .collect();
    assert_eq!(parsed.len(), 7);
    assert_eq!(parsed[0], ("flag", PropertyValue::Bool(true)));
    assert_eq!(parsed[1], ("speed", PropertyValue::Float(7.5)));
    assert_eq!(parsed[4], ("target", PropertyValue::EntityGuid(guid)));
    assert_eq!(
        parsed[5],
        (
            "mesh",
            PropertyValue::AssetPath(String::from("Models/a.glb"))
        )
    );
    assert_eq!(parsed[6], ("mode", PropertyValue::Enum(2)));

    // Descriptor schema serialization smoke check (header count + tooltip/range).
    let mut schema = PropertySchemaEncoder::new();
    schema.push(&PropertyDescriptor {
        name: "mode",
        group: "Combat",
        kind: PropertyKind::Enum(&["Idle", "Chase"]),
        default_value: PropertyValue::Enum(0),
        range: Some([0.0, 1.0]),
        step: Some(1.0),
        tooltip: "AI behavior mode",
    });
    let schema_bytes = schema.finish_bytes();
    assert_eq!(&schema_bytes[..4], &[1, 0, 0, 0]);
    assert!(schema_bytes.len() > 20);

    // Negative / boundary cases: truncated payloads & invalid tag fail cleanly.
    assert!(StateSnapshotReader::from_bytes(&blob[..3]).is_none());
    assert!(StateSnapshotReader::from_guest_ptr(0, 16).is_none());
    assert!(decode_property_assignment(&[2, 0, b'h', b'p', 99]).is_none());
}

#[test]
fn test_aeon_sequence_multi_stage_timer_state_machine() {
    let mut seq = SequenceState::new();
    let entity = Entity::from_bits(42);
    assert!(!seq.is_active());

    // Stage 0 executes immediately and advances step=1 while scheduling one-shot timer "door_sequence".
    door_sequence(entity, &mut seq);
    assert!(seq.is_active());
    assert_eq!(seq.step(), 1);
    let (sym, repeat) = host_test_last_scheduled_timer();
    assert_eq!(sym, intern("door_sequence"));
    assert_eq!(repeat, 0);

    // Unrelated timer symbol must be ignored without mutating step.
    assert!(!door_sequence_tick(entity, intern("other_timer"), &mut seq));
    assert_eq!(seq.step(), 1);

    // Firing stage 1 advances step=2 cleanly.
    assert!(door_sequence_tick(
        entity,
        intern("door_sequence"),
        &mut seq
    ));
    assert!(seq.is_active());
    assert_eq!(seq.step(), 2);

    // Final stage completes sequence and resets active flag cleanly.
    assert!(door_sequence_tick(
        entity,
        intern("door_sequence"),
        &mut seq
    ));
    assert!(!seq.is_active());
    assert_eq!(seq.step(), 0);
}
