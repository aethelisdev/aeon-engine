// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Inspector Cards Integration Tests
//!
//! Verifies the declarative `UiScope` widget creation, container nesting, and semantic tags
//! for physics, character, gameplay, and audio components without legacy targets buffers.

use ae_editor_ui::ui::EngineUiAction;
use ae_editor_ui::ui::iris_bridge::inspector::components::animation::draw_animation_player_card;
use ae_editor_ui::ui::iris_bridge::inspector::components::audio::{
    draw_audio_listener_card, draw_audio_source_card,
};
use ae_editor_ui::ui::iris_bridge::inspector::components::character::{
    draw_character_controller_card, draw_player_tag_card,
};
use ae_editor_ui::ui::iris_bridge::inspector::components::gameplay::*;
use ae_editor_ui::ui::iris_bridge::inspector::components::physics::{
    draw_collider_card, draw_physics_material_card, draw_rigidbody_card,
};
use ae_editor_ui::ui::iris_bridge::inspector::components::rendering::draw_shape_card;
use ae_editor_ui::ui::iris_bridge::inspector::components::ui_canvas::draw_ui_layout_group_card;
use ae_editor_ui::ui::iris_bridge::inspector::section::section_menu_tag;
use irisui::prelude::*;

#[test]
fn test_player_tag_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::PlayerTag,));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_player_tag_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("PlayerTag");
    assert!(
        tree.iter().any(|(_, n)| n.tag == menu_tag),
        "PlayerTag options menu must be tagged"
    );
    tree.set_popup_tag_active(menu_tag, true);
    let mut menu_scope = UiScope::new(&mut tree, root);
    draw_player_tag_card(&mut menu_scope, &world, entity, &mut bus);
    let has_delete = tree
        .iter()
        .any(|(_, n)| n.tag == UiScope::action_tag("PlayerTag"));
    assert!(
        has_delete,
        "PlayerTag Remove Component item must be tagged inside menu"
    );

    let has_desc = tree.iter().any(|(_, n)| {
        n.name.as_deref() == Some("PlayerTagDesc")
            && n.text
                .as_deref()
                .is_some_and(|t| t.contains("active Player target"))
    });
    assert!(has_desc, "PlayerTag card must render descriptive label");
}

#[test]
fn test_velocity_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::Velocity {
        x: 1.5,
        y: -2.0,
        z: 3.25,
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_velocity_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("Velocity");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_velocity_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("Velocity")),
            "Velocity Remove Component item must be tagged inside menu"
        );
    }

    let numeric_pills = tree
        .iter()
        .filter(|(_, n)| {
            n.role == irisui::core::WidgetRole::NumericInput
                && n.name
                    .as_deref()
                    .unwrap_or("")
                    .starts_with("NumBox_Linear_")
        })
        .count();
    assert_eq!(
        numeric_pills, 3,
        "Velocity card must emit 3 numeric pills (X, Y, Z)"
    );
}

#[test]
fn test_shape_card_declarative_structure_and_chevron() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::Shape::Cube,));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_shape_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("Shape");
    assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_shape_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("Shape")),
            "Shape Remove Component item must be tagged inside menu"
        );
    }

    let has_combo = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(has_combo, "Shape dropdown combo pill must be rendered");

    let has_chevron_down = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboChevron") && n.text.as_deref() == Some("▾"));
    assert!(
        has_chevron_down,
        "Closed combobox must render chevron down (▾)"
    );

    // Test open state renders chevron up
    let combo_tag = tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("ComboPill"))
        .map(|(_, n)| n.tag)
        .expect("ComboPill node must exist in tree");

    let mut open_tree = UiTree::new();
    let open_root = open_tree.create_root().expect("Root node must exist");
    open_tree.active_combobox_tag = Some(combo_tag);
    let mut open_scope = UiScope::new(&mut open_tree, open_root);
    let mut open_bus = ActionBus::new();
    draw_shape_card(&mut open_scope, &world, entity, &mut open_bus);

    let has_chevron_up = open_tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboChevron") && n.text.as_deref() == Some("▴"));
    assert!(has_chevron_up, "Open combobox must render chevron up (▴)");
}

#[test]
fn test_character_controller_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::CharacterController {
        height: 1.80,
        radius: 0.40,
        center_y: 0.0,
        max_slope_climb_angle: 45.0,
        step_height: 0.30,
        is_grounded: false,
        ..Default::default()
    },));
    let mut tree = UiTree::new();

    let mut scope = UiScope::new(&mut tree, WidgetId::default());
    let mut bus = ActionBus::new();
    draw_character_controller_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("CharacterController");
    assert!(
        tree.iter().any(|(_, n)| n.tag == menu_tag),
        "CharacterController options menu must be tagged"
    );
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_character_controller_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("CharacterController")),
            "CharacterController Remove Component item must be tagged inside menu"
        );
    }

    let numeric_pills = tree
        .iter()
        .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
        .count();
    assert_eq!(
        numeric_pills, 9,
        "CharacterController must emit 9 numeric drag inputs (Dimensions + Locomotion)"
    );

    let has_in_air_badge = tree.iter().any(|(_, n)| {
        n.name.as_deref() == Some("GroundedStatusText")
            && n.text.as_deref().is_some_and(|t| t.contains("In Air"))
    });
    assert!(has_in_air_badge, "Must render In Air status text");
}

#[test]
fn test_gameplay_cards_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_plugin_api::CharacterAction {
            speed: 50.0,
            cooldown: 0.20,
            ..ae_plugin_api::CharacterAction::new()
        },
        ae_plugin_api::Rotator {
            speed: 1.5,
            axis: [0.0, 1.0, 0.0],
        },
        ae_plugin_api::MovingPlatform {
            speed: 2.5,
            target_position: [0.0, 5.0, 0.0],
            ..Default::default()
        },
        ae_plugin_api::TriggerZone {
            speed: 3.0,
            target_position: [0.0, 4.0, 0.0],
            is_triggered: false,
            ..Default::default()
        },
        ae_plugin_api::DestructibleTarget::new(100.0),
    ));

    let mut bus = ActionBus::new();

    // CharacterAction
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_character_action_card(&mut scope, &world, entity, &mut bus);
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 8,
            "CharacterAction must emit 8 numeric drag pills"
        );
    }

    // Rotator
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_rotator_card(&mut scope, &world, entity, &mut bus);
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.role == irisui::core::WidgetRole::NumericInput)
            .count();
        assert_eq!(
            numeric_pills, 4,
            "Rotator must emit 4 numeric inputs (1 Speed + 3 Axis axes)"
        );
        let has_axis_x = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("NumBox_Axis_X"));
        assert!(has_axis_x, "Rotator must render NumBox_Axis_X");
    }

    // MovingPlatform
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_moving_platform_card(&mut scope, &world, entity, &mut bus);
        let menu_tag = section_menu_tag("MovingPlatform");
        assert!(tree.iter().any(|(_, n)| n.tag == menu_tag));
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(menu_tag, true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_moving_platform_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("MovingPlatform")),
                "MovingPlatform Remove Component item must be tagged inside menu"
            );
        }
        let has_target = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("NumBox_Target Pos_X"));
        assert!(has_target, "MovingPlatform must render NumBox_Target Pos_X");
    }

    // TriggerZone
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_trigger_zone_card(&mut scope, &world, entity, &mut bus);
        let has_idle = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("TriggerStatusLbl")
                && n.text.as_deref().is_some_and(|t| t.contains("IDLE"))
        });
        assert!(has_idle);
    }

    // DestructibleTarget
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_destructible_target_card(&mut scope, &world, entity, &mut bus);
        let has_track = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("HealthBarTrack"));
        let has_fill = tree
            .iter()
            .any(|(_, n)| n.name.as_deref() == Some("HealthBarFill"));
        assert!(has_track && has_fill);
    }
}

#[test]
fn test_animation_and_ui_layout_cards_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_animation::AnimationPlayer {
            state: ae_animation::AnimationState::Playing,
            speed: 1.0,
            looping: true,
            ..Default::default()
        },
        ae_plugin_api::UiLayoutGroup {
            layout_type: ae_plugin_api::UiLayoutType::Vertical,
            spacing: 8.0,
            ..Default::default()
        },
    ));

    let mut bus = ActionBus::new();

    // AnimationPlayer
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_animation_player_card(&mut scope, &world, entity, &mut bus);
        let has_playing = tree.iter().any(|(_, n)| {
            (n.name.as_deref() == Some("AnimStatusVal")
                || n.name.as_deref() == Some("LabeledStatusValue"))
                && n.text.as_deref().is_some_and(|t| t.contains("PLAYING"))
        });
        assert!(has_playing);
    }

    // UiLayoutGroup
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_ui_layout_group_card(&mut scope, &world, entity, &mut bus);
        let has_vertical = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("UiLayoutProps")
                && n.text
                    .as_deref()
                    .is_some_and(|t| t.contains("Vertical") && t.contains("8.0 px"))
        });
        assert!(has_vertical);
    }
}

#[test]
fn test_physics_material_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::PhysicsMaterial {
        friction: 0.75,
        restitution: 0.25,
        surface_type: ae_plugin_api::SurfaceType::Wood,
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_physics_material_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("PhysicsMaterial");
    assert!(
        tree.iter().any(|(_, n)| n.tag == menu_tag),
        "PhysicsMaterial options menu must be tagged"
    );
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_physics_material_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("PhysicsMaterial")),
            "PhysicsMaterial Remove Component item must be tagged inside menu"
        );
    }

    let has_combo = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(has_combo, "SurfaceType dropdown ComboPill must be present");

    let has_preset = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("PresetBtn") && n.role == WidgetRole::Button);
    assert!(has_preset, "Preset reset button must exist");

    let numeric_pills = tree
        .iter()
        .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
        .count();
    assert_eq!(
        numeric_pills, 2,
        "PhysMatFriction and PhysMatRestitution must be emitted as numeric drag pills"
    );
}

#[test]
fn test_audio_cards_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_audio::AudioSource {
            sound_path: "assets/audio/explosion.wav".to_string(),
            volume: 0.85,
            pitch: 1.10,
            is_spatial: true,
            looping: false,
            play_on_start: true,
            is_playing: false,
            ..Default::default()
        },
        ae_audio::AudioListener,
    ));

    let mut bus = ActionBus::new();

    // AudioSource test
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_audio_source_card(&mut scope, &world, entity, &mut bus);

        let menu_tag = section_menu_tag("AudioSource");
        assert!(
            tree.iter().any(|(_, n)| n.tag == menu_tag),
            "AudioSource options menu must be tagged"
        );
        {
            let mut menu_tree = UiTree::new();
            menu_tree.set_popup_tag_active(menu_tag, true);
            let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
            draw_audio_source_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("AudioSource")),
                "AudioSource Remove Component item must be tagged inside menu"
            );
        }

        let has_pick = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("AudioPickBtn") && n.role == WidgetRole::Button
        });
        let has_play = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("AudioPlayToggleBtn") && n.role == WidgetRole::Button
        });
        assert!(
            has_pick && has_play,
            "Audio pick and play buttons must be present"
        );

        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 2,
            "AudioSource must emit 2 numeric drag pills (Volume, Pitch)"
        );

        let checkboxes = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("Checkbox"))
            .count();
        assert_eq!(
            checkboxes, 3,
            "AudioSource must emit 3 checkboxes (Spatial, Loop, Play on Start)"
        );
    }

    // AudioListener test
    {
        let mut tree = UiTree::new();
        let mut scope = UiScope::new(&mut tree, WidgetId::default());
        draw_audio_listener_card(&mut scope, &world, entity, &mut bus);

        let menu_tag = section_menu_tag("AudioListener");
        assert!(
            tree.iter().any(|(_, n)| n.tag == menu_tag),
            "AudioListener options menu must be tagged"
        );
        tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut tree, WidgetId::default());
        draw_audio_listener_card(&mut menu_scope, &world, entity, &mut bus);

        let has_delete = tree
            .iter()
            .any(|(_, n)| n.tag == UiScope::action_tag("AudioListener"));
        assert!(
            has_delete,
            "AudioListener Remove Component item must be tagged inside menu"
        );

        let has_desc = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("AudioListenerDesc")
                && n.text
                    .as_deref()
                    .is_some_and(|t| t.contains("Active 3D spatial microphone"))
        });
        assert!(has_desc);
    }
}

#[test]
fn test_rigidbody_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::RigidBody {
        mass: 5.0,
        body_type: ae_plugin_api::RigidBodyType::Dynamic,
        gravity_scale: 1.0,
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_rigidbody_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("RigidBody");
    assert!(
        tree.iter().any(|(_, n)| n.tag == menu_tag),
        "RigidBody options menu must be tagged"
    );
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_rigidbody_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("RigidBody")),
            "RigidBody Remove Component item must be tagged inside menu"
        );
    }

    let has_combo = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(has_combo, "RigidBody BodyType combobox pill must exist");

    let numeric_pills = tree
        .iter()
        .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
        .count();
    assert_eq!(
        numeric_pills, 2,
        "RigidBody must emit 2 numeric drag pills (Mass, Gravity Scale)"
    );
}

#[test]
fn test_collider_card_declarative_structure() {
    let mut world = ae_ecs::World::new();
    let entity = world.spawn((ae_plugin_api::Collider {
        shape: ae_plugin_api::ColliderShape::Box {
            half_extents: [1.0, 2.0, 3.0],
        },
        friction: 0.5,
        restitution: 0.0,
        is_sensor: false,
    },));
    let mut tree = UiTree::new();
    let root = WidgetId::default();

    let mut scope = UiScope::new(&mut tree, root);
    let mut bus = ActionBus::new();
    draw_collider_card(&mut scope, &world, entity, &mut bus);

    let menu_tag = section_menu_tag("Collider");
    assert!(
        tree.iter().any(|(_, n)| n.tag == menu_tag),
        "Collider options menu must be tagged"
    );
    {
        let mut menu_tree = UiTree::new();
        menu_tree.set_popup_tag_active(menu_tag, true);
        let mut menu_scope = UiScope::new(&mut menu_tree, WidgetId::default());
        draw_collider_card(&mut menu_scope, &world, entity, &mut bus);
        assert!(
            menu_tree
                .iter()
                .any(|(_, n)| n.tag == UiScope::action_tag("Collider")),
            "Collider Remove Component item must be tagged inside menu"
        );
    }

    let has_shape_combo = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("ComboPill"));
    assert!(has_shape_combo, "Collider Shape combobox pill must exist");

    let numeric_pills = tree
        .iter()
        .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
        .count();
    assert_eq!(
        numeric_pills, 5,
        "Collider Box must emit 5 numeric drag inputs (3 half-extents + friction + restitution)"
    );

    let has_sensor_checkbox = tree
        .iter()
        .any(|(_, n)| n.name.as_deref() == Some("Checkbox"));
    assert!(has_sensor_checkbox, "Collider Sensor checkbox must exist");
}

#[test]
fn test_camera_rig_auto_projection_survives_hover_move_and_live_refresh() {
    use ae_editor_ui::ui::iris_bridge::inspector::panel;
    use ae_editor_ui::ui::panel_layout::{PanelId, create_default_dock_state};
    use irisui::core::UiEvent;
    use irisui::winit::{ResizeDirection, WindowInterface, WindowOpError};
    use irisui::workbench::{
        LiveRefreshInterval, PanelMetadata, Workbench, WorkbenchDescriptor,
        WorkbenchExternalContext, WorkbenchFrameUpdateParams, WorkbenchPanelRegistry,
    };

    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_plugin_api::RigidBody::default(),
        ae_plugin_api::Collider::default(),
        ae_plugin_api::CharacterController::default(),
        ae_plugin_api::PlayerTag,
        ae_plugin_api::Velocity::default(),
        ae_plugin_api::CameraRig::default(),
    ));

    let dock = create_default_dock_state();
    let mut wb =
        Workbench::<PanelId, (), ()>::new(WorkbenchDescriptor::new("AutoProjLiveTest", dock))
            .with_menubar_height(36.0)
            .with_statusbar_height(22.0)
            .with_screen_size((1920.0, 1080.0));

    for p in PanelId::all() {
        let interval = match p {
            PanelId::Viewport | PanelId::AnimationTimeline => LiveRefreshInterval::EveryFrame,
            PanelId::Stats => LiveRefreshInterval::ThrottledMs(33),
            _ => LiveRefreshInterval::OnChange,
        };
        wb.panel_registry
            .register_metadata(PanelMetadata::new(*p, p.title()).with_live_refresh(interval));
    }

    struct Ctx<'a> {
        world: &'a mut ae_ecs::World,
        entity: ae_ecs::Entity,
        name: String,
        action_bus: ActionBus<EngineUiAction>,
    }
    let mut registry = WorkbenchPanelRegistry::<PanelId, Ctx<'_>>::new();
    for p in PanelId::all() {
        registry.register_domain_panel(*p, |s, _| {
            s.label("Stub");
        });
    }
    registry.register_domain_panel(PanelId::Inspector, |scope, ctx| {
        panel::build_inspector_panel(
            scope,
            ctx.world,
            Some(ctx.entity),
            &mut ctx.name,
            &mut ctx.action_bus,
        );
    });
    let mut ctx = Ctx {
        world: &mut world,
        entity,
        name: String::new(),
        action_bus: ActionBus::new(),
    };

    struct NoopWindow;
    impl WindowInterface for NoopWindow {
        fn set_cursor(&mut self, _icon: winit::window::CursorIcon) {}
        fn drag_resize_window(&mut self, _d: ResizeDirection) -> Result<(), WindowOpError> {
            Ok(())
        }
        fn drag_window(&mut self) -> Result<(), WindowOpError> {
            Ok(())
        }
        fn toggle_maximize(&mut self) {}
        fn is_maximized(&self) -> bool {
            false
        }
        fn minimize(&mut self) {}
        fn close(&mut self) {}
        fn logical_size(&self) -> Size {
            Size::new(1920.0, 1080.0)
        }
        fn scale_factor(&self) -> f64 {
            1.0
        }
    }
    let mut win = NoopWindow;

    fn step_frame<'a>(
        wb: &mut Workbench<PanelId, (), ()>,
        reg: &mut WorkbenchPanelRegistry<PanelId, Ctx<'a>>,
        ctx: &mut Ctx<'a>,
    ) {
        let dock_copy = wb.descriptor.dock_state.clone();
        wb.update_frame_live_with_registry(
            WorkbenchFrameUpdateParams {
                dock: &dock_copy,
                scale_factor: 1.0,
                selection_id: Some(ctx.entity.to_bits().get()),
                domain_revision: 0,
                is_cursor_occluded: false,
            },
            WorkbenchExternalContext {
                registry: reg,
                context: ctx,
            },
            |i| i,
            |_s, _c, _sz| {},
            |_s, _c| {},
        )
        .expect("frame");
        let comp_reg = ae_plugin_api::engine_component_registry();
        let mut applied = false;
        for action in ctx.action_bus.drain() {
            match action {
                EngineUiAction::ModifyComponent(e, name, bytes)
                | EngineUiAction::CommitComponentModify(e, name, _, bytes) => {
                    if let Some(handler) = comp_reg.get_by_name(name) {
                        handler
                            .apply(ctx.world, e, &bytes)
                            .expect("Component test payload must apply");
                        applied = true;
                    }
                }
                _ => {}
            }
        }
        if applied {
            wb.notifier.tag_redraw(PanelId::Inspector);
        }
    }

    fn send_event(wb: &mut Workbench<PanelId, (), ()>, win: &mut NoopWindow, ev: UiEvent) {
        let mut dock_copy = wb.descriptor.dock_state.clone();
        let _ = wb.handle_event_with_dock(win, &ev, &mut dock_copy);
    }

    // Frame 0: build shell and scroll Inspector to bring CameraRig into view
    step_frame(&mut wb, &mut registry, &mut ctx);
    let insp_rect = wb
        .tree
        .node_rect("InspectorCardsContainer")
        .expect("InspectorCardsContainer");
    let insp_center = Point::new(
        insp_rect.x + insp_rect.width * 0.5,
        insp_rect.y + insp_rect.height * 0.5,
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseScroll {
            delta_x: 0.0,
            delta_y: -300.0,
            point: insp_center,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);

    // Find "Auto" pill rect and click it after hovering it (like real user input)
    let auto_rect = wb
        .tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("ComboText") && n.text.as_deref() == Some("Auto"))
        .map(|(_, n)| n.computed_rect)
        .expect("Auto ComboText rect");
    let auto_center = Point::new(
        auto_rect.x + auto_rect.width * 0.5,
        auto_rect.y + auto_rect.height * 0.5,
    );

    send_event(&mut wb, &mut win, UiEvent::MouseMove { point: auto_center });
    step_frame(&mut wb, &mut registry, &mut ctx);
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseDown {
            point: auto_center,
            button: irisui::core::MouseButton::Left,
        },
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseUp {
            point: auto_center,
            button: irisui::core::MouseButton::Left,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);
    assert!(
        wb.tree.active_combobox_tag.is_some() && wb.tree.node_rect("ComboBoxPopup").is_some(),
        "Auto ComboBoxPopup must open after click"
    );

    // Simulate 10 idle EveryFrame frames + 2 granular Inspector redraws + mouse move onto popup
    for frame_idx in 0..10 {
        if frame_idx == 2 || frame_idx == 5 {
            wb.notifier.tag_redraw(PanelId::Inspector);
        }
        step_frame(&mut wb, &mut registry, &mut ctx);
        assert!(
            wb.tree.active_combobox_tag.is_some() && wb.tree.node_rect("ComboBoxPopup").is_some(),
            "Auto ComboBoxPopup must remain open during EveryFrame & Inspector redraws (frame {frame_idx})"
        );
    }

    let perspective_rect = wb
        .tree
        .iter()
        .find(|(_, n)| n.text.as_deref() == Some("Perspective"))
        .map(|(_, n)| n.computed_rect)
        .expect("Perspective option inside ComboBoxPopup");
    let persp_pt = Point::new(
        perspective_rect.x + perspective_rect.width * 0.5,
        perspective_rect.y + perspective_rect.height * 0.5,
    );

    send_event(&mut wb, &mut win, UiEvent::MouseMove { point: persp_pt });
    step_frame(&mut wb, &mut registry, &mut ctx);
    assert!(
        wb.tree.active_combobox_tag.is_some() && wb.tree.node_rect("ComboBoxPopup").is_some(),
        "Auto ComboBoxPopup must stay open when hovering Perspective item (active={:?})",
        wb.tree.active_combobox_tag
    );

    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseDown {
            point: persp_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseUp {
            point: persp_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);

    let updated_proj = ctx
        .world
        .inspect::<ae_plugin_api::CameraRig, _>(ctx.entity, |r| r.projection)
        .expect("CameraRig");
    assert_eq!(
        updated_proj,
        ae_plugin_api::CameraProjectionMode::Perspective,
        "Clicking Perspective inside Auto ComboBoxPopup must update CameraRig.projection"
    );
    assert!(
        wb.tree.active_popup_tags.is_empty() && wb.tree.node_rect("ComboBoxPopup").is_none(),
        "Closing Auto popup via option selection must clear active_popup_tags and ComboBoxPopup node"
    );

    // Now test clicking "3D Camera Relative" (CharacterController Mode:) immediately without a wasted click
    step_frame(&mut wb, &mut registry, &mut ctx);
    let cc_rect = wb
        .tree
        .iter()
        .find(|(_, n)| {
            n.name.as_deref() == Some("ComboText")
                && n.text.as_deref() == Some("3D Camera Relative")
        })
        .map(|(_, n)| n.computed_rect)
        .expect("3D Camera Relative ComboText rect");
    let cc_pt = Point::new(
        cc_rect.x + cc_rect.width * 0.5,
        cc_rect.y + cc_rect.height * 0.5,
    );
    assert!(
        cc_rect.y >= insp_rect.y && cc_rect.bottom() <= insp_rect.bottom(),
        "3D Camera Relative pill must be inside Inspector viewport: cc={cc_rect:?}, insp={insp_rect:?}"
    );
    send_event(&mut wb, &mut win, UiEvent::MouseMove { point: cc_pt });
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseDown {
            point: cc_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseUp {
            point: cc_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);
    assert!(
        wb.tree.active_combobox_tag.is_some() && wb.tree.node_rect("ComboBoxPopup").is_some(),
        "3D Camera Relative ComboBoxPopup must open after click (active={:?})",
        wb.tree.active_combobox_tag
    );
    for frame_idx in 0..5 {
        step_frame(&mut wb, &mut registry, &mut ctx);
        assert!(
            wb.tree.active_combobox_tag.is_some() && wb.tree.node_rect("ComboBoxPopup").is_some(),
            "3D Camera Relative ComboBoxPopup must stay open on frame {frame_idx}"
        );
    }

    // Hover and click "2D Planar" inside CharacterController popup
    let planar_rect = wb
        .tree
        .iter()
        .find(|(_, n)| n.text.as_deref() == Some("2D Planar"))
        .map(|(_, n)| n.computed_rect)
        .expect("2D Planar option inside ComboBoxPopup");
    let planar_pt = Point::new(
        planar_rect.x + planar_rect.width * 0.5,
        planar_rect.y + planar_rect.height * 0.5,
    );
    send_event(&mut wb, &mut win, UiEvent::MouseMove { point: planar_pt });
    step_frame(&mut wb, &mut registry, &mut ctx);
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseDown {
            point: planar_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseUp {
            point: planar_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);
    let updated_cc_mode = ctx
        .world
        .inspect::<ae_plugin_api::CharacterController, _>(ctx.entity, |c| c.movement_mode)
        .expect("CharacterController");
    assert_eq!(
        updated_cc_mode,
        ae_plugin_api::CharacterMovementMode::Planar2D
    );
    assert!(
        wb.tree.active_popup_tags.is_empty() && wb.tree.node_rect("ComboBoxPopup").is_none(),
        "Selecting 2D Planar must clear ComboBoxPopup and active_popup_tags"
    );

    // Click "Third Person" (CameraRig Mode:), verify persistence across 5 frames, then select "First Person"
    let tp_rect = wb
        .tree
        .iter()
        .find(|(_, n)| {
            n.name.as_deref() == Some("ComboText") && n.text.as_deref() == Some("Third Person")
        })
        .map(|(_, n)| n.computed_rect)
        .expect("Third Person ComboText rect");
    let tp_pt = Point::new(
        tp_rect.x + tp_rect.width * 0.5,
        tp_rect.y + tp_rect.height * 0.5,
    );
    send_event(&mut wb, &mut win, UiEvent::MouseMove { point: tp_pt });
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseDown {
            point: tp_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseUp {
            point: tp_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);
    assert!(
        wb.tree.active_combobox_tag.is_some() && wb.tree.node_rect("ComboBoxPopup").is_some(),
        "Third Person ComboBoxPopup must open (active={:?})",
        wb.tree.active_combobox_tag
    );
    for frame_idx in 0..5 {
        step_frame(&mut wb, &mut registry, &mut ctx);
        assert!(
            wb.tree.active_combobox_tag.is_some() && wb.tree.node_rect("ComboBoxPopup").is_some(),
            "Third Person ComboBoxPopup must stay open on frame {frame_idx}"
        );
    }

    let fp_rect = wb
        .tree
        .iter()
        .find(|(_, n)| n.text.as_deref() == Some("First Person"))
        .map(|(_, n)| n.computed_rect)
        .expect("First Person option inside ComboBoxPopup");
    let fp_pt = Point::new(
        fp_rect.x + fp_rect.width * 0.5,
        fp_rect.y + fp_rect.height * 0.5,
    );
    send_event(&mut wb, &mut win, UiEvent::MouseMove { point: fp_pt });
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseDown {
            point: fp_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseUp {
            point: fp_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);
    let updated_cam_mode = ctx
        .world
        .inspect::<ae_plugin_api::CameraRig, _>(ctx.entity, |r| r.mode)
        .expect("CameraRig");
    assert_eq!(
        updated_cam_mode,
        ae_plugin_api::CameraFollowMode::FirstPerson
    );
    assert!(
        wb.tree.active_popup_tags.is_empty() && wb.tree.node_rect("ComboBoxPopup").is_none(),
        "Selecting First Person must clear ComboBoxPopup and active_popup_tags"
    );

    // Negative boundary: opening First Person and clicking outside dismisses it cleanly
    send_event(&mut wb, &mut win, UiEvent::MouseMove { point: tp_pt });
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseDown {
            point: tp_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseUp {
            point: tp_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);
    assert!(wb.tree.active_combobox_tag.is_some());

    let outside_pt = Point::new(insp_rect.x + 12.0, insp_rect.y + 12.0);
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseDown {
            point: outside_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    send_event(
        &mut wb,
        &mut win,
        UiEvent::MouseUp {
            point: outside_pt,
            button: irisui::core::MouseButton::Left,
        },
    );
    step_frame(&mut wb, &mut registry, &mut ctx);
    assert!(
        wb.tree.active_combobox_tag.is_none()
            && wb.tree.active_popup_tags.is_empty()
            && wb.tree.node_rect("ComboBoxPopup").is_none(),
        "Outside click must close First Person ComboBoxPopup cleanly"
    );
}

#[test]
fn test_inspector_scrollbar_reaches_very_bottom_and_shows_last_card() {
    use ae_editor_ui::ui::iris_bridge::inspector::panel;
    use ae_editor_ui::ui::panel_layout::{PanelId, create_default_dock_state};
    use irisui::core::UiEvent;
    use irisui::winit::{ResizeDirection, WindowInterface, WindowOpError};
    use irisui::workbench::{
        Workbench, WorkbenchDescriptor, WorkbenchExternalContext, WorkbenchFrameUpdateParams,
        WorkbenchPanelRegistry,
    };

    let mut world = ae_ecs::World::new();
    let entity = world.spawn((
        ae_plugin_api::Position::default(),
        ae_plugin_api::Rotation::default(),
        ae_plugin_api::Scale::default(),
        ae_plugin_api::Collider::default(),
        ae_plugin_api::PhysicsMaterial::default(),
        ae_plugin_api::CharacterController::default(),
        ae_plugin_api::CharacterAction::default(),
        ae_plugin_api::PlayerTag,
        ae_plugin_api::Velocity::default(),
        ae_plugin_api::Shape::Cube,
    ));

    let dock = create_default_dock_state();
    let mut wb = Workbench::<PanelId, (), ()>::new(WorkbenchDescriptor::new(
        "InspectorScrollBottomTest",
        dock,
    ))
    .with_menubar_height(36.0)
    .with_statusbar_height(22.0)
    .with_screen_size((1920.0, 960.0));

    struct Ctx<'a> {
        world: &'a mut ae_ecs::World,
        entity: ae_ecs::Entity,
        name: String,
        action_bus: ActionBus<EngineUiAction>,
    }
    let mut registry = WorkbenchPanelRegistry::<PanelId, Ctx<'_>>::new();
    for p in PanelId::all() {
        registry.register_domain_panel(*p, |s, _| {
            s.label("Stub");
        });
    }
    registry.register_domain_panel(PanelId::Inspector, |scope, ctx| {
        panel::build_inspector_panel(
            scope,
            ctx.world,
            Some(ctx.entity),
            &mut ctx.name,
            &mut ctx.action_bus,
        );
    });
    let mut ctx = Ctx {
        world: &mut world,
        entity,
        name: String::new(),
        action_bus: ActionBus::new(),
    };

    struct NoopWindow;
    impl WindowInterface for NoopWindow {
        fn set_cursor(&mut self, _icon: winit::window::CursorIcon) {}
        fn drag_resize_window(&mut self, _d: ResizeDirection) -> Result<(), WindowOpError> {
            Ok(())
        }
        fn drag_window(&mut self) -> Result<(), WindowOpError> {
            Ok(())
        }
        fn toggle_maximize(&mut self) {}
        fn is_maximized(&self) -> bool {
            false
        }
        fn minimize(&mut self) {}
        fn close(&mut self) {}
        fn logical_size(&self) -> Size {
            Size::new(1920.0, 960.0)
        }
        fn scale_factor(&self) -> f64 {
            1.0
        }
    }
    let mut win = NoopWindow;

    fn step_frame<'a>(
        wb: &mut Workbench<PanelId, (), ()>,
        reg: &mut WorkbenchPanelRegistry<PanelId, Ctx<'a>>,
        ctx: &mut Ctx<'a>,
    ) {
        let dock_copy = wb.descriptor.dock_state.clone();
        wb.update_frame_live_with_registry(
            WorkbenchFrameUpdateParams {
                dock: &dock_copy,
                scale_factor: 1.0,
                selection_id: Some(ctx.entity.to_bits().get()),
                domain_revision: 0,
                is_cursor_occluded: false,
            },
            WorkbenchExternalContext {
                registry: reg,
                context: ctx,
            },
            |i| i,
            |_s, _c, _sz| {},
            |_s, _c| {},
        )
        .expect("frame");
        let comp_reg = ae_plugin_api::engine_component_registry();
        let mut applied = false;
        for action in ctx.action_bus.drain() {
            match action {
                EngineUiAction::ModifyComponent(e, name, bytes)
                | EngineUiAction::CommitComponentModify(e, name, _, bytes) => {
                    if let Some(handler) = comp_reg.get_by_name(name) {
                        handler
                            .apply(ctx.world, e, &bytes)
                            .expect("Component test payload must apply");
                        applied = true;
                    }
                }
                _ => {}
            }
        }
        if applied {
            wb.notifier.tag_redraw(PanelId::Inspector);
        }
    }

    step_frame(&mut wb, &mut registry, &mut ctx);

    let insp_rect = wb
        .tree
        .node_rect("InspectorCardsContainer")
        .expect("InspectorCardsContainer");
    let insp_center = Point::new(
        insp_rect.x + insp_rect.width * 0.5,
        insp_rect.y + insp_rect.height * 0.5,
    );

    // Wheel scroll far past bottom
    for _ in 0..20 {
        let mut dock_copy = wb.descriptor.dock_state.clone();
        let _ = wb.handle_event_with_dock(
            &mut win,
            &UiEvent::MouseScroll {
                delta_x: 0.0,
                delta_y: -250.0,
                point: insp_center,
            },
            &mut dock_copy,
        );
    }
    // Rebuild Inspector after scrolling (like hover / click / domain refresh)
    wb.notifier.tag_redraw(PanelId::Inspector);
    step_frame(&mut wb, &mut registry, &mut ctx);

    let insp_rect = wb
        .tree
        .node_rect("InspectorCardsContainer")
        .expect("InspectorCardsContainer");
    let track_rect = wb.tree.node_rect("ScrollBarTrack").expect("ScrollBarTrack");
    let thumb_rect = wb.tree.node_rect("ScrollBarThumb").expect("ScrollBarThumb");
    let (vp_content_h, scroll_offset, last_child_bottom) = wb
        .tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("InspectorCardsContainer"))
        .map(|(_, vp)| {
            let last_bottom = vp
                .children
                .last()
                .and_then(|cid| wb.tree.get(*cid))
                .map(|c| c.computed_rect.bottom())
                .unwrap_or(0.0);
            (
                vp.content_size.height,
                vp.style.scroll_offset_y,
                last_bottom,
            )
        })
        .expect("vp node");

    assert!(
        (thumb_rect.bottom() - track_rect.bottom()).abs() <= 1.5,
        "Scrollbar thumb bottom ({}) must reach track bottom ({})! insp={insp_rect:?}, content_h={vp_content_h}, scroll_y={scroll_offset}, last_child_bottom={last_child_bottom}",
        thumb_rect.bottom(),
        track_rect.bottom()
    );
    assert!(
        last_child_bottom <= insp_rect.bottom() + 2.0,
        "Last card bottom ({last_child_bottom}) must scroll fully inside InspectorCardsContainer bottom ({})! content_h={vp_content_h}, scroll_y={scroll_offset}",
        insp_rect.bottom()
    );

    // Also verify thumb dragging from top reaches the exact bottom and survives Inspector rebuild
    for _ in 0..20 {
        let mut dock_copy = wb.descriptor.dock_state.clone();
        let _ = wb.handle_event_with_dock(
            &mut win,
            &UiEvent::MouseScroll {
                delta_x: 0.0,
                delta_y: 250.0,
                point: insp_center,
            },
            &mut dock_copy,
        );
    }
    wb.notifier.tag_redraw(PanelId::Inspector);
    step_frame(&mut wb, &mut registry, &mut ctx);

    let top_thumb = wb.tree.node_rect("ScrollBarThumb").expect("ScrollBarThumb");
    let thumb_pt = Point::new(
        top_thumb.x + top_thumb.width * 0.5,
        top_thumb.y + top_thumb.height * 0.5,
    );
    let mut dock_copy = wb.descriptor.dock_state.clone();
    let _ = wb.handle_event_with_dock(
        &mut win,
        &UiEvent::MouseDown {
            point: thumb_pt,
            button: irisui::core::MouseButton::Left,
        },
        &mut dock_copy,
    );
    let _ = wb.handle_event_with_dock(
        &mut win,
        &UiEvent::MouseMove {
            point: Point::new(thumb_pt.x, thumb_pt.y + 1500.0),
        },
        &mut dock_copy,
    );
    let _ = wb.handle_event_with_dock(
        &mut win,
        &UiEvent::MouseUp {
            point: Point::new(thumb_pt.x, thumb_pt.y + 1500.0),
            button: irisui::core::MouseButton::Left,
        },
        &mut dock_copy,
    );
    wb.notifier.tag_redraw(PanelId::Inspector);
    step_frame(&mut wb, &mut registry, &mut ctx);

    let dragged_track = wb.tree.node_rect("ScrollBarTrack").expect("ScrollBarTrack");
    let dragged_thumb = wb.tree.node_rect("ScrollBarThumb").expect("ScrollBarThumb");
    let dragged_insp = wb
        .tree
        .node_rect("InspectorCardsContainer")
        .expect("InspectorCardsContainer");
    let dragged_last_bottom = wb
        .tree
        .iter()
        .find(|(_, n)| n.name.as_deref() == Some("InspectorCardsContainer"))
        .and_then(|(_, vp)| vp.children.last().and_then(|cid| wb.tree.get(*cid)))
        .map(|c| c.computed_rect.bottom())
        .unwrap_or(0.0);
    assert!(
        (dragged_thumb.bottom() - dragged_track.bottom()).abs() <= 1.5,
        "Dragged thumb bottom ({}) must reach track bottom ({})",
        dragged_thumb.bottom(),
        dragged_track.bottom()
    );
    assert!(
        dragged_last_bottom <= dragged_insp.bottom() + 2.0,
        "Dragged scroll must reveal last card bottom ({dragged_last_bottom} <= {})",
        dragged_insp.bottom()
    );
}
