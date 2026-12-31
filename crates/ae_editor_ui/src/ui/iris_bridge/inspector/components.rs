// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Built-in Component Inspector Cards
//!
//! Re-exports all standard pure declarative ECS component cards.

pub mod animation;
pub mod audio;
pub mod character;
pub mod gameplay;
pub mod hierarchy;
pub mod line_renderer;
pub mod lod;
pub mod pbr;
pub mod persistence;
pub mod physics;
pub mod physics_2d;
pub mod rendering;
pub mod scripting;
pub mod sprite_renderer;
pub mod ui_canvas;

pub use animation::draw_animation_player_card;
pub use audio::{
    draw_audio_listener_card, draw_audio_source_card, draw_audio_source_card_for_mode,
};
pub use character::{draw_character_controller_card, draw_player_tag_card};
pub use gameplay::{
    draw_character_action_card, draw_destructible_target_card, draw_moving_platform_card,
    draw_rotator_card, draw_trigger_zone_card, draw_velocity_card,
};
pub use hierarchy::{draw_parent_card, draw_parent_card_if_present};
pub use line_renderer::{draw_line_renderer_card, draw_line_renderer_card_with_state};
pub use lod::draw_lod_group_card;
pub use pbr::{draw_pbr_material_card, draw_reflection_probe_card};
pub use persistence::{draw_persist_across_scenes_card, draw_persist_across_scenes_card_for_mode};
pub use physics::{draw_collider_card, draw_physics_material_card, draw_rigidbody_card};
pub use physics_2d::{
    draw_character_controller_2d_card, draw_collider_2d_card, draw_collider_2d_card_with_settings,
    draw_constant_force_2d_card, draw_effector_2d_card, draw_joint_2d_card, draw_rigidbody_2d_card,
    draw_velocity_2d_card,
};
pub use rendering::{
    draw_camera_rig_card, draw_camera_rig_card_for_mode, draw_emissive_card, draw_light_card,
    draw_model_mesh_card, draw_shape_card,
};
pub use scripting::{ScriptStackUiContext, draw_script_stack_card, draw_script_tag_card};
pub use sprite_renderer::draw_sprite_renderer_card;
pub use ui_canvas::{
    draw_reflected_ui_widget_cards, draw_ui_button_card, draw_ui_checkbox_card,
    draw_ui_element_card, draw_ui_image_card, draw_ui_layout_group_card, draw_ui_panel_card,
    draw_ui_progress_bar_card, draw_ui_slider_card, draw_ui_text_card, draw_ui_text_input_card,
};
