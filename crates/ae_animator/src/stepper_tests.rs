// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stepper completion (`is_finished`), `loop_count` wrap tracking, reverse playback, pause
//! invariance, `play_state`, `crossfade_state` takeover, and weighted blend duration tests.

use crate::asset::{
    AnimEventDef, AnimEventWindowDef, AnimatorControllerAsset, BlendPoint1DAsset, ClipSlotAsset,
    LayerAsset, LayerBlendMode, ParameterAsset, ParameterDefault, RootMotionMode, StateAsset,
    StateMachineAsset, StateMotionAsset,
};
use crate::compiled::CompiledAnimatorController;
use crate::compiler::compile_controller;
use crate::ids::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, StableClipId, StableEventId, StableLayerId,
    StableMachineId, StableNodeId, StableParamId,
};
use crate::output::{AnimatorEvalOutput, EventPhase};
use crate::runtime::AnimatorInstance;

fn make_state(
    guid: StableNodeId,
    name: &str,
    motion: StateMotionAsset,
    looping: bool,
) -> StateAsset {
    StateAsset {
        guid,
        name: name.into(),
        motion,
        speed: 1.0,
        speed_param_guid: None,
        motion_time_param_guid: None,
        cycle_offset: 0.0,
        cycle_offset_param_guid: None,
        mirror: false,
        mirror_param_guid: None,
        looping,
        sync_group: None,
        root_motion_mode: RootMotionMode::default(),
        warp_target: None,
        events: Vec::new(),
        event_windows: Vec::new(),
        curves: Vec::new(),
        warp_windows: Vec::new(),
        editor_pos: [0.0, 0.0],
    }
}

fn build_stepper_controller() -> CompiledAnimatorController {
    let sm_guid = StableMachineId(100);
    let st_idle = StableNodeId(1);
    let st_walk = StableNodeId(2);
    let st_jump = StableNodeId(3);
    let st_long = StableNodeId(4);
    let st_blend = StableNodeId(5);

    let c_idle = StableClipId(10);
    let c_walk = StableClipId(11);
    let c_jump = StableClipId(12);
    let c_long = StableClipId(13);
    let c_blend_b = StableClipId(14);
    let p_blend = StableParamId(20);

    let mut idle_state = make_state(st_idle, "Idle", StateMotionAsset::Clip(c_idle), true);
    idle_state.event_windows.push(AnimEventWindowDef {
        guid: StableEventId(50),
        name: "IdleWin".into(),
        start_norm: 0.0,
        end_norm: 0.9,
        float_val: 1.0,
        int_val: 7,
    });

    let mut jump_state = make_state(st_jump, "Jump", StateMotionAsset::Clip(c_jump), false);
    jump_state.events.push(AnimEventDef {
        guid: StableEventId(51),
        name: "Apex".into(),
        normalized_time: 0.5,
        float_val: 2.0,
        int_val: 9,
    });
    jump_state.event_windows.push(AnimEventWindowDef {
        guid: StableEventId(52),
        name: "Airborne".into(),
        start_norm: 0.25,
        end_norm: 0.75,
        float_val: 3.0,
        int_val: 4,
    });

    let asset = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 4242,
        name: "StepperController".into(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_idle,
                name: "IdleClip".into(),
                default_clip_asset_guid: 1000,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_walk,
                name: "WalkClip".into(),
                default_clip_asset_guid: 1001,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_jump,
                name: "JumpClip".into(),
                default_clip_asset_guid: 1002,
                duration_secs: 2.0,
            },
            ClipSlotAsset {
                guid: c_long,
                name: "LongClip".into(),
                default_clip_asset_guid: 1003,
                duration_secs: 100.0,
            },
            ClipSlotAsset {
                guid: c_blend_b,
                name: "FastClip".into(),
                default_clip_asset_guid: 1004,
                duration_secs: 3.0,
            },
        ],
        parameters: vec![ParameterAsset {
            guid: p_blend,
            name: "BlendAxis".into(),
            default_value: ParameterDefault::Float {
                default: 0.5,
                damp_time: 0.0,
            },
        }],
        curve_names: Vec::new(),
        state_machines: vec![StateMachineAsset {
            guid: sm_guid,
            name: "Root".into(),
            entry_state_guid: Some(st_idle),
            states: vec![
                idle_state,
                make_state(st_walk, "Walk", StateMotionAsset::Clip(c_walk), true),
                jump_state,
                make_state(
                    st_long,
                    "LongOneShot",
                    StateMotionAsset::Clip(c_long),
                    false,
                ),
                make_state(
                    st_blend,
                    "WeightedBlend",
                    StateMotionAsset::BlendTree1D {
                        param_guid: p_blend,
                        sync_group: None,
                        points: vec![
                            BlendPoint1DAsset {
                                clip_guid: c_idle,
                                threshold: 0.0,
                                speed: 1.0,
                            },
                            BlendPoint1DAsset {
                                clip_guid: c_blend_b,
                                threshold: 1.0,
                                speed: 1.0,
                            },
                        ],
                    },
                    false,
                ),
            ],
            transitions: Vec::new(),
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".into(),
            root_machine_guid: sm_guid,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    };
    let (compiled, diags) = compile_controller(&asset);
    assert!(diags.is_empty(), "unexpected diagnostics: {diags:?}");
    compiled
}

#[test]
fn test_stepper_forward_completion_has_no_epsilon_false_positives() {
    let compiled = build_stepper_controller();
    let table = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut out = AnimatorEvalOutput::default();

    assert!(inst.play_state_by_name(&compiled, 0, "LongOneShot", 0.0));
    inst.evaluate(&compiled, &table, &[], 0.016, &mut out);
    assert!(!inst.layers[0].stack[0].is_finished);

    // Advance just short of 100.0s duration; epsilon proximity near 1.0 must NOT prematurely finish.
    inst.evaluate(&compiled, &table, &[], 99.98, &mut out);
    let frame = &inst.layers[0].stack[0];
    assert!(!frame.is_finished);
    assert!(frame.normalized_time < 1.0);

    // Crossing the true clip duration boundary latches completion cleanly.
    inst.evaluate(&compiled, &table, &[], 0.01, &mut out);
    let done_frame = &inst.layers[0].stack[0];
    assert!(done_frame.is_finished);
    assert_eq!(done_frame.normalized_time, 1.0);
}

#[test]
fn test_stepper_reverse_completion_zero_start_guard_and_descending_events() {
    let compiled = build_stepper_controller();
    let table = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut out = AnimatorEvalOutput::default();

    // Starting at 0.0 with negative speed must NOT falsely mark is_finished either before or after tick.
    assert!(inst.play_state_by_name(&compiled, 0, "Jump", 0.0));
    inst.set_speed(-1.0);
    assert!(!inst.layers[0].stack[0].is_finished);
    inst.evaluate(&compiled, &table, &[], 0.05, &mut out);
    assert!(!inst.layers[0].stack[0].is_finished);
    assert_eq!(inst.layers[0].stack[0].normalized_time, 0.0);

    // Starting inside/end of clip (1.0) and reversing cleanly completes once crossing <= 0.0.
    assert!(inst.play_state_by_name(&compiled, 0, "Jump", 1.0));
    inst.evaluate(&compiled, &table, &[], 1.2, &mut out); // 1.0 -> 0.4 on 2.0s clip
    assert!(!inst.layers[0].stack[0].is_finished);
    assert!((inst.layers[0].stack[0].normalized_time - 0.4).abs() < 1e-5);
    assert!(
        out.events
            .iter()
            .any(|e| e.phase == EventPhase::Point && e.int_val == 9),
        "reverse playback must fire point event when crossing descending"
    );
    assert!(inst.layers[0].stack[0].open_windows[0]);

    inst.evaluate(&compiled, &table, &[], 1.0, &mut out); // 0.4 -> 0.0
    assert!(inst.layers[0].stack[0].is_finished);
    assert_eq!(inst.layers[0].stack[0].normalized_time, 0.0);
    assert!(!inst.layers[0].stack[0].open_windows[0]);
    assert!(
        out.events
            .iter()
            .any(|e| e.phase == EventPhase::WindowEnd && e.int_val == 4)
    );
}

#[test]
fn test_stepper_paused_speed_freezes_progress_and_preserves_finish_state() {
    let compiled = build_stepper_controller();
    let table = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut out = AnimatorEvalOutput::default();

    assert!(inst.play_state_by_name(&compiled, 0, "Jump", 0.4));
    inst.set_speed(0.0);
    inst.evaluate(&compiled, &table, &[], 10.0, &mut out);
    assert!(inst.layers[0].stack[0].is_paused);
    assert!(!inst.layers[0].stack[0].is_finished);
    assert!((inst.layers[0].stack[0].normalized_time - 0.4).abs() < 1e-6);

    // Unpause -> finish -> re-pause near zero must preserve is_finished == true.
    inst.set_speed(1.0);
    inst.evaluate(&compiled, &table, &[], 2.0, &mut out);
    assert!(inst.layers[0].stack[0].is_finished);
    assert!(!inst.layers[0].stack[0].is_paused);

    inst.set_speed(1.0e-7);
    inst.evaluate(&compiled, &table, &[], 1.0, &mut out);
    assert!(inst.layers[0].stack[0].is_paused);
    assert!(inst.layers[0].stack[0].is_finished);
}

#[test]
fn test_stepper_loop_count_forward_backward_and_play_reset() {
    let compiled = build_stepper_controller();
    let table = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut out = AnimatorEvalOutput::default();

    inst.evaluate(&compiled, &table, &[], 3.25, &mut out);
    assert_eq!(inst.layers[0].stack[0].loop_count, 3);
    assert!((inst.layers[0].stack[0].normalized_time - 0.25).abs() < 1e-5);
    assert!(!inst.layers[0].stack[0].is_finished);

    // Reverse 1.75s from 0.25 crosses 0.0 twice -> loop_count = 5, normalized_time = 0.50.
    inst.set_speed(-1.0);
    inst.evaluate(&compiled, &table, &[], 1.75, &mut out);
    assert_eq!(inst.layers[0].stack[0].loop_count, 5);
    assert!((inst.layers[0].stack[0].normalized_time - 0.5).abs() < 1e-5);

    // Explicit play_state resets loop_count and is_finished cleanly.
    assert!(inst.play_state_by_name(&compiled, 0, "Idle", 0.75));
    assert_eq!(inst.layers[0].stack[0].loop_count, 0);
    assert!(!inst.layers[0].stack[0].is_finished);
    assert!((inst.layers[0].stack[0].normalized_time - 0.75).abs() < 1e-6);
}

#[test]
fn test_crossfade_takeover_invalid_noop_snapshot_and_weighted_blend_duration() {
    let compiled = build_stepper_controller();
    let table = compiled.default_clip_table();
    let mut inst = AnimatorInstance::new(&compiled);
    let mut out = AnimatorEvalOutput::default();

    // Open Idle window before crossfade takeover check.
    inst.evaluate(&compiled, &table, &[], 0.1, &mut out);
    assert!(inst.layers[0].stack[0].open_windows[0]);

    assert!(inst.crossfade_state_by_name(&compiled, 0, "Walk", 0.4));
    inst.evaluate(&compiled, &table, &[], 0.1, &mut out);
    assert!(inst.layers[0].transition.is_some());

    // Mid-transition crossfade must absorb in-flight transition and close Idle's open window.
    assert!(inst.crossfade_state_by_name(&compiled, 0, "Jump", 0.3));
    let snapshot_before_bad = inst.clone();

    // Invalid state/layer must log warning, return false, and leave runtime state untouched.
    assert!(!inst.crossfade_state_by_name(&compiled, 0, "NonExistentState", 0.2));
    assert!(!inst.play_state_by_name(&compiled, 0, "NonExistentState", 0.5));
    assert!(!inst.crossfade_state_by_name(&compiled, 99, "Walk", 0.2));
    assert_eq!(inst.layers, snapshot_before_bad.layers);

    inst.evaluate(&compiled, &table, &[], 0.15, &mut out);
    assert!(
        out.events
            .iter()
            .any(|e| e.phase == EventPhase::WindowEnd && e.int_val == 7),
        "absorbing in-flight crossfade must close grand-origin open windows"
    );
    let tr = inst.layers[0]
        .transition
        .as_ref()
        .expect("active transition to Jump");
    assert!((tr.duration - 0.3).abs() < 1e-6);
    assert!((tr.elapsed - 0.15).abs() < 1e-6);

    // Snapshot preserves speed, loop_count, is_finished, is_paused, and active crossfade identically.
    inst.set_speed(-0.5);
    let snap = inst.capture_snapshot();
    let mut restored = AnimatorInstance::new(&compiled);
    assert!(restored.restore_snapshot(&snap));
    assert_eq!(restored.speed, -0.5);
    assert_eq!(restored.layers, inst.layers);

    // Weighted BlendTree1D duration (0.5 between 1.0s & 3.0s => 2.0s effective duration).
    let mut blend_inst = AnimatorInstance::new(&compiled);
    assert!(blend_inst.play_state_by_name(&compiled, 0, "WeightedBlend", 0.0));
    blend_inst.evaluate(&compiled, &table, &[], 1.0, &mut out);
    assert!(!blend_inst.layers[0].stack[0].is_finished);
    assert!((blend_inst.layers[0].stack[0].normalized_time - 0.5).abs() < 1e-5);
}
