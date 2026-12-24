// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Standalone ECS [`UiCanvas`] pause overlay replacing legacy `SimpleUiHost` inside
//! [`crate::RuntimeHudOverlay`] so active HUD and pause controls share one unified renderer.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    Parent, UiAnchor, UiButton, UiCanvas, UiElement, UiPanel, UiText, UiTextAlignment,
};

/// Minimal self-contained ECS pause menu world rendered directly by `UnifiedRuntimeUiPass`.
pub(crate) struct PauseMenuCanvas {
    pub(crate) world: World,
    pub(crate) resume_entity: Entity,
    pub(crate) exit_entity: Entity,
}

impl PauseMenuCanvas {
    /// Builds a centered modal pause menu (`GAME PAUSED`, `Resume Game`, `exit_label`) using
    /// standard ECS UI components.
    #[must_use]
    pub(crate) fn new(exit_label: &str) -> Self {
        let mut world = World::new();
        let full = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
        let canvas = world.spawn((
            UiCanvas {
                sorting_order: i32::MAX - 10,
                ..UiCanvas::default()
            },
            full,
        ));
        let _backdrop = world.spawn((
            Parent(canvas),
            full,
            UiPanel {
                background_color: [0.04, 0.05, 0.08, 0.72],
                ..UiPanel::default()
            },
        ));
        let card = world.spawn((
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [320.0, 220.0]),
            UiPanel {
                background_color: [0.09, 0.11, 0.15, 0.96],
                border_color: [0.0, 0.80, 1.0, 0.60],
                border_width: 1.5,
                corner_radius: 8.0,
            },
        ));
        let _title = world.spawn((
            Parent(card),
            UiElement::from_anchor(UiAnchor::TopCenter, [0.0, 28.0], [260.0, 32.0]),
            UiText::new("GAME PAUSED", 20.0).with_alignment(UiTextAlignment::Center),
        ));
        let _subtitle = world.spawn((
            Parent(card),
            UiElement::from_anchor(UiAnchor::TopCenter, [0.0, 62.0], [260.0, 20.0]),
            UiText::new("Press P or choose an option below", 11.0)
                .with_color([0.60, 0.68, 0.78, 1.0])
                .with_alignment(UiTextAlignment::Center),
        ));
        let resume_entity = world.spawn((
            Parent(card),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 12.0], [180.0, 30.0]),
            UiButton {
                text: "Resume Game".to_string(),
                normal_color: [0.0, 0.30, 0.42, 0.80],
                hover_color: [0.0, 0.48, 0.64, 0.90],
                pressed_color: [0.0, 0.22, 0.32, 0.95],
                disabled_color: [0.15, 0.18, 0.22, 0.50],
                ..UiButton::default()
            },
        ));
        let exit_entity = world.spawn((
            Parent(card),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 56.0], [180.0, 30.0]),
            UiButton {
                text: exit_label.to_string(),
                normal_color: [0.0, 0.30, 0.42, 0.80],
                hover_color: [0.0, 0.48, 0.64, 0.90],
                pressed_color: [0.0, 0.22, 0.32, 0.95],
                disabled_color: [0.15, 0.18, 0.22, 0.50],
                ..UiButton::default()
            },
        ));
        Self {
            world,
            resume_entity,
            exit_entity,
        }
    }
}
