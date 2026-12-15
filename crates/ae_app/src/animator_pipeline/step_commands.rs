// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Step-1 FIFO execution of resolved [`ae_scripting::AnimatorScriptCommand`] mutations onto live
//! entity [`ae_animator::AnimatorInstance`] runtimes and `MotionWarping` target channels.

use super::step::AnimatorPipeline;
use ae_animator::MontagePlayRequest;
use ae_ecs::World;
use ae_plugin_api::Animator;
use ae_scripting::{AnimatorScriptAction, AnimatorScriptCommand};

impl AnimatorPipeline {
    /// Applies Step-1 script animator commands cleanly in exact FIFO emission order.
    pub fn apply_script_commands(&mut self, world: &mut World, commands: &[AnimatorScriptCommand]) {
        for cmd in commands {
            self.apply_single_command(world, cmd);
        }
    }

    fn apply_single_command(&mut self, world: &mut World, cmd: &AnimatorScriptCommand) {
        if !world.contains(cmd.entity) {
            return;
        }
        match &cmd.action {
            AnimatorScriptAction::SetWarpTarget {
                target,
                position,
                rotation,
            } => {
                self.root_motion
                    .set_warp_target(cmd.entity, target.clone(), *position, *rotation);
                return;
            }
            AnimatorScriptAction::ClearWarpTarget { target } => {
                self.root_motion.clear_warp_target(cmd.entity, target);
                return;
            }
            _ => {}
        }

        let Ok(anim) = world.get_mut::<Animator>(cmd.entity) else {
            return;
        };
        let Some(reg) = self.assets.controller(anim.controller_guid) else {
            return;
        };
        let compiled = &reg.compiled;
        let montages = self.assets.montages();
        let inst = anim.ensure_runtime(compiled);

        match &cmd.action {
            AnimatorScriptAction::SetBool { param, value } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.set_bool(id, *value);
                }
            }
            AnimatorScriptAction::SetInt { param, value } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.set_int(id, *value);
                }
            }
            AnimatorScriptAction::SetFloat { param, value } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.set_float(id, *value);
                }
            }
            AnimatorScriptAction::SetTrigger { param } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.set_trigger(id);
                }
            }
            AnimatorScriptAction::ResetTrigger { param } => {
                if let Some(id) = compiled.find_param_by_name(param) {
                    inst.reset_trigger(id);
                }
            }
            AnimatorScriptAction::SetSpeed { speed } => {
                inst.set_speed(*speed);
            }
            AnimatorScriptAction::PlayState {
                layer_id,
                state_name,
                state_hash,
                normalized_time,
            } => {
                if !inst.play_state(compiled, *layer_id, *state_hash, *normalized_time)
                    && let Some(name) = state_name.as_deref()
                {
                    log::warn!(
                        "anim_play failed on entity {:?}: missing state '{}' on layer {}",
                        cmd.entity,
                        name,
                        layer_id
                    );
                }
            }
            AnimatorScriptAction::CrossfadeState {
                layer_id,
                state_name,
                state_hash,
                duration_secs,
            } => {
                if !inst.crossfade_state(compiled, *layer_id, *state_hash, *duration_secs)
                    && let Some(name) = state_name.as_deref()
                {
                    log::warn!(
                        "anim_crossfade failed on entity {:?}: missing state '{}' on layer {}",
                        cmd.entity,
                        name,
                        layer_id
                    );
                }
            }
            AnimatorScriptAction::MontagePlay {
                montage,
                section,
                play_rate,
            } => {
                if let Some(montage_id) = self.assets.find_montage_id(montage) {
                    let start_section = section.as_deref().and_then(|s| {
                        montage_id
                            .index()
                            .and_then(|i| montages.get(i))
                            .and_then(|m| m.find_section(s))
                    });
                    let safe_rate = if play_rate.is_finite() {
                        *play_rate
                    } else {
                        1.0
                    };
                    inst.play_montage(
                        MontagePlayRequest {
                            montage_id,
                            start_section,
                            play_rate: safe_rate,
                        },
                        montages,
                    );
                }
            }
            AnimatorScriptAction::MontageJumpToSection { montage, section } => {
                if let Some(montage_id) = self.assets.find_montage_id(montage)
                    && let Some(sec_id) = montage_id
                        .index()
                        .and_then(|i| montages.get(i))
                        .and_then(|m| m.find_section(section))
                {
                    let _ = inst.jump_to_montage_section(montage_id, sec_id, montages);
                }
            }
            AnimatorScriptAction::MontageSetNextSection {
                montage,
                from_section,
                next_section,
            } => {
                if let Some(montage_id) = self.assets.find_montage_id(montage)
                    && let Some(compiled_montage) = montage_id.index().and_then(|i| montages.get(i))
                    && let Some(from_id) = compiled_montage.find_section(from_section)
                {
                    let next_id = next_section
                        .as_deref()
                        .and_then(|n| compiled_montage.find_section(n));
                    let _ = inst.set_next_montage_section(montage_id, from_id, next_id);
                }
            }
            AnimatorScriptAction::MontageStop { montage, blend_out } => {
                if let Some(montage_id) = self.assets.find_montage_id(montage) {
                    inst.stop_montage(montage_id, *blend_out, montages);
                }
            }
            AnimatorScriptAction::SetWarpTarget { .. }
            | AnimatorScriptAction::ClearWarpTarget { .. } => {}
        }
    }
}
