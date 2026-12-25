// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven UI Element spawning and authoritative [`UiCanvas`] root ownership helpers.

use crate::types::UiElementType;
use ae_ecs::{Entity, World};
use ae_plugin_api::*;

const MAX_PARENT_WALK_DEPTH: usize = 64;

/// Returns `true` when `type_name` identifies a scene UI widget or layout component that requires
/// an ancestor [`UiCanvas`] to be rendered in Play mode.
#[must_use]
pub fn is_ui_scene_component(type_name: &str) -> bool {
    matches!(
        type_name,
        "UiElement"
            | "UiPanel"
            | "UiText"
            | "UiButton"
            | "UiImage"
            | "UiProgressBar"
            | "UiSlider"
            | "UiCheckbox"
            | "UiTextInput"
            | "UiVectorCanvas"
            | "UiLayoutGroup"
            | "UiLayoutFlow"
            | "UiToggleGroup"
            | "UiRadioOption"
            | "UiSpinBox"
            | "UiColorPicker"
            | "UiRenderTargetSurface"
    )
}

/// Returns the primary [`UiCanvas`] entity in `world` ordered by `(sorting_order, entity_bits)`,
/// or spawns a default root `"UI Canvas"` (without `UiElement`, keeping the Outliner uncluttered
/// and preventing a full-screen background hit box on the Designer canvas).
pub fn ensure_ui_canvas(world: &mut World) -> Entity {
    let existing = world
        .query::<(Entity, &UiCanvas)>()
        .iter()
        .map(|(ent, canvas)| (canvas.sorting_order, ent.to_bits().get(), ent))
        .min();
    if let Some((_, _, canvas)) = existing {
        return canvas;
    }
    world.spawn((Name("UI Canvas".to_string()), UiCanvas::default()))
}

fn find_ancestor_canvas(world: &World, entity: Entity) -> Option<Entity> {
    let mut cur = entity;
    for _ in 0..MAX_PARENT_WALK_DEPTH {
        if !world.contains(cur) {
            return None;
        }
        if world.has::<UiCanvas>(cur) {
            return Some(cur);
        }
        let Ok(parent) = world.get_copied::<Parent>(cur) else {
            return None;
        };
        if parent.0 == cur {
            return None;
        }
        cur = parent.0;
    }
    None
}

/// Ensures `entity` is reachable from a [`UiCanvas`] root so Play-mode `collect_sorted_canvases`
/// discovers and renders it.
///
/// - If `entity` already has [`UiCanvas`] or descends from one, returns that existing canvas.
/// - If `entity` is a root node (no [`Parent`]), creates/reuses the scene [`UiCanvas`] and inserts
///   `Parent(canvas)` on `entity`.
/// - If `entity` is already parented under a non-canvas hierarchy or missing from `world`, leaves
///   its hierarchy untouched and returns `None`.
pub fn attach_to_ui_canvas(world: &mut World, entity: Entity) -> Option<Entity> {
    if !world.contains(entity) {
        return None;
    }
    if let Some(existing_canvas) = find_ancestor_canvas(world, entity) {
        return Some(existing_canvas);
    }
    if world.has::<Parent>(entity) {
        return None;
    }
    let canvas = ensure_ui_canvas(world);
    let _ = world.insert_one(entity, Parent(canvas));
    Some(canvas)
}

/// Spawns a canonical UI primitive entity parented under the scene's [`UiCanvas`] so it renders
/// immediately in both the UI Designer canvas and Play mode.
pub fn spawn_ui_element(world: &mut World, ui_type: UiElementType) -> Entity {
    let canvas = ensure_ui_canvas(world);
    match ui_type {
        UiElementType::Panel => world.spawn((
            Name("UI Panel".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [300.0, 200.0]).with_z_index(0),
            UiPanel::default(),
        )),
        UiElementType::ProgressBar => world.spawn((
            Name("UI Progress Bar".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [240.0, 24.0]).with_z_index(10),
            UiProgressBar::default(),
        )),
        UiElementType::Text => world.spawn((
            Name("UI Text".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [200.0, 30.0]).with_z_index(10),
            UiText::new("Sample Text", 16.0),
        )),
        UiElementType::Button => world.spawn((
            Name("UI Button".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [140.0, 36.0]).with_z_index(10),
            UiButton::default(),
        )),
        UiElementType::Image => world.spawn((
            Name("UI Image".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [64.0, 64.0]).with_z_index(10),
            UiImage::default(),
        )),
        UiElementType::Slider => world.spawn((
            Name("UI Slider".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [160.0, 24.0]).with_z_index(10),
            UiSlider::default(),
        )),
        UiElementType::Checkbox => world.spawn((
            Name("UI Checkbox".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [120.0, 24.0]).with_z_index(10),
            UiCheckbox::default(),
        )),
        UiElementType::TextInput => world.spawn((
            Name("UI Text Input".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [180.0, 32.0]).with_z_index(10),
            UiTextInput::default(),
        )),
    }
}
