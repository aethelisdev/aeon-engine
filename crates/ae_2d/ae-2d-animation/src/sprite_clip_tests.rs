// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive Phase 3 tests for `SpriteClip2D` compilation, `.aeanim2d` schema guards,
//! `SpriteEvaluator2D` winner-takes-all visual frames, weighted property curves, and events.

use crate::{
    AUTHORED_POS_X, AUTHORED_ROTATION, CompiledSpriteClip2D, EvaluatedSprite2DPose,
    SPRITE_CLIP_2D_FORMAT_VERSION, SpriteClip2D, SpriteClipLibrary, SpriteColorCurves,
    SpriteEvaluator2D, SpriteFrame2D, SyncMarker2D, Transform2DCurves,
};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AdditiveSpace, AnimEventWindowDef, AnimationCodecId,
    AnimatorControllerAsset, AnimatorEvalOutput, AnimatorInstance, ClipSample, ClipSlotAsset,
    ClipSlotId, DiagnosticCode, EventPhase, FloatCurveAsset, FloatCurveKey, LayerAsset,
    LayerBlendMode, LayerEvalState, LayerId, RootMotionMode, SlotId, StableClipId, StableCurveId,
    StableEventId, StableLayerId, StableMachineId, StableNodeId, StateAsset, StateMachineAsset,
    StateMotionAsset, TangentMode, TransitionBlendMode, compile_controller, stable_guid_from_bytes,
};

fn key(time_norm: f32, value: f32) -> FloatCurveKey {
    FloatCurveKey {
        time_norm,
        value,
        in_tangent: 0.0,
        out_tangent: 0.0,
        tangent_mode: TangentMode::Linear,
    }
}

fn simple_state(guid: StableNodeId, name: &str, clip: StableClipId) -> StateAsset {
    StateAsset {
        guid,
        name: name.to_string(),
        motion: StateMotionAsset::Clip(clip),
        speed: 1.0,
        speed_param_guid: None,
        motion_time_param_guid: None,
        cycle_offset: 0.0,
        cycle_offset_param_guid: None,
        mirror: false,
        mirror_param_guid: None,
        looping: true,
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

#[test]
fn test_sprite_clip_2d_serde_roundtrip_non_uniform_frames_and_diagnostics() {
    let g_clip = StableClipId(101);
    let mut clip = SpriteClip2D {
        format_version: SPRITE_CLIP_2D_FORMAT_VERSION,
        codec_id: AnimationCodecId::ConstantStripped,
        guid: g_clip,
        name: "PlayerRun".to_string(),
        default_fps: 10.0,
        looping: true,
        frames: vec![
            SpriteFrame2D {
                texture_path: Some("Content/Sprites/run_0.png".to_string()),
                texture_guid: Some(0xAA01),
                uv_rect: [0.0, 0.0, 0.5, 1.0],
                duration_secs: Some(0.1),
                flip_x: false,
                flip_y: false,
                pivot: Some([0.5, 0.0]),
            },
            SpriteFrame2D {
                texture_path: Some("Content/Sprites/run_1.png".to_string()),
                texture_guid: Some(0xAA02),
                uv_rect: [0.5, 0.0, 1.0, 1.0],
                duration_secs: Some(0.3), // 3x longer frame -> [0.25, 1.0)
                flip_x: true,
                flip_y: false,
                pivot: None,
            },
        ],
        sync_markers: vec![
            SyncMarker2D {
                name: "RightFoot".to_string(),
                time_norm: 0.75,
                marker_tag: 2,
            },
            SyncMarker2D {
                name: "LeftFoot".to_string(),
                time_norm: 0.25,
                marker_tag: 1,
            },
        ],
        event_windows: vec![AnimEventWindowDef {
            guid: StableEventId(900),
            name: "DustWindow".to_string(),
            start_norm: 0.2,
            end_norm: 0.8,
            float_val: 1.5,
            int_val: 7,
        }],
        ..Default::default()
    };

    let json = serde_json::to_string(&clip).expect("serialize .aeanim2d json");
    let decoded: SpriteClip2D = serde_json::from_str(&json).expect("deserialize .aeanim2d json");
    assert_eq!(decoded, clip);

    let (compiled, diags) = CompiledSpriteClip2D::compile_standalone(&decoded);
    assert!(diags.is_empty(), "{diags:?}");
    assert!((compiled.total_duration_secs - 0.4).abs() < 1e-6);
    assert_eq!(compiled.resolve_frame_index(0.10), Some(0));
    assert_eq!(compiled.resolve_frame_index(0.24), Some(0));
    assert_eq!(compiled.resolve_frame_index(0.25), Some(1));
    assert_eq!(compiled.resolve_frame_index(0.95), Some(1));
    assert_eq!(compiled.resolve_frame_index(f32::NAN), Some(0));
    assert_eq!(
        compiled.frame_texture_path(1),
        Some("Content/Sprites/run_1.png")
    );
    // Sync markers sorted ascending regardless of authoring order.
    assert_eq!(compiled.sync_markers[0].marker_tag, 1);
    assert_eq!(compiled.sync_markers[1].marker_tag, 2);

    // Clip-local event window sweep without panicking.
    let mut open = vec![false; compiled.event_windows.len()];
    let mut evs = Vec::new();
    compiled.sweep_events(0.1, 0.3, false, &mut open, &mut evs);
    assert_eq!(evs.len(), 2);
    assert_eq!(evs[0].phase, EventPhase::WindowStart);
    assert_eq!(evs[0].int_val, 7);
    assert_eq!(evs[1].phase, EventPhase::WindowTick);
    evs.clear();
    compiled.sweep_events(0.4, 0.5, false, &mut open, &mut evs);
    assert_eq!(evs.len(), 1);
    assert_eq!(evs[0].phase, EventPhase::WindowEnd);

    // Negative / malformed input boundary: unsupported future format_version & NaN FPS/UV.
    clip.format_version = SPRITE_CLIP_2D_FORMAT_VERSION + 5;
    clip.default_fps = f32::NAN;
    clip.frames[0].uv_rect[0] = f32::INFINITY;
    clip.sync_markers[0].time_norm = f32::NEG_INFINITY;
    let (bad_compiled, bad_diags) = CompiledSpriteClip2D::compile_standalone(&clip);
    assert!(
        bad_diags
            .iter()
            .any(|d| d.code == DiagnosticCode::UnsupportedFormatVersion)
    );
    assert!(
        bad_diags
            .iter()
            .any(|d| d.code == DiagnosticCode::NonFiniteNumericValue)
    );
    assert_eq!(bad_compiled.frames[0].uv_rect, [0.0, 0.0, 1.0, 1.0]);
}

#[test]
fn test_sprite_evaluator_winner_takes_all_frames_and_weighted_curves() {
    let g_walk = StableClipId(10);
    let g_run = StableClipId(11);
    let g_curve = StableCurveId(77);

    let ctrl_asset = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 55,
        name: "Hero2D".to_string(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: g_walk,
                name: "Walk".to_string(),
                default_clip_asset_guid: 1,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: g_run,
                name: "Run".to_string(),
                default_clip_asset_guid: 2,
                duration_secs: 1.0,
            },
        ],
        parameters: Vec::new(),
        curve_names: vec![(g_curve, "SpeedGlow".to_string())],
        state_machines: vec![StateMachineAsset {
            guid: StableMachineId(1),
            name: "Root".to_string(),
            entry_state_guid: Some(StableNodeId(1)),
            states: vec![simple_state(StableNodeId(1), "Walk", g_walk)],
            transitions: Vec::new(),
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".to_string(),
            root_machine_guid: StableMachineId(1),
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    };
    let (compiled_ctrl, diags) = compile_controller(&ctrl_asset);
    assert!(diags.is_empty(), "{diags:?}");

    let walk_clip = SpriteClip2D {
        guid: g_walk,
        name: "Walk".to_string(),
        frames: vec![SpriteFrame2D {
            texture_guid: Some(0x1001),
            uv_rect: [0.0, 0.0, 0.25, 1.0],
            flip_x: false,
            ..Default::default()
        }],
        transform_curves: Transform2DCurves {
            position_x: Some(vec![key(0.0, 0.0), key(1.0, 10.0)]),
            rotation_rad: Some(vec![key(0.0, 0.0), key(1.0, 0.0)]),
            ..Default::default()
        },
        color_curves: SpriteColorCurves {
            a: Some(vec![key(0.0, 1.0), key(1.0, 1.0)]),
            ..Default::default()
        },
        float_curves: vec![FloatCurveAsset {
            guid: g_curve,
            name: "SpeedGlow".to_string(),
            keys: vec![key(0.0, 0.0), key(1.0, 0.0)],
        }],
        sync_markers: vec![SyncMarker2D {
            name: "StepL".to_string(),
            time_norm: 0.5,
            marker_tag: 1,
        }],
        ..Default::default()
    };

    let run_clip = SpriteClip2D {
        guid: g_run,
        name: "Run".to_string(),
        frames: vec![SpriteFrame2D {
            texture_guid: Some(0x2002),
            uv_rect: [0.5, 0.0, 1.0, 1.0],
            flip_x: true,
            ..Default::default()
        }],
        transform_curves: Transform2DCurves {
            position_x: Some(vec![key(0.0, 20.0), key(1.0, 20.0)]),
            ..Default::default()
        },
        color_curves: SpriteColorCurves {
            a: Some(vec![key(0.0, 0.5), key(1.0, 0.5)]),
            ..Default::default()
        },
        float_curves: vec![FloatCurveAsset {
            guid: g_curve,
            name: "SpeedGlow".to_string(),
            keys: vec![key(0.0, 10.0), key(1.0, 10.0)],
        }],
        ..Default::default()
    };

    let (library, lib_diags) =
        SpriteClipLibrary::from_controller(&compiled_ctrl, &[walk_clip, run_clip]);
    assert!(lib_diags.is_empty(), "{lib_diags:?}");

    let mut evaluator = SpriteEvaluator2D::new();
    let mut pose = EvaluatedSprite2DPose::default();

    // Synthesize blended output at Walk (weight 0.65) vs Run (weight 0.35), Walk mirrored = true!
    let eval_out = AnimatorEvalOutput {
        layers: vec![LayerEvalState {
            layer_id: LayerId(0),
            weight: 1.0,
            mask_id: None,
            blend_mode: LayerBlendMode::Override,
            transition_blend_mode: TransitionBlendMode::Crossfade,
            transition_duration: 0.2,
            blend_profile_id: None,
            inertialization_request: None,
        }],
        samples: vec![
            ClipSample {
                clip_slot: ClipSlotId(0),
                normalized_time: 0.5, // Walk pos_x = 5.0
                weight: 0.65,
                layer_id: LayerId(0),
                slot_id: None,
                mirror: true,
                root_motion_mode: RootMotionMode::default(),
            },
            ClipSample {
                clip_slot: ClipSlotId(1),
                normalized_time: 0.5, // Run pos_x = 20.0, alpha = 0.5, SpeedGlow = 10.0
                weight: 0.35,
                layer_id: LayerId(0),
                slot_id: None,
                mirror: false,
                root_motion_mode: RootMotionMode::default(),
            },
        ],
        curves: Vec::new(),
        warp_windows: Vec::new(),
        events: Vec::new(),
        transitions: Vec::new(),
        ..Default::default()
    };

    evaluator.evaluate_into(&library, &eval_out, &mut pose);
    // Winner-takes-all visual frame MUST pick Walk (0.65 > 0.35), NOT blend UVs, and apply mirror!
    assert!(pose.has_visual_frame);
    assert_eq!(pose.winner_clip_slot, Some(ClipSlotId(0)));
    assert_eq!(pose.texture_guid, Some(0x1001));
    assert_eq!(pose.uv_rect, [0.0, 0.0, 0.25, 1.0]);
    assert!(pose.flip_x, "ClipSample mirror=true must flip horizontal");
    assert_eq!(pose.sync_markers.len(), 1);
    assert_eq!(
        pose.sync_markers[0].marker_hash,
        stable_guid_from_bytes(b"StepL")
    );

    // Weighted smooth property curves: pos_x = 0.65 * 5.0 + 0.35 * 20.0 = 3.25 + 7.0 = 10.25.
    assert!((pose.transform.position[0] - 10.25).abs() < 1e-4);
    assert_ne!(pose.transform.authored_mask & AUTHORED_POS_X, 0);
    assert_ne!(pose.transform.authored_mask & AUTHORED_ROTATION, 0);
    // Color alpha: 0.65 * 1.0 + 0.35 * 0.5 = 0.825.
    assert!((pose.color.tint[3] - 0.825).abs() < 1e-4);
    // Custom FloatCurve SpeedGlow: 0.65 * 0.0 + 0.35 * 10.0 = 3.5.
    let glow_id = compiled_ctrl
        .find_curve_by_name("SpeedGlow")
        .expect("curve");
    let glow_val = pose
        .curves
        .iter()
        .find(|c| c.curve_id == glow_id)
        .expect("SpeedGlow evaluated")
        .value;
    assert!((glow_val - 3.5).abs() < 1e-4);
}

#[test]
fn test_sprite_evaluator_montage_override_additive_layer_and_end_to_end_animator() {
    let g_idle = StableClipId(1);
    let g_attack = StableClipId(2);
    let g_flash = StableClipId(3);

    let ctrl_asset = AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 888,
        name: "Combo2D".to_string(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: g_idle,
                name: "Idle".to_string(),
                default_clip_asset_guid: 1,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: g_attack,
                name: "Attack".to_string(),
                default_clip_asset_guid: 2,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: g_flash,
                name: "HitFlash".to_string(),
                default_clip_asset_guid: 3,
                duration_secs: 1.0,
            },
        ],
        parameters: Vec::new(),
        curve_names: Vec::new(),
        state_machines: vec![
            StateMachineAsset {
                guid: StableMachineId(1),
                name: "BaseSM".to_string(),
                entry_state_guid: Some(StableNodeId(1)),
                states: vec![simple_state(StableNodeId(1), "Idle", g_idle)],
                transitions: Vec::new(),
            },
            StateMachineAsset {
                guid: StableMachineId(2),
                name: "AddSM".to_string(),
                entry_state_guid: Some(StableNodeId(2)),
                states: vec![simple_state(StableNodeId(2), "Flash", g_flash)],
                transitions: Vec::new(),
            },
        ],
        layers: vec![
            LayerAsset {
                guid: StableLayerId(1),
                name: "Base".to_string(),
                root_machine_guid: StableMachineId(1),
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: Some("ActionSlot".to_string()),
                sync_group: None,
            },
            LayerAsset {
                guid: StableLayerId(2),
                name: "AdditiveFx".to_string(),
                root_machine_guid: StableMachineId(2),
                default_weight: 0.5,
                blend_mode: LayerBlendMode::Additive(AdditiveSpace::Local),
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            },
        ],
    };
    let (compiled_ctrl, diags) = compile_controller(&ctrl_asset);
    assert!(diags.is_empty(), "{diags:?}");

    let idle_clip = SpriteClip2D::from_grid(g_idle, "Idle", 2, 1, 2, 10.0, true);
    let attack_clip = SpriteClip2D::from_grid(g_attack, "Attack", 1, 1, 1, 10.0, false);
    let flash_clip = SpriteClip2D {
        guid: g_flash,
        name: "HitFlash".to_string(),
        frames: vec![SpriteFrame2D::from_uv_rect([0.0, 0.0, 0.1, 0.1])],
        transform_curves: Transform2DCurves {
            position_x: Some(vec![key(0.0, 6.0), key(1.0, 6.0)]),
            ..Default::default()
        },
        ..Default::default()
    };

    let (library, _) =
        SpriteClipLibrary::from_controller(&compiled_ctrl, &[idle_clip, attack_clip, flash_clip]);

    let mut inst = AnimatorInstance::new(&compiled_ctrl);
    let mut anim_out = AnimatorEvalOutput::default();
    let mut evaluator = SpriteEvaluator2D::new();
    let mut pose = EvaluatedSprite2DPose::default();
    let overrides = compiled_ctrl.default_clip_table();

    inst.evaluate(&compiled_ctrl, &overrides, &[], 0.6, &mut anim_out);
    evaluator.evaluate_into(&library, &anim_out, &mut pose);
    // Additive layer must NOT steal visual frame from Base Idle, but adds +0.5 * 6.0 = +3.0 pos_x!
    assert_eq!(pose.winner_clip_slot, Some(ClipSlotId(0)));
    assert_eq!(pose.winner_frame_index, 1);
    assert!((pose.transform.position[0] - 3.0).abs() < 1e-4);

    // Steady-state buffer reuse keeps pre-warmed curve & marker capacities unchanged.
    let cap_curves = pose.curves.capacity();
    let cap_markers = pose.sync_markers.capacity();
    evaluator.evaluate_into(&library, &anim_out, &mut pose);
    assert_eq!(pose.curves.capacity(), cap_curves);
    assert_eq!(pose.sync_markers.capacity(), cap_markers);

    // Active Montage injection (>= 0.5) beats Base visual frame even on same layer.
    let montage_out = AnimatorEvalOutput {
        layers: vec![LayerEvalState {
            layer_id: LayerId(0),
            weight: 1.0,
            mask_id: None,
            blend_mode: LayerBlendMode::Override,
            transition_blend_mode: TransitionBlendMode::Crossfade,
            transition_duration: 0.0,
            blend_profile_id: None,
            inertialization_request: None,
        }],
        samples: vec![
            ClipSample {
                clip_slot: ClipSlotId(0),
                normalized_time: 0.0,
                weight: 1.0,
                layer_id: LayerId(0),
                slot_id: None,
                mirror: false,
                root_motion_mode: RootMotionMode::default(),
            },
            ClipSample {
                clip_slot: ClipSlotId(1),
                normalized_time: 0.0,
                weight: 0.75,
                layer_id: LayerId(0),
                slot_id: Some(SlotId(0)),
                mirror: false,
                root_motion_mode: RootMotionMode::default(),
            },
        ],
        ..Default::default()
    };
    evaluator.evaluate_into(&library, &montage_out, &mut pose);
    assert_eq!(pose.winner_clip_slot, Some(ClipSlotId(1)));
}

#[test]
fn non_looping_end_time_one_holds_last_frame_even_for_looping_clip_asset() {
    let clip = SpriteClip2D {
        name: "DeathClipWithLoopingFlag".to_string(),
        looping: true,
        frames: vec![
            SpriteFrame2D {
                texture_path: Some("frame0.png".to_string()),
                uv_rect: [0.0, 0.0, 0.5, 1.0],
                duration_secs: Some(0.5),
                ..Default::default()
            },
            SpriteFrame2D {
                texture_path: Some("frame1.png".to_string()),
                uv_rect: [0.5, 0.0, 1.0, 1.0],
                duration_secs: Some(0.5),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let (compiled, diags) = CompiledSpriteClip2D::compile_standalone(&clip);
    assert!(diags.is_empty(), "{diags:?}");
    assert_eq!(compiled.resolve_frame_index(1.0), Some(1));
    assert_eq!(compiled.resolve_frame_index(1.25), Some(0));
    assert_eq!(compiled.resolve_frame_index(f32::NAN), Some(0));
    assert_eq!(compiled.resolve_frame_index(f32::INFINITY), Some(0));

    let mut library = SpriteClipLibrary::default();
    library.insert_slot(ClipSlotId(0), compiled);
    let mut evaluator = SpriteEvaluator2D::new();
    let eval_out = AnimatorEvalOutput {
        layers: vec![LayerEvalState {
            layer_id: LayerId(0),
            weight: 1.0,
            mask_id: None,
            blend_mode: LayerBlendMode::Override,
            transition_blend_mode: TransitionBlendMode::Crossfade,
            transition_duration: 0.0,
            blend_profile_id: None,
            inertialization_request: None,
        }],
        samples: vec![ClipSample {
            clip_slot: ClipSlotId(0),
            normalized_time: 1.0,
            weight: 1.0,
            layer_id: LayerId(0),
            slot_id: None,
            mirror: false,
            root_motion_mode: RootMotionMode::default(),
        }],
        ..Default::default()
    };

    let pose = evaluator.evaluate(&library, &eval_out);
    assert_eq!(pose.winner_frame_index, 1);
    assert_eq!(pose.uv_rect, [0.5, 0.0, 1.0, 1.0]);
}
