// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests verifying all 7 2D physics inspector component cards and
//! action emission contracts without imperative `let` violations.

use ae_editor_ui::ui::iris_bridge::inspector::components::{
    draw_character_controller_2d_card, draw_collider_2d_card_with_settings,
    draw_constant_force_2d_card, draw_effector_2d_card, draw_joint_2d_card, draw_rigidbody_2d_card,
    draw_velocity_2d_card,
};
use ae_editor_ui::ui::{EngineUiAction, Physics2DUiAction};
use ae_plugin_api::{
    AssetGuid, CharacterController2D, Collider2D, ColliderShape2D, ConstantForce2D, Effector2D,
    EntityGuid, Joint2D, Name, Physics2DSettings, PhysicsMaterial2DAsset, RigidBody2D,
    SpriteRenderer, Velocity2D,
};
use irisui::core::{InteractionEvent, MouseButton, UiTree};
use irisui::prelude::UiScope;
use irisui::workbench::ActionBus;

#[test]
fn test_all_seven_2d_physics_inspector_cards_render_and_negative_empty_entity() {
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let mut world = ae_ecs::World::new();
    let empty_entity = world.spawn((Name("Empty".to_string()),));

    let full_entity = world.spawn((
        Name("Hero2D".to_string()),
        EntityGuid(100),
        RigidBody2D::default(),
        Velocity2D::default(),
        ConstantForce2D::default(),
        Collider2D {
            shape: ColliderShape2D::Polygon {
                points: vec![[-0.5, -0.5], [0.5, -0.5], [0.0, 0.5]],
                edge_radius: 0.02,
            },
            ..Default::default()
        },
        Joint2D {
            broken: true,
            reaction_force: [12.0, -4.0],
            ..Default::default()
        },
        Effector2D::default(),
        CharacterController2D {
            is_grounded: true,
            time_since_grounded: 0.0,
            ..Default::default()
        },
        SpriteRenderer::default(),
    ));

    let mut settings = Physics2DSettings::default();
    let mat_guid = AssetGuid::from_raw(77);
    settings
        .materials
        .insert(mat_guid, PhysicsMaterial2DAsset::default());

    let mut bus = ActionBus::<EngineUiAction>::new();

    // Negative case: entity without any 2D physics components produces zero cards and zero actions
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_rigidbody_2d_card(&mut scope, &world, empty_entity, &mut bus);
        draw_velocity_2d_card(&mut scope, &world, empty_entity, &mut bus);
        draw_constant_force_2d_card(&mut scope, &world, empty_entity, &mut bus);
        draw_collider_2d_card_with_settings(
            &mut scope,
            &world,
            empty_entity,
            Some(&settings),
            &mut bus,
        );
        draw_joint_2d_card(&mut scope, &world, empty_entity, &mut bus);
        draw_effector_2d_card(&mut scope, &world, empty_entity, &mut bus);
        draw_character_controller_2d_card(&mut scope, &world, empty_entity, &mut bus);
    }
    assert_eq!(bus.drain().count(), 0);
    assert!(
        tree.iter()
            .all(|(_, n)| n.name.as_deref() != Some("RigidBody2DCard"))
    );

    // Positive case: full entity renders all 7 cards cleanly
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_rigidbody_2d_card(&mut scope, &world, full_entity, &mut bus);
        draw_velocity_2d_card(&mut scope, &world, full_entity, &mut bus);
        draw_constant_force_2d_card(&mut scope, &world, full_entity, &mut bus);
        draw_collider_2d_card_with_settings(
            &mut scope,
            &world,
            full_entity,
            Some(&settings),
            &mut bus,
        );
        draw_joint_2d_card(&mut scope, &world, full_entity, &mut bus);
        draw_effector_2d_card(&mut scope, &world, full_entity, &mut bus);
        draw_character_controller_2d_card(&mut scope, &world, full_entity, &mut bus);
    }

    for expected_card in [
        "RigidBody2DCard",
        "Velocity2DCard",
        "ConstantForce2DCard",
        "Collider2DCard",
        "Joint2DCard",
        "Effector2DCard",
        "CharacterController2DCard",
    ] {
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some(expected_card)),
            "Expected card node '{expected_card}' to be rendered"
        );
    }

    // Verify clicking Auto Outline and Auto Configure Anchors emits exact Physics2DUiAction intents
    let outline_tag =
        UiScope::new(&mut tree, root).tag_for("Auto Outline from Sprite##col2d_outline");
    let anchor_tag = UiScope::new(&mut tree, root).tag_for("Auto Configure Anchors##j2d_auto");
    let events = [
        (
            outline_tag,
            InteractionEvent::Click {
                button: MouseButton::Left,
            },
        ),
        (
            anchor_tag,
            InteractionEvent::Click {
                button: MouseButton::Left,
            },
        ),
    ];

    {
        let mut scope = UiScope::with_tagged_interactions(&mut tree, root, &events, None);
        draw_collider_2d_card_with_settings(
            &mut scope,
            &world,
            full_entity,
            Some(&settings),
            &mut bus,
        );
        draw_joint_2d_card(&mut scope, &world, full_entity, &mut bus);
    }

    let actions: Vec<_> = bus.drain().collect();
    assert!(actions.iter().any(|a| matches!(
        a,
        EngineUiAction::Physics2D(Physics2DUiAction::GenerateSpriteOutline2D(e)) if *e == full_entity
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        EngineUiAction::Physics2D(Physics2DUiAction::AutoConfigureJointAnchor2D(e)) if *e == full_entity
    )));
}
