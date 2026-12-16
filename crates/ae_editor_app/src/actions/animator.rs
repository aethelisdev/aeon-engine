// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Host-side handlers for [`AnimatorUiAction`] mutations emitted by the Animator Studio UI.
//!
//! Compiles and hot-reloads controller/override assets inside [`ae_app::AnimatorAssetStore`],
//! forwards live Play parameter updates to [`ae_plugin_api::Animator::runtime`], and scrubs
//! Edit-mode pose preview players cleanly.

use crate::session::EditorSession;
use ae_animator::{AnimatorInstance, reconcile_hot_reload};
use ae_editor_ui::ui::{AnimatorUiAction, PanelId};

/// Dispatches a strongly-typed [`AnimatorUiAction`] onto [`EditorSession`] and returns
/// `(dirty_scene, dirty_layout)` status flags for [`super::dispatcher`].
pub(crate) fn handle_animator_action(
    engine: &mut EditorSession,
    action: AnimatorUiAction,
) -> (bool, bool) {
    match action {
        AnimatorUiAction::SyncControllerAsset { guid, asset } => {
            let old_compiled = engine
                .sim
                .animator_pipeline
                .assets
                .controller(guid)
                .map(|reg| reg.compiled.clone());
            let mut diagnostics = engine
                .sim
                .animator_pipeline
                .assets
                .compile_and_register_controller(guid, &asset);
            if let Some(reg) = engine.sim.animator_pipeline.assets.controller(guid) {
                let compiled = reg.compiled.clone();
                let ents: Vec<ae_ecs::Entity> = engine
                    .core
                    .world
                    .query::<(ae_ecs::Entity, &ae_plugin_api::Animator)>()
                    .iter()
                    .filter(|(_, anim)| anim.controller_guid == guid)
                    .map(|(ent, _)| ent)
                    .collect();
                for ent in ents {
                    if let Ok(anim) = engine.core.world.get_mut::<ae_plugin_api::Animator>(ent) {
                        match (&mut anim.runtime, old_compiled.as_ref()) {
                            (Some(rt), Some(old_c)) => {
                                reconcile_hot_reload(rt, old_c, &compiled, &mut diagnostics);
                            }
                            _ => {
                                anim.runtime = Some(AnimatorInstance::new(&compiled));
                            }
                        }
                    }
                }
            }
            if !diagnostics.is_empty() {
                log::warn!(
                    "Animator controller {} compiled with {} diagnostics",
                    guid,
                    diagnostics.len()
                );
            }
            engine.ui.tag_panel_redraw(PanelId::Animator);
            (false, false)
        }
        AnimatorUiAction::SyncOverrideAsset {
            override_guid,
            base_controller_guid,
            asset,
        } => {
            let diagnostics = engine
                .sim
                .animator_pipeline
                .assets
                .compile_and_register_override(override_guid, base_controller_guid, &asset);
            if !diagnostics.is_empty() {
                log::warn!(
                    "Animator override {} compiled with {} diagnostics",
                    override_guid,
                    diagnostics.len()
                );
            }
            engine.ui.tag_panel_redraw(PanelId::Animator);
            (false, false)
        }
        AnimatorUiAction::SetRuntimeBool {
            entity,
            param_guid,
            value,
        } => {
            apply_runtime_param(engine, entity, param_guid, |rt, pid| {
                rt.set_bool(pid, value)
            });
            (false, false)
        }
        AnimatorUiAction::SetRuntimeInt {
            entity,
            param_guid,
            value,
        } => {
            apply_runtime_param(engine, entity, param_guid, |rt, pid| rt.set_int(pid, value));
            (false, false)
        }
        AnimatorUiAction::SetRuntimeFloat {
            entity,
            param_guid,
            value,
        } => {
            apply_runtime_param(engine, entity, param_guid, |rt, pid| {
                rt.set_float(pid, value)
            });
            (false, false)
        }
        AnimatorUiAction::FireRuntimeTrigger { entity, param_guid } => {
            apply_runtime_param(engine, entity, param_guid, |rt, pid| rt.set_trigger(pid));
            (false, false)
        }
        AnimatorUiAction::ScrubEditPreview { entity, time_secs } => {
            let safe_t = if time_secs.is_finite() {
                time_secs.max(0.0)
            } else {
                0.0
            };
            if let Ok(player) = engine
                .core
                .world
                .get_mut::<ae_animation::AnimationPlayer>(entity)
            {
                player.current_time = safe_t;
                player.state = ae_animation::AnimationState::Paused;
                let dur = player
                    .current_clip
                    .as_ref()
                    .map(|c| c.duration)
                    .or_else(|| {
                        engine
                            .gizmos
                            .as_3d()
                            .and_then(|g3d| g3d.root_motion_clip.as_ref())
                            .map(|c| c.duration_secs)
                    })
                    .unwrap_or(1.0)
                    .max(0.05);
                if let Some(g3d) = engine.gizmos.as_3d_mut() {
                    g3d.root_motion_scrub_norm = (safe_t / dur).clamp(0.0, 1.0);
                }
                engine.ui.tag_panel_redraw(PanelId::Viewport);
                engine.ui.tag_panel_redraw(PanelId::AnimationTimeline);
                return (true, false);
            }
            (false, false)
        }
        AnimatorUiAction::SyncClip3DAsset { asset } => {
            if let Some(g3d) = engine.gizmos.as_3d_mut() {
                g3d.root_motion_clip = Some((*asset).clone());
            }
            engine.sim.animator_pipeline.assets.register_clip_3d(*asset);
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            engine.ui.tag_panel_redraw(PanelId::AnimationTimeline);
            (false, false)
        }
        AnimatorUiAction::SyncSpriteClip2D {
            controller_guid,
            clip,
        } => {
            let diags = engine
                .sim
                .animator_pipeline
                .assets
                .upsert_sprite_clip(controller_guid, &clip);
            if !diags.is_empty() {
                log::warn!(
                    "SpriteClip2D '{}' compiled with {} diagnostics",
                    clip.name,
                    diags.len()
                );
            }
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            engine.ui.tag_panel_redraw(PanelId::AnimationTimeline);
            (false, false)
        }
        AnimatorUiAction::SetRootMotionGizmoPreview {
            enabled,
            scrub_norm,
        } => {
            if let Some(g3d) = engine.gizmos.as_3d_mut() {
                g3d.root_motion_preview = enabled;
                g3d.root_motion_scrub_norm = if scrub_norm.is_finite() {
                    scrub_norm.clamp(0.0, 1.0)
                } else {
                    0.0
                };
            }
            engine.ui.tag_panel_redraw(PanelId::Viewport);
            (false, false)
        }
    }
}

fn apply_runtime_param<F>(
    engine: &mut EditorSession,
    entity: ae_ecs::Entity,
    param_guid: ae_animator::StableParamId,
    mutate: F,
) where
    F: FnOnce(&mut AnimatorInstance, ae_animator::ParamId),
{
    let Ok(anim_guid) = engine
        .core
        .world
        .inspect::<ae_plugin_api::Animator, _>(entity, |a| a.controller_guid)
    else {
        return;
    };
    let Some(param_id) = engine
        .sim
        .animator_pipeline
        .assets
        .controller(anim_guid)
        .and_then(|reg| reg.compiled.find_param_by_guid(param_guid))
    else {
        return;
    };
    if let Ok(anim) = engine.core.world.get_mut::<ae_plugin_api::Animator>(entity)
        && let Some(ref mut rt) = anim.runtime
    {
        mutate(rt, param_id);
        engine.ui.tag_panel_redraw(PanelId::Animator);
        engine.ui.tag_panel_redraw(PanelId::Viewport);
    }
}
