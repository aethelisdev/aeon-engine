// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven UI Element Spawning Engine.

use crate::types::UiElementType;
use ae_plugin_api::*;

/// Spawns a canonical UI primitive entity into the ECS world.
pub fn spawn_ui_element(world: &mut ae_ecs::World, ui_type: UiElementType) -> ae_ecs::Entity {
    match ui_type {
        UiElementType::Panel => world.spawn((
            Name("UI Panel".to_string()),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [300.0, 200.0]).with_z_index(0),
            UiPanel::default(),
        )),
        UiElementType::ProgressBar => world.spawn((
            Name("UI Progress Bar".to_string()),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [240.0, 24.0]).with_z_index(10),
            UiProgressBar::default(),
        )),
        UiElementType::Text => world.spawn((
            Name("UI Text".to_string()),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [200.0, 30.0]).with_z_index(10),
            UiText::new("Sample Text", 16.0),
        )),
        UiElementType::Button => world.spawn((
            Name("UI Button".to_string()),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [140.0, 36.0]).with_z_index(10),
            UiButton::default(),
        )),
        UiElementType::Image => world.spawn((
            Name("UI Image".to_string()),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [64.0, 64.0]).with_z_index(10),
            UiImage::default(),
        )),
        UiElementType::Slider => world.spawn((
            Name("UI Slider".to_string()),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [160.0, 24.0]).with_z_index(10),
            UiSlider::default(),
        )),
        UiElementType::Checkbox => world.spawn((
            Name("UI Checkbox".to_string()),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [120.0, 24.0]).with_z_index(10),
            UiCheckbox::default(),
        )),
        UiElementType::TextInput => world.spawn((
            Name("UI Text Input".to_string()),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [180.0, 32.0]).with_z_index(10),
            UiTextInput::default(),
        )),
    }
}
