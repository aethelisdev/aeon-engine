// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime motion FX state (`UiStateMachine`, `UiSpring`, `UiSpring2D`, `UiSharedElementMorph`,
//! `UiStaggerConfig`, `UiTextAnimator`) and `.aeuitemplate` instance resolution helpers owned by
//! [`UiRuntimeState`](super::UiRuntimeState).

use ae_ecs::{Entity, World};
use ae_plugin_api::{AssetGuid, EntityGuid, UiElement, UiPrefabInstanceLink, UiRenderTransform};
use ae_ui::core::reflection::UiPropertyValue;
use ae_ui::reactive::template::{
    UiResolvedTemplateState, UiTemplateAsset, UiTemplateError, compute_property_override_diff,
    resolve_template_instance,
};
use ae_ui::reactive::{
    UiPerGlyphSample, UiSharedElementMorph, UiSpring, UiSpring2D, UiStaggerConfig, UiStateMachine,
    UiTextAnimator,
};
use std::collections::BTreeMap;

/// Cohesive per-frame UI motion state uniting interruptible state machines, physical springs,
/// shared-element layout morphs, stagger delays, and per-glyph text animators.
#[derive(Debug, Clone, Default)]
pub struct UiMotionFxState {
    /// Named runtime [`UiStateMachine`] instances stepped each frame.
    pub state_machines: BTreeMap<String, UiStateMachine>,
    /// Per-entity scalar springs driving `UiElement::alpha`.
    pub springs: BTreeMap<Entity, UiSpring>,
    /// Per-entity 2D springs driving `UiRenderTransform::translation`.
    pub springs_2d: BTreeMap<Entity, UiSpring2D>,
    /// Active shared-element layout morphs driving `UiElement` position/size.
    pub morphs: BTreeMap<Entity, UiSharedElementMorph>,
    /// Optional sibling stagger curve and running clock in seconds.
    pub active_stagger: Option<UiStaggerConfig>,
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
        self.text_animators.retain(|ent, _| world.contains(*ent));
    }

    /// Clears all transient motion instances and resets the clock.
    pub fn clear(&mut self) {
        self.state_machines.clear();
        self.springs.clear();
        self.springs_2d.clear();
        self.morphs.clear();
        self.active_stagger = None;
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
}
