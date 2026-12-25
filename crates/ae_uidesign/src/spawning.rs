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
            | "UiDropdown"
            | "UiTabs"
            | "UiTooltip"
            | "UiContextMenu"
            | "UiRadialMenu"
            | "UiScrollBar"
            | "UiScrollView"
            | "UiSplitter"
            | "UiToast"
            | "UiVirtualList"
            | "UiTreeView"
            | "UiTable"
            | "UiVirtualJoystick"
            | "UiActionBar"
            | "UiKeybindWidget"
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
        UiElementType::Dropdown => world.spawn((
            Name("UI Dropdown".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [180.0, 34.0]).with_z_index(15),
            UiDropdown::default(),
        )),
        UiElementType::Tabs => world.spawn((
            Name("UI Tabs".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [320.0, 200.0]).with_z_index(5),
            UiTabs::default(),
        )),
        UiElementType::Tooltip => world.spawn((
            Name("UI Tooltip".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [180.0, 44.0]).with_z_index(50),
            UiTooltip::default(),
        )),
        UiElementType::ContextMenu => world.spawn((
            Name("UI Context Menu".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [180.0, 140.0]).with_z_index(60),
            UiContextMenu::default(),
        )),
        UiElementType::RadialMenu => world.spawn((
            Name("UI Radial Menu".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [220.0, 220.0]).with_z_index(55),
            UiRadialMenu::default(),
        )),
        UiElementType::ScrollBar => world.spawn((
            Name("UI Scroll Bar".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [16.0, 200.0]).with_z_index(10),
            UiScrollBar::default(),
        )),
        UiElementType::ScrollView => world.spawn((
            Name("UI Scroll View".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [320.0, 240.0]).with_z_index(5),
            UiScrollView::default(),
        )),
        UiElementType::Splitter => world.spawn((
            Name("UI Splitter".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [400.0, 240.0]).with_z_index(5),
            UiSplitter::default(),
        )),
        UiElementType::Toast => world.spawn((
            Name("UI Toast".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::TopRight, [-24.0, 24.0], [280.0, 52.0])
                .with_z_index(80),
            UiToast::default(),
        )),
        UiElementType::VirtualList => world.spawn((
            Name("UI Virtual List".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [280.0, 260.0]).with_z_index(5),
            UiVirtualList::default(),
        )),
        UiElementType::TreeView => world.spawn((
            Name("UI Tree View".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [260.0, 260.0]).with_z_index(5),
            UiTreeView::default(),
        )),
        UiElementType::Table => world.spawn((
            Name("UI Table".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [420.0, 260.0]).with_z_index(5),
            UiTable::default(),
        )),
        UiElementType::ColorPicker => world.spawn((
            Name("UI Color Picker".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [240.0, 220.0]).with_z_index(12),
            UiColorPicker::default(),
        )),
        UiElementType::SpinBox => world.spawn((
            Name("UI Spin Box".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [140.0, 32.0]).with_z_index(10),
            UiSpinBox::default(),
        )),
        UiElementType::ToggleGroup => world.spawn((
            Name("UI Toggle Group".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [220.0, 120.0]).with_z_index(8),
            UiToggleGroup::default(),
        )),
        UiElementType::RadioOption => world.spawn((
            Name("UI Radio Option".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [140.0, 24.0]).with_z_index(10),
            UiRadioOption::default(),
        )),
        UiElementType::VirtualJoystick => world.spawn((
            Name("UI Virtual Joystick".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::BottomLeft, [48.0, -48.0], [128.0, 128.0])
                .with_z_index(20),
            UiVirtualJoystick::default(),
        )),
        UiElementType::ActionBar => world.spawn((
            Name("UI Action Bar".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::BottomCenter, [0.0, -28.0], [360.0, 56.0])
                .with_z_index(20),
            UiActionBar::default(),
        )),
        UiElementType::Keybind => world.spawn((
            Name("UI Keybind".to_string()),
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::Center, [0.0, 0.0], [240.0, 32.0]).with_z_index(10),
            UiKeybindWidget::default(),
        )),
    }
}
