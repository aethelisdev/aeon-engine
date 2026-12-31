// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unified scene component registry combining core `ae_plugin_api` components with
//! higher-level animation (`AnimationPlayer`, `Skeleton`), audio, and `ae_ui` extension
//! (`UiLayoutFlow`, `UiStyleRef`, `UiLocalizedText`) components.

use ae_ecs::ComponentRegistry;
use std::sync::OnceLock;

/// Returns the shared process-wide [`ComponentRegistry`] covering all serializable
/// scene, animation, audio, and `ae_ui` extension components.
pub fn scene_component_registry() -> &'static ComponentRegistry {
    static REGISTRY: OnceLock<ComponentRegistry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut registry = ComponentRegistry::new();
        ae_plugin_api::register_engine_components(&mut registry);
        ae_ui::register_ui_extension_components(&mut registry);
        registry.register_with_default::<ae_animation::AnimationPlayer>(
            "AnimationPlayer",
            ae_animation::AnimationPlayer::default,
        );
        registry.register_with_default::<ae_animation::Skeleton>(
            "Skeleton",
            ae_animation::Skeleton::default,
        );
        registry.register_with_default::<ae_2d::skeleton::MeshSkin2D>(
            "MeshSkin2D",
            ae_2d::skeleton::MeshSkin2D::default,
        );
        registry.register_with_default::<ae_audio::AudioSource>(
            "AudioSource",
            ae_audio::AudioSource::default,
        );
        registry.register_with_default::<ae_audio::AudioListener>(
            "AudioListener",
            ae_audio::AudioListener::default,
        );
        registry
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ecs::{World, component_type_hash};

    #[test]
    fn test_scene_registry_roundtrips_animation_and_audio_components() {
        let registry = scene_component_registry();
        for required in [
            "AnimationPlayer",
            "Skeleton",
            "MeshSkin2D",
            "AudioSource",
            "AudioListener",
        ] {
            assert!(
                registry.get_by_name(required).is_some(),
                "{required} must be registered in scene_component_registry"
            );
        }

        let mut world = World::new();
        let player = ae_animation::AnimationPlayer {
            speed: 2.25,
            ..Default::default()
        };
        let skel = ae_animation::Skeleton::from_joints(vec![ae_animation::Joint::new(
            "Root",
            None,
            Default::default(),
            Default::default(),
        )]);
        let src_ent = world.spawn((player, skel));

        let player_handler = registry
            .get_by_name("AnimationPlayer")
            .expect("AnimationPlayer handler");
        let skel_handler = registry.get_by_name("Skeleton").expect("Skeleton handler");

        let player_bytes = player_handler
            .capture(&world, src_ent)
            .expect("capture AnimationPlayer");
        let skel_bytes = skel_handler
            .capture(&world, src_ent)
            .expect("capture Skeleton");

        let dst_ent = world.spawn(());
        player_handler
            .apply_versioned(
                &mut world,
                dst_ent,
                player_handler.schema_version(),
                &player_bytes,
            )
            .expect("restore AnimationPlayer");
        skel_handler
            .apply_versioned(
                &mut world,
                dst_ent,
                skel_handler.schema_version(),
                &skel_bytes,
            )
            .expect("restore Skeleton");

        let restored_speed = world
            .inspect::<ae_animation::AnimationPlayer, _>(dst_ent, |p| p.speed)
            .expect("restored AnimationPlayer");
        assert!((restored_speed - 2.25).abs() < 1e-6);
        let joint_count = world
            .inspect::<ae_animation::Skeleton, _>(dst_ent, |s| s.len())
            .expect("restored Skeleton");
        assert_eq!(joint_count, 1);

        // Unknown hash must fail lookup safely without panicking
        assert!(
            registry
                .get_by_type_hash(component_type_hash("NonExistentSceneComponent"))
                .is_none()
        );
    }

    #[test]
    fn test_scene_registry_roundtrips_ui_extension_components() {
        let registry = scene_component_registry();
        let known = registry.known_type_hashes();
        for required in ["UiLayoutFlow", "UiStyleRef", "UiLocalizedText"] {
            assert!(
                registry.get_by_name(required).is_some(),
                "{required} must be registered in scene_component_registry"
            );
            assert!(
                known.contains(&component_type_hash(required)),
                "{required} hash must appear in known_type_hashes"
            );
        }

        let flow = ae_ui::core::UiLayoutFlow {
            kind: ae_ui::core::UiLayoutFlowKind::Grid { columns: 3 },
            spacing: 12.0,
            cross_spacing: 6.0,
            ..Default::default()
        };
        let style_ref = ae_ui::reactive::style::UiStyleRef {
            element_type: "UiButton".to_owned(),
            style_id: Some("confirm".to_owned()),
            classes: vec!["primary".to_owned(), "large".to_owned()],
            ..Default::default()
        };
        let loc_text = ae_ui::reactive::localization::UiLocalizedText {
            table_key: "menu.confirm".to_owned(),
            args: vec!["OK".to_owned()],
            fallback_text: "Confirm".to_owned(),
            ..Default::default()
        };

        let mut world = World::new();
        let src_ent = world.spawn((flow, style_ref, loc_text));
        let dst_ent = world.spawn(());

        for name in ["UiLayoutFlow", "UiStyleRef", "UiLocalizedText"] {
            let handler = registry.get_by_name(name).expect("handler");
            let bytes = handler.capture(&world, src_ent).expect("capture");
            handler
                .apply_versioned(&mut world, dst_ent, handler.schema_version(), &bytes)
                .expect("restore");
        }

        let restored_flow = world
            .inspect::<ae_ui::core::UiLayoutFlow, _>(dst_ent, |f| {
                (f.kind, f.spacing, f.cross_spacing)
            })
            .expect("restored UiLayoutFlow");
        assert_eq!(
            restored_flow.0,
            ae_ui::core::UiLayoutFlowKind::Grid { columns: 3 }
        );
        assert!((restored_flow.1 - 12.0).abs() < 1e-6);
        assert!((restored_flow.2 - 6.0).abs() < 1e-6);

        let restored_style = world
            .inspect::<ae_ui::reactive::style::UiStyleRef, _>(dst_ent, |s| {
                (
                    s.element_type.clone(),
                    s.style_id.clone(),
                    s.classes.clone(),
                )
            })
            .expect("restored UiStyleRef");
        assert_eq!(restored_style.0, "UiButton");
        assert_eq!(restored_style.1.as_deref(), Some("confirm"));
        assert_eq!(restored_style.2, vec!["primary", "large"]);

        let restored_loc = world
            .inspect::<ae_ui::reactive::localization::UiLocalizedText, _>(dst_ent, |l| {
                (l.table_key.clone(), l.args.clone(), l.fallback_text.clone())
            })
            .expect("restored UiLocalizedText");
        assert_eq!(restored_loc.0, "menu.confirm");
        assert_eq!(restored_loc.1, vec!["OK"]);
        assert_eq!(restored_loc.2, "Confirm");

        // Negative / malformed payload must be rejected safely without attaching component.
        let bad_ent = world.spawn(());
        let flow_handler = registry.get_by_name("UiLayoutFlow").expect("flow handler");
        assert!(
            flow_handler
                .apply_versioned(&mut world, bad_ent, flow_handler.schema_version(), &[0xFF])
                .is_err()
        );
        assert!(!world.has::<ae_ui::core::UiLayoutFlow>(bad_ent));
    }
}
