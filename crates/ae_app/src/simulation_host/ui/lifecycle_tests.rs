// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for `UiMotionFxState` and template instance resolution.

use super::lifecycle::*;
use ae_ecs::World;
use ae_plugin_api::{
    AssetGuid, EntityGuid, Parent, UiElement, UiPrefabInstanceLink, UiRenderTransform, UiScrollView,
};
use ae_ui::core::reflection::{UiPropertyValue, UiWidgetRegistry};
use ae_ui::reactive::template::UiTemplateAsset;
use ae_ui::reactive::{
    ScrollDrivenAnimTrack, UiMotionPathSampler, UiSharedElementMorph, UiSpring, UiSpring2D,
    UiStaggerConfig, UiStateMachine, UiTextAnimator,
};
use std::collections::BTreeMap;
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
            &mut world, &templates, &node_maps, None, &registry, None,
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

    #[test]
    fn instantiate_template_populates_node_maps_binds_slots_and_reapplies_on_same_revision() {
        let tpl_guid = AssetGuid::from_raw(0x700);
        let root_guid = EntityGuid::from_raw(0x701);
        let slot_guid = EntityGuid::from_raw(0x702);
        let content_guid = EntityGuid::from_raw(0x703);

        let mut tpl = UiTemplateAsset::new(tpl_guid, "Dialog", root_guid, "Root");
        tpl.revision = 1;
        let mut slot_node = ae_ui::reactive::template::UiTemplateNodeSnapshot::new(
            slot_guid,
            Some(root_guid),
            "Body",
        );
        slot_node.slot = Some(ae_plugin_api::UiSlot {
            slot_name: "body".to_owned(),
            default_empty_visible: false,
        });
        tpl.nodes.push(slot_node);

        let mut world = World::new();
        let content_ent = world.spawn((UiElement::default(), EntityGuid(content_guid.0)));
        let mut templates = BTreeMap::from([(tpl_guid, tpl)]);
        let mut node_maps = BTreeMap::new();
        let mut digests = BTreeMap::new();
        let registry = super::super::widgets::app_ui_widget_registry();

        let (root_ent, spawned_map) = instantiate_template_into_world(
            &mut world,
            templates.get(&tpl_guid).expect("tpl"),
            &mut node_maps,
            &mut digests,
            &registry,
            None,
        )
        .expect("instantiated");
        assert_eq!(node_maps.get(&root_ent).expect("map").len(), 2);
        let slot_ent = spawned_map[&slot_guid];
        assert!(
            !world
                .get_copied::<UiElement>(slot_ent)
                .expect("slot")
                .visible
        );

        // Bind external content at the EXACT SAME template revision (revision == 1).
        let mut sync_ctx = TemplateSyncContext {
            templates: &templates,
            node_maps: &node_maps,
            link_digests: &mut digests,
            registry: &registry,
            dirty_tracker: None,
        };
        assert!(bind_template_instance_slot(
            &mut world,
            root_ent,
            "body",
            content_guid,
            &mut sync_ctx,
        ));
        assert!(
            world
                .get_copied::<UiElement>(slot_ent)
                .expect("slot")
                .visible
        );
        assert_eq!(
            world.get_copied::<Parent>(content_ent).expect("parent").0,
            slot_ent
        );
        assert_eq!(
            world
                .get_cloned::<UiPrefabInstanceLink>(root_ent)
                .expect("link")
                .slot_bindings,
            vec![("body".to_owned(), content_guid)]
        );

        // Negative / idempotency check: with unchanged revision and digest, zero re-applies occur.
        assert_eq!(
            apply_stale_world_template_instances(
                &mut world,
                &templates,
                &node_maps,
                Some(&mut digests),
                &registry,
                None,
            ),
            0
        );
        // Unknown instance entity safely returns false.
        let mut bad_ctx = TemplateSyncContext {
            templates: &templates,
            node_maps: &node_maps,
            link_digests: &mut digests,
            registry: &registry,
            dirty_tracker: None,
        };
        assert!(!bind_template_instance_slot(
            &mut world,
            content_ent,
            "body",
            content_guid,
            &mut bad_ctx,
        ));
        let _ = templates.remove(&tpl_guid);
    }
}
