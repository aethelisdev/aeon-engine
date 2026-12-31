// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Ordered registry of built-in ECS component Inspector cards and mode-filtered rendering.

use super::component_edit::emit_action_opt;
use super::components;
use super::header;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

struct BuiltinComponentCard {
    name: &'static str,
    draw: fn(&mut UiScope<'_>, &ae_ecs::World, ae_ecs::Entity, &mut ActionBus<EngineUiAction>),
}

const BUILTIN_COMPONENT_CARDS: &[BuiltinComponentCard] = &[
    BuiltinComponentCard {
        name: "RigidBody",
        draw: components::draw_rigidbody_card,
    },
    BuiltinComponentCard {
        name: "RigidBody2D",
        draw: components::draw_rigidbody_2d_card,
    },
    BuiltinComponentCard {
        name: "Velocity2D",
        draw: components::draw_velocity_2d_card,
    },
    BuiltinComponentCard {
        name: "ConstantForce2D",
        draw: components::draw_constant_force_2d_card,
    },
    BuiltinComponentCard {
        name: "Joint2D",
        draw: components::draw_joint_2d_card,
    },
    BuiltinComponentCard {
        name: "Effector2D",
        draw: components::draw_effector_2d_card,
    },
    BuiltinComponentCard {
        name: "CharacterController2D",
        draw: components::draw_character_controller_2d_card,
    },
    BuiltinComponentCard {
        name: "Collider",
        draw: components::draw_collider_card,
    },
    BuiltinComponentCard {
        name: "PhysicsMaterial",
        draw: components::draw_physics_material_card,
    },
    BuiltinComponentCard {
        name: "CharacterController",
        draw: components::draw_character_controller_card,
    },
    BuiltinComponentCard {
        name: "CharacterAction",
        draw: components::draw_character_action_card,
    },
    BuiltinComponentCard {
        name: "PlayerTag",
        draw: components::draw_player_tag_card,
    },
    BuiltinComponentCard {
        name: "Velocity",
        draw: components::draw_velocity_card,
    },
    BuiltinComponentCard {
        name: "Rotator",
        draw: components::draw_rotator_card,
    },
    BuiltinComponentCard {
        name: "MovingPlatform",
        draw: components::draw_moving_platform_card,
    },
    BuiltinComponentCard {
        name: "TriggerZone",
        draw: components::draw_trigger_zone_card,
    },
    BuiltinComponentCard {
        name: "DestructibleTarget",
        draw: components::draw_destructible_target_card,
    },
    BuiltinComponentCard {
        name: "ScriptTag",
        draw: components::draw_script_tag_card,
    },
    BuiltinComponentCard {
        name: "PersistAcrossScenes",
        draw: components::draw_persist_across_scenes_card,
    },
    BuiltinComponentCard {
        name: "CameraRig",
        draw: components::draw_camera_rig_card,
    },
    BuiltinComponentCard {
        name: "Light",
        draw: components::draw_light_card,
    },
    BuiltinComponentCard {
        name: "Emissive",
        draw: components::draw_emissive_card,
    },
    BuiltinComponentCard {
        name: "PbrMaterial",
        draw: components::draw_pbr_material_card,
    },
    BuiltinComponentCard {
        name: "ReflectionProbe",
        draw: components::draw_reflection_probe_card,
    },
    BuiltinComponentCard {
        name: "ModelMesh",
        draw: components::draw_model_mesh_card,
    },
    BuiltinComponentCard {
        name: "Shape",
        draw: components::draw_shape_card,
    },
    BuiltinComponentCard {
        name: "LodGroup",
        draw: components::draw_lod_group_card,
    },
    BuiltinComponentCard {
        name: "SpriteRenderer",
        draw: components::draw_sprite_renderer_card,
    },
    BuiltinComponentCard {
        name: "AnimationPlayer",
        draw: components::draw_animation_player_card,
    },
    BuiltinComponentCard {
        name: "AudioSource",
        draw: components::draw_audio_source_card,
    },
    BuiltinComponentCard {
        name: "AudioListener",
        draw: components::draw_audio_listener_card,
    },
    BuiltinComponentCard {
        name: "UiElement",
        draw: components::draw_ui_element_card,
    },
    BuiltinComponentCard {
        name: "UiPanel",
        draw: components::draw_ui_panel_card,
    },
    BuiltinComponentCard {
        name: "UiText",
        draw: components::draw_ui_text_card,
    },
    BuiltinComponentCard {
        name: "UiProgressBar",
        draw: components::draw_ui_progress_bar_card,
    },
    BuiltinComponentCard {
        name: "UiButton",
        draw: components::draw_ui_button_card,
    },
    BuiltinComponentCard {
        name: "UiImage",
        draw: components::draw_ui_image_card,
    },
    BuiltinComponentCard {
        name: "UiSlider",
        draw: components::draw_ui_slider_card,
    },
    BuiltinComponentCard {
        name: "UiCheckbox",
        draw: components::draw_ui_checkbox_card,
    },
    BuiltinComponentCard {
        name: "UiTextInput",
        draw: components::draw_ui_text_input_card,
    },
    BuiltinComponentCard {
        name: "UiLayoutGroup",
        draw: components::draw_ui_layout_group_card,
    },
];

fn render_registry_card_for_mode(
    card: &BuiltinComponentCard,
    card_scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    match card.name {
        "CameraRig" => components::draw_camera_rig_card_for_mode(
            card_scope, world, entity, is_2d_mode, action_bus,
        ),
        "AudioSource" => components::draw_audio_source_card_for_mode(
            card_scope, world, entity, is_2d_mode, action_bus,
        ),
        "PersistAcrossScenes" => components::draw_persist_across_scenes_card_for_mode(
            card_scope, world, entity, is_editing, action_bus,
        ),
        _ => (card.draw)(card_scope, world, entity, action_bus),
    }
}

fn card_visible_in_mode(
    card: &BuiltinComponentCard,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
) -> bool {
    !is_2d_mode
        || (ae_scene::is_component_visible_in_2d(card.name)
            && (card.name != "SpriteRenderer" || world.has::<ae_plugin_api::UiElement>(entity)))
}

fn render_one_registry_card(
    scope: &mut UiScope<'_>,
    card: &BuiltinComponentCard,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.with_id(card.name, |s| {
        render_registry_card_for_mode(card, s, world, entity, is_2d_mode, is_editing, action_bus)
    });
    emit_action_opt(
        action_bus,
        header::component_delete_action(scope, entity, card.name),
    );
}

/// Renders all non-hierarchy component inspector cards for the active editor dimension and mode.
pub fn render_registry_cards_for_mode_and_edit(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    is_editing: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    BUILTIN_COMPONENT_CARDS
        .iter()
        .filter(|card| card_visible_in_mode(card, world, entity, is_2d_mode))
        .for_each(|card| {
            render_one_registry_card(
                scope, card, world, entity, is_2d_mode, is_editing, action_bus,
            )
        });
}

/// Renders all non-hierarchy component inspector cards for the active editor dimension (`is_2d_mode`).
pub fn render_registry_cards_for_mode(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_registry_cards_for_mode_and_edit(scope, world, entity, is_2d_mode, true, action_bus);
}

/// Renders all non-hierarchy component inspector cards in 3D mode.
pub fn render_registry_cards(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_registry_cards_for_mode(scope, world, entity, false, action_bus);
}
