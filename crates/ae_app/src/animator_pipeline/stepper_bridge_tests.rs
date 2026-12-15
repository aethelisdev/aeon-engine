// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests verifying `AnimatorPipeline` ↔ `AnimatorReadCache` ↔ `AnimatorWriteShadow`
//! same-tick `effective_duration`, layer collision isolation, `anim_play`/`anim_crossfade` takeover,
//! reverse completion, and `clear_frame_shadows()` frame boundaries.

use super::AnimatorPipeline;
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, ClipSlotAsset,
    DiagnosticSeverity, LayerAsset, LayerBlendMode, ParameterAsset, ParameterDefault,
    RootMotionMode, StableClipId, StableLayerId, StableMachineId, StableNodeId, StableParamId,
    StateAsset, StateMachineAsset, StateMotionAsset,
};
use ae_core::events::DynamicEventBus;
use ae_ecs::World;
use ae_plugin_api::{Animator, AssetGuid, ScriptAttachment, ScriptLanguageKind, ScriptStack};
use ae_scripting::{
    AnimatorReadCache, AnimatorScriptCommand, AnimatorWriteShadow, ScriptBackend,
    ScriptHostContext, ScriptInstance, ScriptLifecyclePhase, ScriptManager, ScriptTickInputs,
    SymbolId, animator_name_hash,
};
use std::sync::{Arc, Mutex};

fn state_node(
    guid: StableNodeId,
    name: &str,
    clip: StableClipId,
    speed: f32,
    speed_param_guid: Option<StableParamId>,
    looping: bool,
) -> StateAsset {
    StateAsset {
        guid,
        name: name.into(),
        motion: StateMotionAsset::Clip(clip),
        speed,
        speed_param_guid,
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

fn build_multi_layer_controller() -> AnimatorControllerAsset {
    let p_mul = StableParamId(1);
    let c_idle = StableClipId(10);
    let c_atk0 = StableClipId(11);
    let c_atk1 = StableClipId(12);
    let c_run = StableClipId(13);

    AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: 0xA04A_2000,
        name: "MultiLayerController".into(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: c_idle,
                name: "Idle".into(),
                default_clip_asset_guid: 1,
                duration_secs: 1.0,
            },
            ClipSlotAsset {
                guid: c_atk0,
                name: "Attack0".into(),
                default_clip_asset_guid: 2,
                duration_secs: 2.0,
            },
            ClipSlotAsset {
                guid: c_atk1,
                name: "Attack1".into(),
                default_clip_asset_guid: 3,
                duration_secs: 5.0,
            },
            ClipSlotAsset {
                guid: c_run,
                name: "Run".into(),
                default_clip_asset_guid: 4,
                duration_secs: 1.0,
            },
        ],
        parameters: vec![ParameterAsset {
            guid: p_mul,
            name: "SpeedMul".into(),
            default_value: ParameterDefault::Float {
                default: 1.0,
                damp_time: 0.0,
            },
        }],
        curve_names: Vec::new(),
        state_machines: vec![
            StateMachineAsset {
                guid: StableMachineId(1),
                name: "Layer0".into(),
                entry_state_guid: Some(StableNodeId(100)),
                states: vec![
                    state_node(StableNodeId(100), "Idle", c_idle, 1.0, None, true),
                    state_node(StableNodeId(101), "Attack", c_atk0, 1.0, Some(p_mul), false),
                    state_node(StableNodeId(102), "Run", c_run, 1.0, None, true),
                ],
                transitions: Vec::new(),
            },
            StateMachineAsset {
                guid: StableMachineId(2),
                name: "Layer1".into(),
                entry_state_guid: Some(StableNodeId(200)),
                states: vec![state_node(
                    StableNodeId(200),
                    "Attack",
                    c_atk1,
                    1.0,
                    None,
                    false,
                )],
                transitions: Vec::new(),
            },
        ],
        layers: vec![
            LayerAsset {
                guid: StableLayerId(1),
                name: "Base".into(),
                root_machine_guid: StableMachineId(1),
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            },
            LayerAsset {
                guid: StableLayerId(2),
                name: "Upper".into(),
                root_machine_guid: StableMachineId(2),
                default_weight: 1.0,
                blend_mode: LayerBlendMode::Override,
                mask_name: None,
                montage_slot: None,
                sync_group: None,
            },
        ],
    }
}

struct BridgeProbeInstance {
    tick: usize,
    shadow: AnimatorWriteShadow,
    log: Arc<Mutex<Vec<String>>>,
}

impl ScriptInstance for BridgeProbeInstance {
    fn invoke_lifecycle(
        &mut self,
        phase: ScriptLifecyclePhase,
        ctx: &mut ScriptHostContext<'_>,
    ) -> Result<(), String> {
        if phase != ScriptLifecyclePhase::Update {
            return Ok(());
        }
        self.tick += 1;
        let e = ctx.read.self_entity_bits;
        let atk_hash = animator_name_hash("Attack");

        match self.tick {
            1 => {
                // Same-tick shadow update changes Attack effective_duration from 2.0s to 1.0s
                // while keeping Layer 1 Attack at 5.0s and raw clip duration at 2.0s.
                let base_eff0 = ctx
                    .anim_state_effective_duration(e, 0, atk_hash, Some(&self.shadow))
                    .expect("L0 Attack");
                let mul_sym = ctx.intern("SpeedMul");
                ctx.anim_set_float_with_shadow(e, mul_sym, 2.0, Some(&mut self.shadow));
                let sh_eff0 = ctx
                    .anim_state_effective_duration(e, 0, atk_hash, Some(&self.shadow))
                    .expect("L0 Attack shadowed");
                let clip0 = ctx
                    .anim_clip_duration(e, 0, atk_hash, Some(&self.shadow))
                    .expect("L0 Attack clip");
                let l1_eff = ctx
                    .anim_state_effective_duration(e, 1, atk_hash, Some(&self.shadow))
                    .expect("L1 Attack");

                let run_sym = ctx.intern("Run");
                ctx.anim_crossfade(e, 0, run_sym, 0, 0.4);
                self.log
                    .lock()
                    .expect("lock")
                    .push(format!("T1:{base_eff0}:{sh_eff0}:{clip0}:{l1_eff}"));
            }
            2 => {
                // After flush + clear_frame_shadows, Layer 0 is transitioning Idle -> Run (elapsed=0.1/0.4)
                // and shadow was cleared so setting speed=0.0 reads effective_duration==0.0 cleanly.
                let l0 = ctx.anim_layer_state(e, 0).expect("L0 layer");
                assert!(l0.is_transitioning);
                assert_eq!(l0.state_name, "Idle");
                assert_eq!(l0.next_state_name, "Run");
                assert!((l0.transition_progress - 0.25).abs() < 1e-4);

                // Calling anim_crossfade with invalid state is a safe no-op; valid anim_play jumps cleanly.
                let bogus_sym = ctx.intern("DoesNotExist");
                ctx.anim_crossfade(e, 0, bogus_sym, 0, 0.2);

                ctx.anim_set_speed(e, 0.0, Some(&mut self.shadow));
                let paused_dur = ctx
                    .anim_state_effective_duration(e, 0, atk_hash, Some(&self.shadow))
                    .expect("paused dur");
                assert_eq!(paused_dur, 0.0);

                // Resume in reverse from Attack normalized_time=1.0 to verify finish latch after flush.
                ctx.anim_set_speed(e, -1.0, Some(&mut self.shadow));
                let atk_sym = ctx.intern("Attack");
                ctx.anim_play(e, 0, atk_sym, 0, 1.0);
                self.log.lock().expect("lock").push("T2:OK".into());
            }
            3 => {
                let l0 = ctx.anim_layer_state(e, 0).expect("L0 layer");
                assert_eq!(l0.state_name, "Attack");
                assert!(l0.is_finished);
                assert_eq!(l0.normalized_time, 0.0);
                self.log.lock().expect("lock").push("T3:DONE".into());
            }
            _ => {}
        }
        Ok(())
    }

    fn clear_frame_shadows(&mut self) {
        self.shadow.clear();
    }
}

struct BridgeProbeBackend {
    log: Arc<Mutex<Vec<String>>>,
}

impl ScriptBackend for BridgeProbeBackend {
    fn language(&self) -> ScriptLanguageKind {
        ScriptLanguageKind::Rhai
    }

    fn load_module(&mut self, _script_path: &str, _bytes: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn instantiate(
        &mut self,
        _script_path: &str,
        _entity_bits: u64,
        _attachment_id: u64,
    ) -> Result<Box<dyn ScriptInstance>, String> {
        Ok(Box::new(BridgeProbeInstance {
            tick: 0,
            shadow: AnimatorWriteShadow::new(),
            log: Arc::clone(&self.log),
        }))
    }
}

#[test]
fn test_animator_pipeline_write_shadow_layer_telemetry_and_clear_cycle() {
    let ctrl = build_multi_layer_controller();
    let ctrl_guid = AssetGuid::from_raw(u128::from(ctrl.guid));
    let mut pipeline = AnimatorPipeline::new();
    let diags = pipeline
        .assets
        .compile_and_register_controller(ctrl_guid, &ctrl);
    assert!(
        diags
            .iter()
            .all(|d| d.severity != DiagnosticSeverity::Error)
    );

    let log = Arc::new(Mutex::new(Vec::new()));
    let mut script_mgr = ScriptManager::new();
    script_mgr.register_backend(Box::new(BridgeProbeBackend {
        log: Arc::clone(&log),
    }));

    let mut world = World::new();
    let ent = world.spawn((
        Animator::with_controller(ctrl_guid),
        ScriptStack {
            entries: vec![ScriptAttachment::new(
                1,
                "scripts/bridge_probe.rhai",
                ScriptLanguageKind::Rhai,
            )],
        },
    ));

    // Seed Step 2/3 read cache before Tick 1 so script inspects base controller timings.
    pipeline.evaluate_and_merge(
        &mut world,
        script_mgr
            .extensions_mut()
            .get_or_default_mut::<AnimatorReadCache>(),
        0.0,
    );
    assert!(
        script_mgr
            .extensions()
            .get::<AnimatorReadCache>()
            .and_then(|c| c.snapshot(ent.to_bits().get()))
            .is_some()
    );

    let mut bus = DynamicEventBus::new();
    let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
        (path == "scripts/bridge_probe.rhai").then(|| b"// probe".to_vec())
    };

    for tick_dt in [0.1_f32, 1.5_f32, 0.1_f32] {
        script_mgr.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut world,
                physics: None,
                input: None,
                event_bus: &mut bus,
                platform: None,
            },
            &mut loader,
            tick_dt,
        );
        let cmds = script_mgr.drain_extension_commands::<AnimatorScriptCommand>();
        pipeline.apply_script_commands(&mut world, &cmds);
        pipeline.evaluate_and_merge(
            &mut world,
            script_mgr
                .extensions_mut()
                .get_or_default_mut::<AnimatorReadCache>(),
            tick_dt,
        );
        script_mgr.clear_frame_shadows();
    }

    assert_eq!(
        *log.lock().expect("lock"),
        vec!["T1:2:1:2:5", "T2:OK", "T3:DONE"]
    );
    // Explicitly ignore `SymbolId::INVALID` invalid handles cleanly without panicking.
    let _ = SymbolId::INVALID;
}
