// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Stateful runtime audio channel scripting bridge owned by [`crate::SimulationHost`].
//!
//! Populates capacity-retaining [`AudioReadCache`] before script callbacks and drains queued
//! [`AudioScriptCommand`] batches onto [`AudioManager`] in strict FIFO order.

use ae_audio::AudioManager;
use ae_scripting::{AudioReadCache, AudioScriptCommand, ExtensionReadRegistry, ScriptManager};

/// Coordinates [`AudioReadCache`] synchronization and [`AudioScriptCommand`] flushing onto
/// [`AudioManager`] with zero per-frame heap reallocations.
#[derive(Debug, Default)]
pub struct AudioScriptBridge {
    scratch_active_channels: Vec<u64>,
}

impl AudioScriptBridge {
    /// Creates an initialized audio channel scripting bridge.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Synchronizes [`AudioReadCache`] inside `extensions` from `audio_manager` before script execution.
    pub fn begin_script_scope(
        &mut self,
        audio_manager: &AudioManager,
        extensions: &mut ExtensionReadRegistry,
    ) {
        audio_manager.collect_active_channel_ids(&mut self.scratch_active_channels);
        let cache = extensions.get_or_default_mut::<AudioReadCache>();
        cache.replace_sorted(&self.scratch_active_channels);
    }

    /// Drains queued [`AudioScriptCommand`] packets onto `audio_manager` in exact FIFO order and
    /// refreshes [`AudioReadCache`] (optionally clearing frame shadows).
    pub fn end_script_scope(
        &mut self,
        audio_manager: &mut AudioManager,
        script_manager: &mut ScriptManager,
        clear_shadows: bool,
    ) {
        let cmds = script_manager.drain_extension_commands::<AudioScriptCommand>();
        if !cmds.is_empty() {
            for cmd in cmds {
                apply_audio_command(audio_manager, script_manager, cmd);
            }
            audio_manager.collect_active_channel_ids(&mut self.scratch_active_channels);
            let cache = script_manager
                .extensions_mut()
                .get_or_default_mut::<AudioReadCache>();
            cache.replace_sorted(&self.scratch_active_channels);
        }
        if clear_shadows {
            script_manager.clear_frame_shadows();
        }
    }

    /// Stops entity-bound sinks for despawned entities while preserving persistent entities and
    /// entity-independent channels (such as background music across scene transitions).
    pub fn prune_despawned_entities(
        &mut self,
        audio_manager: &mut AudioManager,
        world: &ae_ecs::World,
        extensions: &mut ExtensionReadRegistry,
    ) -> usize {
        let stopped = audio_manager.stop_despawned_entities(world);
        audio_manager.collect_active_channel_ids(&mut self.scratch_active_channels);
        let cache = extensions.get_or_default_mut::<AudioReadCache>();
        cache.replace_sorted(&self.scratch_active_channels);
        stopped
    }

    /// Stops all runtime audio channels and clears cached playback state on Edit/Play transitions.
    pub fn reset(
        &mut self,
        audio_manager: &mut AudioManager,
        extensions: &mut ExtensionReadRegistry,
    ) {
        audio_manager.clear_channels();
        self.scratch_active_channels.clear();
        if let Some(cache) = extensions.get_mut::<AudioReadCache>() {
            cache.clear();
        }
    }
}

fn apply_audio_command(
    audio_manager: &mut AudioManager,
    script_manager: &ScriptManager,
    cmd: AudioScriptCommand,
) {
    match cmd {
        AudioScriptCommand::PlayChannel {
            channel_id,
            clip_sym,
            volume,
            pitch,
            looping,
        } => {
            if let Some(clip_path) = script_manager.resolve_symbol(clip_sym) {
                let _ = audio_manager.play_channel(channel_id, clip_path, volume, pitch, looping);
            }
        }
        AudioScriptCommand::StopChannel { channel_id } => {
            let _ = audio_manager.stop_channel(channel_id);
        }
        AudioScriptCommand::SetChannelVolume { channel_id, volume } => {
            let _ = audio_manager.set_channel_volume(channel_id, volume);
        }
        AudioScriptCommand::SetChannelPitch { channel_id, pitch } => {
            let _ = audio_manager.set_channel_pitch(channel_id, pitch);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core_world::CoreWorld;
    use ae_audio::audio_channel_id;
    use ae_plugin_api::{Scale, ScriptAttachment, ScriptLanguageKind, ScriptStack};
    use ae_scripting::ScriptTickInputs;
    use ae_scripting_rhai::RhaiBackend;
    use ae_scripting_wasm::WasmiBackend;
    use ae_world::{
        AssetKind, CookedAudio, PakBuilder, PakCodec, PakMemoryVfsProvider, VfsProvider,
    };
    use std::sync::Arc;

    #[test]
    fn audio_channel_bridge_rhai_and_wasm_parity_with_shadow_and_reset() {
        let cooked = CookedAudio::from_samples_i16(22_050, 1, &[0, 300, -300, 600]);
        let cooked_bytes = cooked.encode().expect("encode cooked audio");
        let mut pak = PakBuilder::new();
        pak.add_asset(
            "Content/bgm/theme.cookaud",
            AssetKind::Audio,
            PakCodec::Raw,
            cooked_bytes,
        );
        let vfs: Arc<dyn VfsProvider> =
            Arc::new(PakMemoryVfsProvider::from_bytes(pak.build_to_vec().unwrap()).unwrap());

        let mut audio = AudioManager::new_silent();
        audio.set_vfs_provider(Some(Arc::clone(&vfs)));
        let mut bridge = AudioScriptBridge::new();

        let mut mgr = ScriptManager::new();
        mgr.register_backend(Box::new(RhaiBackend::new()));
        mgr.register_backend(Box::new(WasmiBackend::new()));

        let mut core = CoreWorld::new();
        let mut r_stack = ScriptStack::new();
        r_stack.push(ScriptAttachment::new(
            1,
            "Scripts/audio_rhai.rhai",
            ScriptLanguageKind::Rhai,
        ));
        let r_ent = core.world.spawn((Scale::one(), r_stack));

        let ch_wasm = audio_channel_id("sfx_wasm");
        let mut w_stack = ScriptStack::new();
        w_stack.push(ScriptAttachment::new(
            1,
            "Scripts/audio_wasm.wasm",
            ScriptLanguageKind::Wasm,
        ));
        let w_ent = core.world.spawn((Scale::one(), w_stack));

        let rhai_src = br#"
let tick = 0;
fn on_update(e, dt) {
    tick += 1;
    if tick == 1 {
        play_audio_channel("bgm", "bgm/theme.cookaud", 0.5, 1.0, true);
        let playing_now = is_audio_channel_playing("bgm");
        set_audio_channel_volume("bgm", 0.85);
        set_audio_channel_pitch("bgm", 1.35);
        // Negative rejection: negative pitch must not break active channel.
        set_audio_channel_pitch("bgm", -2.0);
        if playing_now {
            set_scale(e, 1.0, 1.0, 1.0);
        } else {
            set_scale(e, 0.0, 0.0, 0.0);
        }
    } else if tick == 2 {
        let persistent = is_audio_channel_playing("bgm");
        stop_audio_channel("bgm");
        let after_stop = is_audio_channel_playing("bgm");
        if persistent && !after_stop {
            set_scale(e, 2.0, 1.0, 1.0);
        }
    }
}
"#;
        let wasm_wat = wat::parse_str(format!(
            r#"
            (module
                (import "aeon" "ae_intern" (func $intern (param i32 i32) (result i32)))
                (import "aeon" "ae_play_audio_channel" (func $play (param i64 i32 f32 f32 i32)))
                (import "aeon" "ae_set_audio_channel_volume" (func $vol (param i64 f32)))
                (import "aeon" "ae_set_audio_channel_pitch" (func $pitch (param i64 f32)))
                (import "aeon" "ae_is_audio_channel_playing" (func $is_play (param i64) (result i32)))
                (import "aeon" "ae_stop_audio_channel" (func $stop (param i64)))
                (import "aeon" "ae_set_scale" (func $set_scale (param i64 f32 f32 f32)))
                (memory (export "memory") 1)
                (data (i32.const 0) "bgm/theme.cookaud")
                (global $tick (mut i32) (i32.const 0))
                (func (export "ae_on_update") (param $e i64) (param $dt f32)
                    (local $sym i32)
                    (local $now i32)
                    (global.set $tick (i32.add (global.get $tick) (i32.const 1)))
                    (if (i32.eq (global.get $tick) (i32.const 1))
                        (then
                            (local.set $sym (call $intern (i32.const 0) (i32.const 17)))
                            (call $play (i64.const {ch_wasm}) (local.get $sym) (f32.const 0.6) (f32.const 1.1) (i32.const 0))
                            (local.set $now (call $is_play (i64.const {ch_wasm})))
                            (call $vol (i64.const {ch_wasm}) (f32.const 0.9))
                            (call $pitch (i64.const {ch_wasm}) (f32.const 1.5))
                            (call $set_scale (local.get $e) (f32.convert_i32_s (local.get $now)) (f32.const 1.0) (f32.const 1.0))
                        )
                    )
                    (if (i32.eq (global.get $tick) (i32.const 2))
                        (then
                            (call $stop (i64.const {ch_wasm}))
                            (local.set $now (call $is_play (i64.const {ch_wasm})))
                            (call $set_scale (local.get $e) (f32.add (f32.const 2.0) (f32.convert_i32_s (local.get $now))) (f32.const 1.0) (f32.const 1.0))
                        )
                    )
                )
            )
            "#
        ))
        .expect("valid audio wat");

        let mut loader = |path: &str, _: ScriptLanguageKind| -> Option<Vec<u8>> {
            match path {
                "Scripts/audio_rhai.rhai" => Some(rhai_src.to_vec()),
                "Scripts/audio_wasm.wasm" => Some(wasm_wat.clone()),
                _ => None,
            }
        };
        // Frame 1: both scripts start channels, observe same-tick shadow `true`, modulate vol/pitch.
        bridge.begin_script_scope(&audio, mgr.extensions_mut());
        mgr.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut core.world,
                physics: None,
                input: Some(&core.input),
                event_bus: &mut core.event_bus,
                platform: None,
            },
            &mut loader,
            1.0 / 60.0,
        );
        bridge.end_script_scope(&mut audio, &mut mgr, true);

        let ch_bgm = audio_channel_id("bgm");
        assert!(audio.is_channel_playing(ch_bgm));
        assert!(audio.is_channel_playing(ch_wasm));
        assert_eq!(audio.channel_params(ch_bgm), Some((0.85, 1.35, true)));
        assert_eq!(audio.channel_params(ch_wasm), Some((0.9, 1.5, false)));
        assert_eq!(core.world.get_copied::<Scale>(r_ent).unwrap().x, 1.0);
        assert_eq!(core.world.get_copied::<Scale>(w_ent).unwrap().x, 1.0);

        // Frame 2: scripts verify persistent cache, then stop channels and observe immediate stop shadow.
        bridge.begin_script_scope(&audio, mgr.extensions_mut());
        mgr.step_variable_frame(
            &mut ScriptTickInputs {
                world: &mut core.world,
                physics: None,
                input: Some(&core.input),
                event_bus: &mut core.event_bus,
                platform: None,
            },
            &mut loader,
            1.0 / 60.0,
        );
        bridge.end_script_scope(&mut audio, &mut mgr, true);

        assert!(!audio.is_channel_playing(ch_bgm));
        assert!(!audio.is_channel_playing(ch_wasm));
        assert_eq!(core.world.get_copied::<Scale>(r_ent).unwrap().x, 2.0);
        assert_eq!(core.world.get_copied::<Scale>(w_ent).unwrap().x, 2.0);

        // Reset clears active channels and cache cleanly.
        assert!(audio.play_channel(ch_bgm, "bgm/theme.cookaud", 1.0, 1.0, true));
        bridge.reset(&mut audio, mgr.extensions_mut());
        assert!(!audio.is_channel_playing(ch_bgm));
    }
}
