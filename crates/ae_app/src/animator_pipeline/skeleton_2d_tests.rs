// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! End-to-end deterministic tests for 2D skeletal animation, runtime Two-Bone 2D IK, and
//! [`SpriteMesh2D`] deformation executed through [`super::step::AnimatorPipeline`].

use super::step::AnimatorPipeline;
use ae_2d::skeleton::{
    Bone2D, BoneTrack2D, MeshSkin2D, ScalarKey2D, SkeletalClip2DAsset, Skeleton2D, SpriteMesh2D,
    TwoBoneIk2D,
};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, ClipSlotAsset, LayerAsset,
    LayerBlendMode, RootMotionMode, StableClipId, StableLayerId, StableMachineId, StableNodeId,
    StateAsset, StateMachineAsset, StateMotionAsset, TangentMode,
};
use ae_ecs::World;
use ae_plugin_api::{
    Animator, AnimatorCullingMode, AssetGuid, Position, Rotation, Scale, SpriteRenderer,
};
use ae_scripting::AnimatorReadCache;

fn make_single_clip_controller(ctrl_guid: u64, clip_guid: u64) -> AnimatorControllerAsset {
    let m_guid = StableMachineId(1);
    let s_pose = StableNodeId(1);
    let c_slot = StableClipId(clip_guid);
    AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: ctrl_guid,
        name: "Skeleton2DCtrl".to_owned(),
        clip_slots: vec![ClipSlotAsset {
            guid: c_slot,
            name: "Wave".to_owned(),
            default_clip_asset_guid: clip_guid,
            duration_secs: 1.0,
        }],
        parameters: Vec::new(),
        curve_names: Vec::new(),
        state_machines: vec![StateMachineAsset {
            guid: m_guid,
            name: "Root".to_owned(),
            entry_state_guid: Some(s_pose),
            states: vec![StateAsset {
                guid: s_pose,
                name: "Pose".to_owned(),
                motion: StateMotionAsset::Clip(c_slot),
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
            }],
            transitions: Vec::new(),
        }],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base".to_owned(),
            root_machine_guid: m_guid,
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    }
}

#[test]
fn test_animator_pipeline_evaluates_2d_skeleton_ik_and_deforms_mesh() {
    let ctrl_guid_raw = 0x2D_C741_u64;
    let ctrl_guid = AssetGuid::from_raw(u128::from(ctrl_guid_raw));
    let clip_guid = 0x2D_C119_u64;
    let skel_guid = 0x2D_5CE1_u128;
    let mesh_guid = 0x2D_AE54_u128;

    let skeleton = Skeleton2D::new(vec![
        Bone2D {
            name: "Root".to_owned(),
            parent: None,
            rest_pos: [0.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 1.0,
        },
        Bone2D {
            name: "Mid".to_owned(),
            parent: Some(0),
            rest_pos: [1.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 1.0,
        },
        Bone2D {
            name: "End".to_owned(),
            parent: Some(1),
            rest_pos: [1.0, 0.0],
            rest_angle_rad: 0.0,
            rest_scale: [1.0, 1.0],
            length: 0.2,
        },
    ]);
    let mesh = SpriteMesh2D::from_grid_auto_weights(2.0, 0.5, 2, 1, &skeleton);
    let rest_last_xy = mesh.vertices.last().expect("mesh vertices").rest_pos;

    let clip = SkeletalClip2DAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        guid: StableClipId(clip_guid),
        name: "LiftRoot".to_owned(),
        duration_secs: 1.0,
        looping: true,
        tracks: vec![BoneTrack2D {
            bone_index: 0,
            pos_keys: Vec::new(),
            angle_keys: vec![ScalarKey2D {
                time_norm: 0.0,
                value: std::f32::consts::FRAC_PI_2,
                tangent: TangentMode::Linear,
            }],
            scale_keys: Vec::new(),
        }],
    };

    let mut pipeline = AnimatorPipeline::new();
    let diags = pipeline.assets.compile_and_register_controller(
        ctrl_guid,
        &make_single_clip_controller(ctrl_guid_raw, clip_guid),
    );
    assert!(diags.is_empty(), "expected zero diagnostics: {diags:?}");
    pipeline.assets.register_skeleton_2d(skel_guid, skeleton);
    pipeline.assets.register_sprite_mesh_2d(mesh_guid, mesh);
    pipeline
        .assets
        .register_skeletal_clips_2d(ctrl_guid, &[clip], Vec::new());

    let mut world = World::new();
    let mut cache = AnimatorReadCache::new();
    let ent = world.spawn((
        Animator::with_controller(ctrl_guid),
        Position::new(0.0, 0.0, 0.0),
        Rotation::identity(),
        Scale::one(),
        SpriteRenderer::default(),
        MeshSkin2D {
            skeleton_guid: skel_guid,
            mesh_guid,
            ..Default::default()
        },
    ));

    // Pass 1: clip rotates root +90 deg (+Y), pulling end bone to [0, 2] and deforming mesh.
    pipeline.evaluate_and_merge(&mut world, &mut cache, 0.016);
    {
        let skin = world.get_mut::<MeshSkin2D>(ent).expect("mesh skin");
        assert_eq!(skin.mesh_indices.len(), 12);
        assert_eq!(skin.deformed_positions.len(), 6);
        assert!(skin.pose.world[2].pos[0].abs() < 1e-4);
        assert!((skin.pose.world[2].pos[1] - 2.0).abs() < 1e-4);
        let deformed_last = *skin.deformed_positions.last().expect("deformed pos");
        assert!(
            (deformed_last[0] - rest_last_xy[0]).abs() > 0.25
                || (deformed_last[1] - rest_last_xy[1]).abs() > 0.25
        );

        // Pass 2 setup: attach runtime TwoBoneIk2D pulling End bone cleanly to [1.1, 0.9].
        skin.two_bone_ik.push(TwoBoneIk2D {
            root_bone: 0,
            mid_bone: 1,
            end_bone: 2,
            target_pos: [1.1, 0.9],
            bend_sign: 1.0,
            weight: 1.0,
            max_extension_ratio: 0.99,
        });
    }

    pipeline.evaluate_and_merge(&mut world, &mut cache, 0.016);
    let end_after_ik = world
        .get_mut::<MeshSkin2D>(ent)
        .expect("mesh skin")
        .pose
        .world[2]
        .pos;
    let err = ((end_after_ik[0] - 1.1).powi(2) + (end_after_ik[1] - 0.9).powi(2)).sqrt();
    assert!(
        err < 1e-3,
        "TwoBoneIk2D must reach target [1.1, 0.9], err={err}"
    );
}

#[test]
fn test_animator_pipeline_skips_unregistered_2d_skin_and_respects_cull_mode() {
    let ctrl_guid_raw = 0x2D_C999_u64;
    let ctrl_guid = AssetGuid::from_raw(u128::from(ctrl_guid_raw));
    let mut pipeline = AnimatorPipeline::new();
    let _ = pipeline.assets.compile_and_register_controller(
        ctrl_guid,
        &make_single_clip_controller(ctrl_guid_raw, 0x2D_C110),
    );

    let mut world = World::new();
    let mut cache = AnimatorReadCache::new();
    let ent = world.spawn((
        Animator::with_controller(ctrl_guid),
        Position::default(),
        Rotation::identity(),
        Scale::one(),
        SpriteRenderer::default(),
        MeshSkin2D {
            skeleton_guid: 0xDEAD_BEEF,
            mesh_guid: 0xBAD_CAFE,
            ..Default::default()
        },
    ));

    // Missing asset GUIDs must safely keep empty buffers without panicking.
    pipeline.evaluate_and_merge(&mut world, &mut cache, 0.016);
    assert!(
        world
            .get_mut::<MeshSkin2D>(ent)
            .expect("skin")
            .deformed_positions
            .is_empty()
    );

    // Valid skeleton + mesh, but CullUpdateTransforms freezes deformed vertices after initial seed.
    let skeleton = Skeleton2D::new(vec![Bone2D::default()]);
    let mesh = SpriteMesh2D::from_grid_auto_weights(1.0, 1.0, 1, 1, &skeleton);
    pipeline.assets.register_skeleton_2d(10, skeleton);
    pipeline.assets.register_sprite_mesh_2d(20, mesh);

    {
        let skin = world.get_mut::<MeshSkin2D>(ent).expect("skin");
        skin.skeleton_guid = 10;
        skin.mesh_guid = 20;
    }
    if let Ok(anim) = world.get_mut::<Animator>(ent) {
        anim.culling_mode = AnimatorCullingMode::CullUpdateTransforms;
    }
    pipeline.evaluate_and_merge(&mut world, &mut cache, 0.016);
    let skin = world.get_mut::<MeshSkin2D>(ent).expect("skin");
    // sync_mesh_topology seeded rest vertices, and CullUpdateTransforms preserved them cleanly.
    assert_eq!(skin.deformed_positions.len(), 4);

    pipeline.reset_for_mode_transition();
    assert_eq!(pipeline.last_metrics().entities_evaluated, 0);
}

#[test]
fn test_sync_mesh_skin_2d_rest_poses_overwrites_stale_cached_vertices_and_skips_missing() {
    let mut assets = super::assets::AnimatorAssetStore::new();
    let skeleton = Skeleton2D::new(vec![Bone2D {
        name: "root".to_string(),
        parent: None,
        rest_pos: [0.0, -1.65],
        rest_angle_rad: 0.0,
        rest_scale: [1.24, 1.24],
        length: 0.2,
    }]);
    let mesh = SpriteMesh2D::from_grid_auto_weights(1.0, 2.0, 1, 1, &skeleton);
    let expected: Vec<[f32; 2]> = mesh.vertices.iter().map(|v| v.rest_pos).collect();
    assets.register_skeleton_2d(101, skeleton);
    assets.register_sprite_mesh_2d(202, mesh);

    // Same vertex count (4), but corrupted by a stale -1.265 Y shift saved in Edit mode.
    let stale_positions: Vec<[f32; 2]> = expected.iter().map(|&[x, y]| [x, y - 1.265]).collect();
    let mut world = World::new();
    let valid_ent = world.spawn((MeshSkin2D {
        skeleton_guid: 101,
        mesh_guid: 202,
        deformed_positions: stale_positions,
        ..Default::default()
    },));
    let missing_ent = world.spawn((MeshSkin2D {
        skeleton_guid: 999,
        mesh_guid: 888,
        deformed_positions: vec![[3.0, -4.0]],
        ..Default::default()
    },));

    let synced = super::skeleton_2d::sync_mesh_skin_2d_rest_poses(&mut world, &assets);
    assert_eq!(synced, 1);

    let valid_skin = world
        .get_cloned::<MeshSkin2D>(valid_ent)
        .expect("valid skin");
    assert_eq!(valid_skin.deformed_positions.len(), expected.len());
    for (actual, gold) in valid_skin.deformed_positions.iter().zip(expected.iter()) {
        assert!(
            (actual[0] - gold[0]).abs() < 1e-5 && (actual[1] - gold[1]).abs() < 1e-5,
            "Rest pose mismatch: actual={actual:?} expected={gold:?}"
        );
    }

    // Negative boundary: missing skeleton/mesh GUIDs leave entity buffers untouched.
    let missing_skin = world
        .get_cloned::<MeshSkin2D>(missing_ent)
        .expect("missing skin");
    assert_eq!(missing_skin.deformed_positions, vec![[3.0, -4.0]]);

    // With an Animator entry clip bound, Edit-mode sync applies clip t=0 (e.g. hides prop via scale=0).
    let ctrl_guid_raw = 0x2D_E001_u64;
    let ctrl_guid = AssetGuid::from_raw(u128::from(ctrl_guid_raw));
    let clip_guid = 0x2D_E010_u64;
    let _ = assets.compile_and_register_controller(
        ctrl_guid,
        &make_single_clip_controller(ctrl_guid_raw, clip_guid),
    );
    let hidden_prop_clip = SkeletalClip2DAsset {
        format_version: 1,
        guid: StableClipId(clip_guid),
        name: "IdleHide".to_string(),
        duration_secs: 1.0,
        looping: true,
        tracks: vec![BoneTrack2D {
            bone_index: 0,
            pos_keys: Vec::new(),
            angle_keys: Vec::new(),
            scale_keys: vec![ae_2d::skeleton::Vec2Key2D {
                time_norm: 0.0,
                value: [0.0, 0.0],
                tangent: TangentMode::Linear,
            }],
        }],
    };
    assets.register_skeletal_clips_2d(ctrl_guid, &[hidden_prop_clip], Vec::new());
    let _ = world.insert_one(valid_ent, Animator::with_controller(ctrl_guid));
    assert_eq!(
        super::skeleton_2d::sync_mesh_skin_2d_rest_poses(&mut world, &assets),
        1
    );
    let idle_skin = world
        .get_cloned::<MeshSkin2D>(valid_ent)
        .expect("idle skin");
    assert_eq!(idle_skin.pose.local[0].scale, [0.0, 0.0]);
}
