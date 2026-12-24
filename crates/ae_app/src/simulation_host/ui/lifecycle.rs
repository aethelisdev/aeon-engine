// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime motion FX state (`UiStateMachine`, `UiSpring`, `UiSpring2D`, `UiSharedElementMorph`,
//! `UiStaggerConfig`, `UiTextAnimator`) and `.aeuitemplate` instance resolution helpers owned by
//! [`UiRuntimeState`](super::UiRuntimeState).

use ae_ecs::{Entity, World};
use ae_plugin_api::UiScrollView;
use ae_plugin_api::{AssetGuid, EntityGuid, UiElement, UiPrefabInstanceLink, UiRenderTransform};
use ae_ui::core::dirty::UiDirtyTracker;
use ae_ui::core::reflection::UiPropertyValue;
use ae_ui::core::reflection::UiWidgetRegistry;
use ae_ui::reactive::template::{
    UiResolvedTemplateState, UiTemplateAsset, UiTemplateError, apply_template_to_world,
    compute_property_override_diff, resolve_template_instance,
};
use ae_ui::reactive::{
    ScrollDrivenAnimTrack, UiAnimPlayer, UiMotionPathSampler, UiPerGlyphSample,
    UiSharedElementMorph, UiSpring, UiSpring2D, UiStaggerConfig, UiStateMachine, UiTextAnimator,
};
use std::collections::BTreeMap;

/// Cohesive per-frame UI motion state uniting interruptible state machines, physical springs,
/// shared-element layout morphs, stagger delays, scroll-driven tracks, motion-path samplers,
/// additive opacity offsets, and per-glyph text animators.
#[derive(Debug, Clone, Default)]
pub struct UiMotionFxState {
    /// Named runtime [`UiStateMachine`] instances stepped each frame.
    pub state_machines: BTreeMap<String, UiStateMachine>,
    /// Entity-bound [`UiStateMachine`] instances applying stepped snapshots onto `world`.
    pub entity_state_machines: BTreeMap<Entity, UiStateMachine>,
    /// Per-entity scalar springs driving `UiElement::alpha`.
    pub springs: BTreeMap<Entity, UiSpring>,
    /// Per-entity 2D springs driving `UiRenderTransform::translation`.
    pub springs_2d: BTreeMap<Entity, UiSpring2D>,
    /// Active shared-element layout morphs driving `UiElement` position/size.
    pub morphs: BTreeMap<Entity, UiSharedElementMorph>,
    /// Active scroll-driven opacity tracks `(scroll_source_entity, target_entity, track)`.
    pub scroll_driven_tracks: Vec<(Entity, Entity, ScrollDrivenAnimTrack)>,
    /// Active arc-length motion paths `(target_entity, sampler, progress_0_to_1, speed_per_sec)`.
    pub motion_paths: Vec<(Entity, UiMotionPathSampler, f32, f32)>,
    /// Active additive opacity offsets `(target_entity, delta_alpha, weight)`.
    pub additive_alpha_offsets: Vec<(Entity, f32, f32)>,
    /// Optional sibling stagger curve and running clock in seconds.
    pub active_stagger: Option<UiStaggerConfig>,
    /// Sibling entity list driven progressively by [`Self::active_stagger`].
    pub stagger_targets: Vec<Entity>,
    /// Elapsed time feeding [`Self::active_stagger`] and [`Self::text_animators`].
    pub elapsed_sec: f32,
    /// Per-entity procedural text animators (`Typewriter`, `Wave`, `Shake`).
    pub text_animators: BTreeMap<Entity, UiTextAnimator>,
}

impl UiMotionFxState {
    /// Creates an empty motion state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates active stagger item progress `[0.0..1.0]` for sibling `index`.
    #[must_use]
    pub fn eval_stagger_item(&self, index: usize, reduce_motion: bool) -> f32 {
        self.active_stagger.map_or(1.0, |cfg| {
            cfg.item_progress(index, self.elapsed_sec, reduce_motion)
        })
    }

    /// Evaluates an entity's [`UiTextAnimator`] into caller-owned buffer `out`.
    pub fn sample_text_animator(
        &self,
        entity: Entity,
        glyph_count: usize,
        reduce_motion: bool,
        out: &mut Vec<UiPerGlyphSample>,
    ) -> bool {
        let Some(anim) = self.text_animators.get(&entity) else {
            out.clear();
            return false;
        };
        anim.evaluate(self.elapsed_sec, glyph_count, reduce_motion, out);
        true
    }

    /// Advances state machines, springs, morphs, stagger clock, and text animator clock by
    /// `dt_sec`, writing updated values directly into `world` and pruning finished morphs/dead
    /// entities.
    pub fn step(&mut self, world: &mut World, dt_sec: f32, reduce_motion: bool) {
        if dt_sec.is_finite() && dt_sec > 0.0 {
            self.elapsed_sec += dt_sec;
        }
        for sm in self.state_machines.values_mut() {
            let _ = sm.step(dt_sec, reduce_motion);
        }
        self.entity_state_machines
            .retain(|ent, _| world.contains(*ent));
        for (&ent, sm) in &mut self.entity_state_machines {
            let snap = sm.step(dt_sec, reduce_motion);
            let _ = world.mutate::<UiElement, _>(ent, |el| {
                el.alpha = snap.alpha.clamp(0.0, 1.0);
            });
            let _ = world.mutate::<UiRenderTransform, _>(ent, |rt| {
                rt.translation = snap.translation;
                rt.scale = snap.scale;
                rt.rotation_deg = snap.rotation_deg;
            });
        }
        self.springs.retain(|ent, _| world.contains(*ent));
        for (&ent, spring) in &mut self.springs {
            if spring.step(dt_sec, reduce_motion) {
                let alpha = spring.value.clamp(0.0, 1.0);
                let _ = world.mutate::<UiElement, _>(ent, |el| el.alpha = alpha);
            }
        }
        self.springs_2d.retain(|ent, _| world.contains(*ent));
        for (&ent, spring) in &mut self.springs_2d {
            if spring.step(dt_sec, reduce_motion) {
                let pos = [spring.x.value, spring.y.value];
                let _ = world.mutate::<UiRenderTransform, _>(ent, |rt| rt.translation = pos);
            }
        }
        self.morphs.retain(|&ent, morph| {
            if !world.contains(ent) {
                return false;
            }
            let rect = morph.step_rect(dt_sec, reduce_motion);
            let _ = world.mutate::<UiElement, _>(ent, |el| {
                el.anchored_position = [rect.min_x, rect.min_y];
                el.size_delta = [rect.width().max(0.0), rect.height().max(0.0)];
            });
            morph.elapsed_sec < morph.duration_sec
        });
        self.scroll_driven_tracks
            .retain(|(src, dst, _)| world.contains(*src) && world.contains(*dst));
        for &(src, dst, ref track) in &self.scroll_driven_tracks {
            if let Ok(scroll_y) = world.inspect::<UiScrollView, _>(src, |s| s.scroll_offset[1]) {
                let _ = UiAnimPlayer::apply_scroll_driven_alpha(
                    world,
                    dst,
                    track,
                    scroll_y,
                    reduce_motion,
                );
            }
        }
        let safe_dt = if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            0.0
        };
        self.motion_paths
            .retain(|(ent, _, _, _)| world.contains(*ent));
        for (ent, sampler, progress, speed) in &mut self.motion_paths {
            let s = if speed.is_finite() { *speed } else { 0.0 };
            *progress = (*progress + s * safe_dt).clamp(0.0, 1.0);
            let _ = UiAnimPlayer::apply_motion_path_transform(
                world,
                *ent,
                sampler,
                *progress,
                reduce_motion,
            );
        }
        self.additive_alpha_offsets
            .retain(|(ent, _, _)| world.contains(*ent));
        for &(ent, delta_alpha, weight) in &self.additive_alpha_offsets {
            let _ =
                UiAnimPlayer::apply_additive_alpha(world, ent, delta_alpha, weight, reduce_motion);
        }
        self.text_animators.retain(|ent, _| world.contains(*ent));
        self.stagger_targets.retain(|ent| world.contains(*ent));
        if self.active_stagger.is_some() {
            for idx in 0..self.stagger_targets.len() {
                let ent = self.stagger_targets[idx];
                let progress = self.eval_stagger_item(idx, reduce_motion);
                let _ = world.mutate::<UiElement, _>(ent, |el| el.alpha = progress);
            }
        }
    }

    /// Clears all transient motion instances and resets the clock.
    pub fn clear(&mut self) {
        self.state_machines.clear();
        self.entity_state_machines.clear();
        self.springs.clear();
        self.springs_2d.clear();
        self.morphs.clear();
        self.scroll_driven_tracks.clear();
        self.motion_paths.clear();
        self.additive_alpha_offsets.clear();
        self.active_stagger = None;
        self.stagger_targets.clear();
        self.elapsed_sec = 0.0;
        self.text_animators.clear();
    }
}

/// Resolves every [`UiPrefabInstanceLink`] in `world` against registered `templates`.
pub fn resolve_world_template_instances(
    world: &World,
    templates: &BTreeMap<AssetGuid, UiTemplateAsset>,
) -> Vec<(Entity, UiResolvedTemplateState)> {
    let mut out = Vec::new();
    for (ent, link) in world.query::<(Entity, &UiPrefabInstanceLink)>().iter() {
        let Some(template) = templates.get(&link.template_asset) else {
            continue;
        };
        if let Ok(resolved) = resolve_template_instance(template, link) {
            out.push((ent, resolved));
        }
    }
    out
}

/// Applies outdated [`UiPrefabInstanceLink`] instances in `world` whose
/// `applied_template_revision != template.revision`, delegating directly to
/// [`apply_template_to_world`] and preserving all instance overrides.
///
/// Maps each template node GUID to its live entity via `node_maps` (falling back to the root
/// instance entity when the template defines a single node or maps the instance's GUID).
pub fn apply_stale_world_template_instances(
    world: &mut World,
    templates: &BTreeMap<AssetGuid, UiTemplateAsset>,
    node_maps: &BTreeMap<Entity, BTreeMap<EntityGuid, Entity>>,
    registry: &UiWidgetRegistry,
    mut dirty_tracker: Option<&mut UiDirtyTracker>,
) -> usize {
    let candidates: Vec<(Entity, AssetGuid, u64)> = world
        .query::<(Entity, &UiPrefabInstanceLink)>()
        .iter()
        .map(|(ent, link)| (ent, link.template_asset, link.applied_template_revision))
        .collect();
    let mut updated = 0usize;
    for (ent, template_guid, applied_rev) in candidates {
        let Some(template) = templates.get(&template_guid) else {
            continue;
        };
        if applied_rev == template.revision {
            continue;
        }
        let Ok(mut link) = world.get_cloned::<UiPrefabInstanceLink>(ent) else {
            continue;
        };
        let fallback_map;
        let map = if let Some(explicit) = node_maps.get(&ent) {
            explicit
        } else {
            fallback_map = template
                .nodes
                .first()
                .map(|root| BTreeMap::from([(root.guid, ent)]))
                .unwrap_or_default();
            &fallback_map
        };
        if apply_template_to_world(
            template,
            &mut link,
            map,
            world,
            registry,
            dirty_tracker.as_deref_mut(),
        )
        .is_ok()
        {
            let _ = world.mutate::<UiPrefabInstanceLink, _>(ent, |dst| *dst = link);
            updated += 1;
        }
    }
    updated
}

/// Applies minimal override diff tracking onto a [`UiPrefabInstanceLink`] against `template`.
pub fn record_template_override_diff(
    template: &UiTemplateAsset,
    link: &mut UiPrefabInstanceLink,
    target_node_guid: EntityGuid,
    component_name: &str,
    property_name: &str,
    edited_value: &UiPropertyValue,
) -> Result<bool, UiTemplateError> {
    compute_property_override_diff(
        template,
        link,
        target_node_guid,
        component_name,
        property_name,
        edited_value,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_plugin_api::UiRect;
    use ae_ui::reactive::{
        UiEasing, UiPerGlyphEffectKind, UiSpringConfig, UiStateSnapshot, UiVisualState,
    };

    #[test]
    fn test_motion_fx_state_steps_sm_springs_morph_stagger_and_text_fx() {
        let mut world = World::new();
        let ent = world.spawn((UiElement::default(), UiRenderTransform::default()));

        let mut fx = UiMotionFxState::new();
        let mut sm = UiStateMachine::new(UiStateSnapshot::default());
        sm.define_state(
            UiVisualState::Hover,
            UiStateSnapshot {
                alpha: 0.5,
                ..UiStateSnapshot::default()
            },
        );
        assert!(sm.transition_to(UiVisualState::Hover, false));
        fx.state_machines.insert("btn".to_string(), sm);

        let mut sp = UiSpring::new(0.0, UiSpringConfig::default());
        sp.set_target(0.8);
        fx.springs.insert(ent, sp);

        let mut sp2 = UiSpring2D::new([0.0, 0.0], UiSpringConfig::default());
        sp2.set_target([20.0, 10.0]);
        fx.springs_2d.insert(ent, sp2);

        fx.morphs.insert(
            ent,
            UiSharedElementMorph::new(
                UiRect::new(0.0, 0.0, 10.0, 10.0),
                UiRect::new(50.0, 20.0, 110.0, 60.0),
                0.2,
                UiEasing::Linear,
            ),
        );
        fx.active_stagger = Some(UiStaggerConfig::default());
        fx.text_animators.insert(
            ent,
            UiTextAnimator::with_effects(vec![UiPerGlyphEffectKind::Typewriter {
                chars_per_sec: 10.0,
            }]),
        );

        fx.step(&mut world, 0.1, false);
        assert!(!fx.morphs.is_empty());
        assert!(fx.eval_stagger_item(0, false) > 0.0);
        let mut samples = Vec::new();
        assert!(fx.sample_text_animator(ent, 4, false, &mut samples));
        assert_eq!(samples.len(), 4);

        // Reduce motion snaps morphs/springs/stagger cleanly and finishes morphs.
        fx.step(&mut world, 0.016, true);
        assert!(fx.morphs.is_empty());
        assert!((world.get_copied::<UiElement>(ent).expect("el").alpha - 0.8).abs() < 1e-4);
        assert_eq!(fx.eval_stagger_item(10, true), 1.0);

        fx.clear();
        assert!(fx.state_machines.is_empty());
    }

    #[test]
    fn test_entity_sm_scroll_driven_motion_path_additive_and_stale_template_sync() {
        use ae_ui::core::ArcLengthPath;

        let mut world = World::new();
        let scroll_ent = world.spawn((UiScrollView {
            scroll_offset: [0.0, 50.0],
            content_size: [100.0, 300.0],
            viewport_size: [100.0, 100.0],
            ..UiScrollView::default()
        },));
        let target = world.spawn((UiElement::default(), UiRenderTransform::default()));
        let dead = world.spawn((UiElement::default(),));
        let _ = world.despawn(dead);

        let mut fx = UiMotionFxState::new();
        let mut esm = UiStateMachine::new(UiStateSnapshot::default());
        esm.define_state(
            UiVisualState::Pressed,
            UiStateSnapshot {
                translation: [10.0, 20.0],
                alpha: 0.4,
                ..UiStateSnapshot::default()
            },
        );
        assert!(esm.transition_to(UiVisualState::Pressed, true));
        fx.entity_state_machines.insert(target, esm);

        fx.scroll_driven_tracks.push((
            scroll_ent,
            target,
            ScrollDrivenAnimTrack {
                start_offset: 0.0,
                end_offset: 100.0,
                easing: UiEasing::Linear,
                from_value: [1.0, 0.0, 0.0, 0.0],
                to_value: [0.2, 0.0, 0.0, 0.0],
            },
        ));
        fx.motion_paths.push((
            target,
            UiMotionPathSampler::new(
                ArcLengthPath::from_polyline(&[[0.0, 0.0], [100.0, 0.0]]),
                UiEasing::Linear,
                false,
            ),
            0.0,
            1.0,
        ));
        fx.additive_alpha_offsets.push((target, 0.2, 1.0));
        // Dead entity entry is pruned cleanly without panicking.
        fx.additive_alpha_offsets.push((dead, -0.5, 1.0));

        fx.step(&mut world, 0.5, false);
        assert_eq!(fx.additive_alpha_offsets.len(), 1);
        let rt = world.get_copied::<UiRenderTransform>(target).expect("rt");
        assert!((rt.translation[0] - 50.0).abs() < 1e-3);
        let alpha = world.get_copied::<UiElement>(target).expect("el").alpha;
        // scroll_driven sets 0.6, additive adds 0.2 => 0.8
        assert!((alpha - 0.8).abs() < 1e-3);

        // Stale template propagation updates non-overridden property and bumps applied revision.
        let template_guid = AssetGuid::from_raw(0x101);
        let node_guid = EntityGuid::from_raw(0x202);
        let mut template = UiTemplateAsset::new(template_guid, "Card", node_guid, "Root");
        template.nodes[0]
            .components
            .entry("UiPanel".to_string())
            .or_default()
            .insert("corner_radius".to_string(), UiPropertyValue::Float(14.0));
        template.revision = 3;

        let link_ent = world.spawn((
            UiElement::default(),
            ae_plugin_api::UiPanel::default(),
            UiPrefabInstanceLink::new(template_guid),
        ));
        let mut templates = BTreeMap::new();
        templates.insert(template_guid, template);
        let node_maps = BTreeMap::new();
        let mut registry = UiWidgetRegistry::new();
        ae_ui::prelude::register_atomic_widgets(&mut registry);

        let updated = apply_stale_world_template_instances(
            &mut world, &templates, &node_maps, &registry, None,
        );
        assert_eq!(updated, 1);
        let applied_panel = world
            .get_copied::<ae_plugin_api::UiPanel>(link_ent)
            .expect("link panel");
        assert!((applied_panel.corner_radius - 14.0).abs() < 1e-4);
        assert_eq!(
            world
                .get_cloned::<UiPrefabInstanceLink>(link_ent)
                .expect("link")
                .applied_template_revision,
            3
        );
    }
}
