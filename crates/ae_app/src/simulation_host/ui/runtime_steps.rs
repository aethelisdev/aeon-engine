// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Per-frame screen lifecycle event forwarding and animation timeline stepping helpers for
//! `UiRuntimeState`.

use super::runtime::UiRuntimeState;
use ae_ecs::World;
#[cfg(feature = "scripting")]
use ae_scripting::UiScriptEvent;
use ae_ui::flow::UiScreenLifecycleEvent;

impl UiRuntimeState {
    /// Translates ScreenFlow lifecycle transitions into queued script events when scripting is active.
    pub fn push_screen_lifecycle_events(
        &mut self,
        world: &World,
        events: Vec<UiScreenLifecycleEvent>,
    ) {
        if events.is_empty() {
            return;
        }
        #[cfg(feature = "scripting")]
        let listeners: Vec<u64> = {
            let mut list: Vec<u64> = world
                .query::<(ae_ecs::Entity, &ae_plugin_api::ScriptStack)>()
                .iter()
                .map(|(e, _)| e.to_bits().get())
                .collect();
            list.sort_unstable();
            list
        };
        #[cfg(not(feature = "scripting"))]
        let _ = world;
        for ev in events {
            let (route, entered) = match ev {
                UiScreenLifecycleEvent::Activated { screen_id } => (screen_id, true),
                UiScreenLifecycleEvent::Deactivated { screen_id } => (screen_id, false),
                UiScreenLifecycleEvent::PreloadRequested { screen_id, assets } => {
                    self.assets_meta.record_screen_preload_with_budget(
                        self.quality_tier,
                        screen_id,
                        assets,
                    );
                    continue;
                }
                UiScreenLifecycleEvent::UnloadRequested { screen_id, .. } => {
                    self.assets_meta.preloaded_screens.remove(&screen_id);
                    continue;
                }
            };
            #[cfg(feature = "scripting")]
            for &listener_entity_bits in &listeners {
                self.pending_script_events
                    .push(UiScriptEvent::ScreenTransition {
                        listener_entity_bits,
                        route: route.clone(),
                        entered,
                    });
            }
            #[cfg(not(feature = "scripting"))]
            let _ = (route, entered);
        }
    }

    /// Advances all active UI timeline players by `dt_sec`, routes fired animation events as
    /// `UiActionTrigger::Custom` triggers, and prunes completed non-looping clips.
    pub fn step_animations(&mut self, world: &mut World, dt_sec: f32) {
        let reduce_motion = self.reduce_motion;
        let widget_registry = &self.widget_registry;
        let dirty_tracker = &mut self.dirty_tracker;
        let recorded_events = &mut self.recorded_anim_events;
        let mut fired_batch: Vec<(u64, String)> = Vec::new();
        self.active_anims.retain(|&(entity_bits, _), player| {
            let report = player.step(
                dt_sec,
                reduce_motion,
                world,
                widget_registry,
                Some(dirty_tracker),
            );
            for ev in report.fired_events {
                fired_batch.push((entity_bits, ev.event_name.clone()));
                recorded_events.push((entity_bits, ev.event_name, ev.payload));
            }
            !report.finished
        });
        for (entity_bits, event_name) in fired_batch {
            let source_entity = std::num::NonZeroU64::new(entity_bits)
                .and_then(|nz| ae_ecs::Entity::from_bits(nz.get()));
            super::widget_dispatch::dispatch_ui_trigger_event(
                world,
                self,
                source_entity,
                ae_ui::flow::UiActionTrigger::Custom {
                    name: event_name.clone(),
                },
                Some(event_name),
            );
        }
    }

    /// Drains animation event records emitted by [`Self::step_animations`] since the last drain.
    pub fn drain_recorded_anim_events(&mut self) -> Vec<(u64, String, String)> {
        std::mem::take(&mut self.recorded_anim_events)
    }

    /// Selectively removes entity-bound UI runtime references (screen roots, modal/input layers,
    /// focus, hover, drag, hold, dirty records, scroll inertia, motion FX, active animations,
    /// pending script events, template node maps, and interaction pointers) for despawned entities
    /// while preserving persistent HUDs, loading screens, bindings, themes, and localization.
    pub fn prune_despawned_entities(&mut self, world: &World) -> usize {
        let mut pruned = 0usize;
        let before_roots = self.screen_roots.len();
        self.screen_roots.retain(|_, &mut ent| world.contains(ent));
        pruned += before_roots - self.screen_roots.len();
        if before_roots > 0 && self.screen_roots.is_empty() {
            self.screen_flow = None;
        }

        pruned += self.layers.prune_despawned_entities(world);
        pruned += self.focus.prune_despawned_entities(world);
        pruned += self.interaction.prune_despawned_entities(world);
        pruned += self.dirty_tracker.prune_despawned_entities(world);

        let before_inertia = self.scroll_inertia.axes.len();
        self.scroll_inertia
            .axes
            .retain(|&ent, _| world.contains(ent));
        pruned += before_inertia - self.scroll_inertia.axes.len();

        let fx = &mut self.motion_fx;
        let before_fx = fx.state_machine_bindings.len()
            + fx.entity_state_machines.len()
            + fx.springs.len()
            + fx.springs_2d.len()
            + fx.morphs.len()
            + fx.scroll_driven_tracks.len()
            + fx.motion_paths.len()
            + fx.additive_alpha_offsets.len()
            + fx.stagger_targets.len()
            + fx.text_animators.len();
        fx.state_machine_bindings
            .retain(|&ent, _| world.contains(ent));
        fx.entity_state_machines
            .retain(|&ent, _| world.contains(ent));
        fx.springs.retain(|&ent, _| world.contains(ent));
        fx.springs_2d.retain(|&ent, _| world.contains(ent));
        fx.morphs.retain(|&ent, _| world.contains(ent));
        fx.scroll_driven_tracks
            .retain(|(src, dst, _)| world.contains(*src) && world.contains(*dst));
        fx.motion_paths
            .retain(|(ent, _, _, _)| world.contains(*ent));
        fx.additive_alpha_offsets
            .retain(|(ent, _, _)| world.contains(*ent));
        fx.stagger_targets.retain(|&ent| world.contains(ent));
        fx.text_animators.retain(|&ent, _| world.contains(ent));
        let after_fx = fx.state_machine_bindings.len()
            + fx.entity_state_machines.len()
            + fx.springs.len()
            + fx.springs_2d.len()
            + fx.morphs.len()
            + fx.scroll_driven_tracks.len()
            + fx.motion_paths.len()
            + fx.additive_alpha_offsets.len()
            + fx.stagger_targets.len()
            + fx.text_animators.len();
        pruned += before_fx - after_fx;

        let before_anims = self.active_anims.len();
        self.active_anims.retain(|&(bits, _), _| {
            ae_ecs::Entity::from_bits(bits).is_some_and(|e| world.contains(e))
        });
        pruned += before_anims - self.active_anims.len();

        #[cfg(feature = "scripting")]
        {
            let before_ev = self.pending_script_events.len();
            self.pending_script_events.retain(|ev| {
                let bits = ev.target_entity_bits();
                bits == 0 || ae_ecs::Entity::from_bits(bits).is_some_and(|e| world.contains(e))
            });
            pruned += before_ev - self.pending_script_events.len();
        }

        let before_maps = self.template_node_maps.len();
        self.template_node_maps.retain(|&root, inner| {
            if !world.contains(root) {
                return false;
            }
            inner.retain(|_, &mut node| world.contains(node));
            true
        });
        pruned += before_maps - self.template_node_maps.len();

        let before_digests = self.template_link_digests.len();
        self.template_link_digests
            .retain(|&ent, _| world.contains(ent));
        pruned += before_digests - self.template_link_digests.len();

        if pruned > 0 {
            self.layout_dirty = true;
        }
        pruned
    }
}
