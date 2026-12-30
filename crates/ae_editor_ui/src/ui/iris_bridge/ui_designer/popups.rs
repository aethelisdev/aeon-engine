// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Aspect Ratio Presets & Add-Element Palette
//!
//! Provides static dropdown preset definitions for aspect ratios and declarative
//! spawn palette items routed directly to [`ActionBus<EngineUiAction>`].

use super::types::{
    CanvasAspectRatio, UI_DESIGNER_TAG_ADD_ELEMENT_BTN, UiElementType, make_add_item_tag,
    make_aspect_item_tag,
};
use crate::ui::panel_layout::PanelId;
use crate::ui::types::EngineUiAction;
use irisui::dock::DeferredNotifier;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Canonical aspect ratio preset ordering exposed in the toolbar selector.
pub const ASPECT_RATIO_PRESETS: [CanvasAspectRatio; 4] = [
    CanvasAspectRatio::Ratio16x9,
    CanvasAspectRatio::Ratio16x10,
    CanvasAspectRatio::Ratio4x3,
    CanvasAspectRatio::Ratio21x9,
];

/// Declarative options consumed by `anchored_select_pill` for canvas aspect ratios.
pub const ASPECT_RATIO_OPTIONS: &[AnchoredSelectOption<'_>] = &[
    AnchoredSelectOption::new(
        make_aspect_item_tag(0),
        Some(UiIcon::Atlas(
            crate::ui::iris_bridge::icons::ICON_SET_SQUARE,
        )),
        "16:9 (1080p Full HD)",
    ),
    AnchoredSelectOption::new(
        make_aspect_item_tag(1),
        Some(UiIcon::Atlas(
            crate::ui::iris_bridge::icons::ICON_SET_SQUARE,
        )),
        "16:10 (WUXGA)",
    ),
    AnchoredSelectOption::new(
        make_aspect_item_tag(2),
        Some(UiIcon::Atlas(
            crate::ui::iris_bridge::icons::ICON_SET_SQUARE,
        )),
        "4:3 (Classic)",
    ),
    AnchoredSelectOption::new(
        make_aspect_item_tag(3),
        Some(UiIcon::Atlas(
            crate::ui::iris_bridge::icons::ICON_SET_SQUARE,
        )),
        "21:9 (Ultrawide)",
    ),
];

/// Returns the zero-based option index matching `ratio` inside [`ASPECT_RATIO_PRESETS`].
#[inline]
#[must_use]
pub const fn aspect_ratio_index(ratio: CanvasAspectRatio) -> usize {
    match ratio {
        CanvasAspectRatio::Ratio16x9 => 0,
        CanvasAspectRatio::Ratio16x10 => 1,
        CanvasAspectRatio::Ratio4x3 => 2,
        CanvasAspectRatio::Ratio21x9 => 3,
    }
}

/// Ordered catalog of basic UI element types shown directly in the Add Element popup.
pub const UI_ELEMENT_TYPES: [UiElementType; 8] = [
    UiElementType::Panel,
    UiElementType::ProgressBar,
    UiElementType::Text,
    UiElementType::Button,
    UiElementType::Image,
    UiElementType::Slider,
    UiElementType::Checkbox,
    UiElementType::TextInput,
];

const UI_COMPOSITE_CONTROLS: [UiElementType; 4] = [
    UiElementType::ColorPicker,
    UiElementType::SpinBox,
    UiElementType::ToggleGroup,
    UiElementType::RadioOption,
];

const UI_COMPOSITE_MENUS: [UiElementType; 5] = [
    UiElementType::Dropdown,
    UiElementType::Tabs,
    UiElementType::Tooltip,
    UiElementType::ContextMenu,
    UiElementType::RadialMenu,
];

const UI_COMPOSITE_CONTAINERS: [UiElementType; 4] = [
    UiElementType::ScrollBar,
    UiElementType::ScrollView,
    UiElementType::Splitter,
    UiElementType::Toast,
];

const UI_COMPOSITE_DATA: [UiElementType; 3] = [
    UiElementType::VirtualList,
    UiElementType::TreeView,
    UiElementType::Table,
];

const UI_COMPOSITE_DEVICE: [UiElementType; 3] = [
    UiElementType::VirtualJoystick,
    UiElementType::ActionBar,
    UiElementType::Keybind,
];

struct PaletteSubmenu {
    popup_name: &'static str,
    label: &'static str,
    icon: UiIcon,
    tag_idx: usize,
    base_idx: usize,
    items: &'static [UiElementType],
}

const COMPOSITE_SUBMENUS: &[PaletteSubmenu] = &[
    PaletteSubmenu {
        popup_name: "AddCompositeControls",
        label: "Controls",
        icon: UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_PALETTE),
        tag_idx: 100,
        base_idx: 8,
        items: &UI_COMPOSITE_CONTROLS,
    },
    PaletteSubmenu {
        popup_name: "AddCompositeMenus",
        label: "Menus & Overlays",
        icon: UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_LIST),
        tag_idx: 101,
        base_idx: 12,
        items: &UI_COMPOSITE_MENUS,
    },
    PaletteSubmenu {
        popup_name: "AddCompositeContainers",
        label: "Containers",
        icon: UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SCRIPT),
        tag_idx: 102,
        base_idx: 17,
        items: &UI_COMPOSITE_CONTAINERS,
    },
    PaletteSubmenu {
        popup_name: "AddCompositeData",
        label: "Data Views",
        icon: UiIcon::Glyph("⊞"),
        tag_idx: 103,
        base_idx: 21,
        items: &UI_COMPOSITE_DATA,
    },
    PaletteSubmenu {
        popup_name: "AddCompositeDevice",
        label: "Input & Device",
        icon: UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_JOYSTICK),
        tag_idx: 104,
        base_idx: 24,
        items: &UI_COMPOSITE_DEVICE,
    },
];

fn emit_add_element_item(
    menu: &mut UiScope<'_>,
    idx: usize,
    elem_type: UiElementType,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    menu.dropdown_item_autoclose(
        make_add_item_tag(idx),
        elem_type.icon(),
        elem_type.label(),
        None,
        true,
    )
    .on_click(|| {
        action_bus.emit(EngineUiAction::SpawnUiElement(elem_type));
        notifier.tag_redraw(PanelId::UiDesigner);
    });
}

fn emit_composite_submenu(
    menu: &mut UiScope<'_>,
    group: &PaletteSubmenu,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    menu.submenu_named_with_ui_icon_inner(
        group.popup_name,
        group.label,
        Some(group.icon),
        UiTag(make_add_item_tag(group.tag_idx)),
        |sub| {
            group.items.iter().enumerate().for_each(|(offset, &t)| {
                emit_add_element_item(sub, group.base_idx + offset, t, action_bus, notifier)
            });
        },
    );
}

/// Builds the anchored `Add Element` palette popup when active in [`UiTree`](irisui_core::UiTree).
///
/// Clicking an item emits [`EngineUiAction::SpawnUiElement`] directly onto `action_bus` and marks
/// [`PanelId::UiDesigner`] dirty for redraw.
pub fn build_add_element_popup(
    scope: &mut UiScope<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    notifier: &mut DeferredNotifier<PanelId>,
) {
    scope.scoped_popup_anchored_auto(
        "AddElementPopup",
        UI_DESIGNER_TAG_ADD_ELEMENT_BTN,
        220.0,
        PopupPlacement::Below,
        |menu| {
            UI_ELEMENT_TYPES
                .iter()
                .enumerate()
                .for_each(|(idx, &t)| emit_add_element_item(menu, idx, t, action_bus, notifier));
            menu.divider_themed();
            COMPOSITE_SUBMENUS
                .iter()
                .for_each(|group| emit_composite_submenu(menu, group, action_bus, notifier));
        },
    );
}
