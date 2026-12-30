// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Scene Hierarchy `➕` Static Cascading Add Menu
//!
//! Defines the compile-time static menu trees (`const &[CascadingMenuEntry]`) for
//! spawning 3D shapes, 2D sprites, UI Canvas widgets, asset imports, and benchmarks
//! with zero heap allocations and direct `UiTree` + `ActionBus` wiring.

use super::types::{AddSubmenuId, HIERARCHY_TAG_ADD_BUTTON};
use crate::ui::UiElementType;
use crate::ui::iris_bridge::icons::{ICON_CUBE, ICON_FOLDER, ICON_SPHERE};
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

const ADD_MENU_UI_CONTROLS: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "Color Picker",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PALETTE),
        EngineUiAction::SpawnUiElement(UiElementType::ColorPicker),
    ),
    CascadingMenuEntry::item_with_icon(
        "Spin Box",
        UiIcon::Glyph("±"),
        EngineUiAction::SpawnUiElement(UiElementType::SpinBox),
    ),
    CascadingMenuEntry::item_with_icon(
        "Toggle Group",
        UiIcon::Glyph("◉"),
        EngineUiAction::SpawnUiElement(UiElementType::ToggleGroup),
    ),
    CascadingMenuEntry::item_with_icon(
        "Radio Option",
        UiIcon::Glyph("○"),
        EngineUiAction::SpawnUiElement(UiElementType::RadioOption),
    ),
];

const ADD_MENU_UI_MENUS: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "Dropdown Menu",
        UiIcon::Glyph("▾"),
        EngineUiAction::SpawnUiElement(UiElementType::Dropdown),
    ),
    CascadingMenuEntry::item_with_icon(
        "Tabs Container",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_TABS),
        EngineUiAction::SpawnUiElement(UiElementType::Tabs),
    ),
    CascadingMenuEntry::item_with_icon(
        "Tooltip Overlay",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_TOOLTIP),
        EngineUiAction::SpawnUiElement(UiElementType::Tooltip),
    ),
    CascadingMenuEntry::item_with_icon(
        "Context Menu",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_LIST),
        EngineUiAction::SpawnUiElement(UiElementType::ContextMenu),
    ),
    CascadingMenuEntry::item_with_icon(
        "Radial Menu",
        UiIcon::Glyph("◎"),
        EngineUiAction::SpawnUiElement(UiElementType::RadialMenu),
    ),
];

const ADD_MENU_UI_CONTAINERS: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "Scroll Bar",
        UiIcon::Glyph("↕"),
        EngineUiAction::SpawnUiElement(UiElementType::ScrollBar),
    ),
    CascadingMenuEntry::item_with_icon(
        "Scroll View",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SCRIPT),
        EngineUiAction::SpawnUiElement(UiElementType::ScrollView),
    ),
    CascadingMenuEntry::item_with_icon(
        "Splitter Pane",
        UiIcon::Glyph("⫿"),
        EngineUiAction::SpawnUiElement(UiElementType::Splitter),
    ),
    CascadingMenuEntry::item_with_icon(
        "Toast Banner",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_BELL),
        EngineUiAction::SpawnUiElement(UiElementType::Toast),
    ),
];

const ADD_MENU_UI_DATA: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "Virtual List",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_LIST),
        EngineUiAction::SpawnUiElement(UiElementType::VirtualList),
    ),
    CascadingMenuEntry::item_with_icon(
        "Tree View",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_HIERARCHY),
        EngineUiAction::SpawnUiElement(UiElementType::TreeView),
    ),
    CascadingMenuEntry::item_with_icon(
        "Data Table",
        UiIcon::Glyph("⊞"),
        EngineUiAction::SpawnUiElement(UiElementType::Table),
    ),
];

const ADD_MENU_UI_DEVICE: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "Virtual Joystick",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_JOYSTICK),
        EngineUiAction::SpawnUiElement(UiElementType::VirtualJoystick),
    ),
    CascadingMenuEntry::item_with_icon(
        "Action Bar",
        UiIcon::Glyph("▦"),
        EngineUiAction::SpawnUiElement(UiElementType::ActionBar),
    ),
    CascadingMenuEntry::item_with_icon(
        "Keybind Capture",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_KEYBOARD),
        EngineUiAction::SpawnUiElement(UiElementType::Keybind),
    ),
];

const ADD_MENU_UI_CANVAS: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "Panel / Canvas Box",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_BLOCK),
        EngineUiAction::SpawnUiElement(UiElementType::Panel),
    ),
    CascadingMenuEntry::item_with_icon(
        "Text Label",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_TEXT),
        EngineUiAction::SpawnUiElement(UiElementType::Text),
    ),
    CascadingMenuEntry::item_with_icon(
        "Interactive Button",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_BUTTON),
        EngineUiAction::SpawnUiElement(UiElementType::Button),
    ),
    CascadingMenuEntry::item_with_icon(
        "Image / Icon",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_IMAGE),
        EngineUiAction::SpawnUiElement(UiElementType::Image),
    ),
    CascadingMenuEntry::item_with_icon(
        "Progress Bar",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_STATS),
        EngineUiAction::SpawnUiElement(UiElementType::ProgressBar),
    ),
    CascadingMenuEntry::item_with_icon(
        "Numeric Slider",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SLIDERS),
        EngineUiAction::SpawnUiElement(UiElementType::Slider),
    ),
    CascadingMenuEntry::item_with_icon(
        "Toggle Checkbox",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_CHECKBOX),
        EngineUiAction::SpawnUiElement(UiElementType::Checkbox),
    ),
    CascadingMenuEntry::item_with_icon(
        "Text Input Field",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_TEXT_INPUT),
        EngineUiAction::SpawnUiElement(UiElementType::TextInput),
    ),
    CascadingMenuEntry::separator(),
    CascadingMenuEntry::submenu(
        "Controls",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PALETTE)),
        UiTag::from_str("hierarchy.add.ui.controls"),
        ADD_MENU_UI_CONTROLS,
    ),
    CascadingMenuEntry::submenu(
        "Menus & Overlays",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_LIST)),
        UiTag::from_str("hierarchy.add.ui.menus"),
        ADD_MENU_UI_MENUS,
    ),
    CascadingMenuEntry::submenu(
        "Containers",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SCRIPT)),
        UiTag::from_str("hierarchy.add.ui.containers"),
        ADD_MENU_UI_CONTAINERS,
    ),
    CascadingMenuEntry::submenu(
        "Data Views",
        Some(UiIcon::Glyph("⊞")),
        UiTag::from_str("hierarchy.add.ui.data"),
        ADD_MENU_UI_DATA,
    ),
    CascadingMenuEntry::submenu(
        "Input & Device",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_JOYSTICK)),
        UiTag::from_str("hierarchy.add.ui.device"),
        ADD_MENU_UI_DEVICE,
    ),
];

const ADD_MENU_ASSETS_PREFABS: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "3D Model...",
        UiIcon::Atlas(ICON_CUBE),
        EngineUiAction::OpenModelDialog,
    ),
    CascadingMenuEntry::item_with_icon(
        "Load Prefab...",
        UiIcon::Atlas(ICON_FOLDER),
        EngineUiAction::OpenLoadPrefabDialog,
    ),
];

const ADD_MENU_2D_OBJECTS: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "Sprite",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_IMAGE),
        EngineUiAction::SpawnDefaultSprite,
    ),
    CascadingMenuEntry::item_with_icon(
        "Player Sprite",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_RUNNER),
        EngineUiAction::SpawnPlayerSprite,
    ),
    CascadingMenuEntry::item_with_icon(
        "Empty 2D Object",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PACKAGE),
        EngineUiAction::SpawnEmpty2D,
    ),
];

const ADD_MENU_3D_OBJECTS: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "Cube",
        UiIcon::Atlas(ICON_CUBE),
        EngineUiAction::SpawnShape(ae_plugin_api::Shape::Cube),
    ),
    CascadingMenuEntry::item_with_icon(
        "Sphere",
        UiIcon::Atlas(ICON_SPHERE),
        EngineUiAction::SpawnShape(ae_plugin_api::Shape::Sphere),
    ),
    CascadingMenuEntry::item_with_icon(
        "Cylinder",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_FLASK),
        EngineUiAction::SpawnShape(ae_plugin_api::Shape::Cylinder),
    ),
    CascadingMenuEntry::item_with_icon(
        "Capsule",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_CAPSULE),
        EngineUiAction::SpawnShape(ae_plugin_api::Shape::Capsule),
    ),
    CascadingMenuEntry::item_with_icon(
        "Torus",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_TORUS),
        EngineUiAction::SpawnShape(ae_plugin_api::Shape::Torus),
    ),
    CascadingMenuEntry::item_with_icon(
        "Triangle",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SET_SQUARE),
        EngineUiAction::SpawnShape(ae_plugin_api::Shape::Triangle),
    ),
];

const ADD_MENU_STRESS_BENCHMARKS: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::item_with_icon(
        "OpenWorld (10km)",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_CASTLE),
        EngineUiAction::AaaOpenWorldTest,
    ),
    CascadingMenuEntry::item_with_icon(
        "10,000 Entities",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_LIGHTNING),
        EngineUiAction::StressTest(10_000),
    ),
    CascadingMenuEntry::item_with_icon(
        "100,000 Entities",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_LIGHTNING),
        EngineUiAction::StressTest(100_000),
    ),
    CascadingMenuEntry::item_with_icon(
        "10,000,000 Universe",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_LIGHTNING),
        EngineUiAction::StressTest(10_000_000),
    ),
    CascadingMenuEntry::item_with_icon(
        "Explode!",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_EXPLOSION),
        EngineUiAction::Explode,
    ),
];

const ADD_MENU_ROOT_2D: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::submenu(
        "2D Objects",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_IMAGE)),
        AddSubmenuId::Objects2D.tag(),
        ADD_MENU_2D_OBJECTS,
    ),
    CascadingMenuEntry::submenu(
        "UI & Canvas",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PALETTE)),
        AddSubmenuId::UiCanvas.tag(),
        ADD_MENU_UI_CANVAS,
    ),
    CascadingMenuEntry::submenu(
        "Assets & Prefabs",
        Some(UiIcon::Atlas(ICON_FOLDER)),
        AddSubmenuId::AssetsPrefabs.tag(),
        ADD_MENU_ASSETS_PREFABS,
    ),
];

const ADD_MENU_ROOT_3D: &[CascadingMenuEntry<'static, EngineUiAction>] = &[
    CascadingMenuEntry::submenu(
        "3D Objects",
        Some(UiIcon::Atlas(ICON_CUBE)),
        AddSubmenuId::Objects3D.tag(),
        ADD_MENU_3D_OBJECTS,
    ),
    CascadingMenuEntry::submenu(
        "UI & Canvas",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PALETTE)),
        AddSubmenuId::UiCanvas.tag(),
        ADD_MENU_UI_CANVAS,
    ),
    CascadingMenuEntry::submenu(
        "Assets & Prefabs",
        Some(UiIcon::Atlas(ICON_FOLDER)),
        AddSubmenuId::AssetsPrefabs.tag(),
        ADD_MENU_ASSETS_PREFABS,
    ),
    CascadingMenuEntry::separator(),
    CascadingMenuEntry::item_with_icon(
        "Phase 1 Test Sandbox",
        UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_GAMEPAD),
        EngineUiAction::SpawnPhase1TestSandbox,
    ),
    CascadingMenuEntry::submenu(
        "Stress Benchmarks",
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_LIGHTNING)),
        AddSubmenuId::StressBenchmarks.tag(),
        ADD_MENU_STRESS_BENCHMARKS,
    ),
];

/// Returns the compile-time static menu hierarchy for either 2D or 3D editor mode.
#[inline]
#[must_use]
pub const fn hierarchy_add_menu_entries(
    is_2d: bool,
) -> &'static [CascadingMenuEntry<'static, EngineUiAction>] {
    if is_2d {
        ADD_MENU_ROOT_2D
    } else {
        ADD_MENU_ROOT_3D
    }
}

/// Draws the cascading `➕` Add Menu directly into [`UiScope`] when `HIERARCHY_TAG_ADD_BUTTON`
/// is active, emitting clicked spawn actions directly to [`ActionBus`].
pub fn draw_hierarchy_add_menu(
    scope: &mut UiScope<'_>,
    is_2d: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) -> Option<Rect> {
    scope
        .scoped_cascading_popup_anchored_auto(
            "HierarchyAddMenu",
            HIERARCHY_TAG_ADD_BUTTON.raw(),
            CascadingPopupConfig::new(185.0, PopupPlacement::Below),
            |card| {
                card.render_cascading_entries(hierarchy_add_menu_entries(is_2d), &mut |action| {
                    action_bus.emit(action.clone())
                });
            },
        )
        .map(|res| res.response.rect)
}
