// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Screen Transform (RectTransform) Component Inspector Card
//!
//! Renders the 2D layout properties of `UiElement` using declarative `UiScope`:
//! - Anchor Presets (interactive mapped ComboBox dropdown)
//! - Screen Offset X and Y (declarative 2D vector drag with "px" suffix)
//! - Size Width and Height (declarative 2D vector drag with "px" suffix)
//! - Pivot X and Y (declarative 2D vector drag)
//! - Z-Index (layer ordering integer scrubber)
//! - Alpha (opacity scalar scrubber)
//! - Visibility toggle checkbox

use crate::ui::iris_bridge::inspector::component_edit::edit_component_with;
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiAnchor, UiElement};
use irisui::prelude::*;
use irisui::widgets::declarative::scope::ComboRowLayout;
use irisui::workbench::ActionBus;

/// Converts a [`UiAnchor`] enum variant into its zero-based combobox dropdown index.
#[inline]
#[must_use]
pub fn anchor_to_index(anchor: UiAnchor) -> usize {
    match anchor {
        UiAnchor::TopLeft => 0,
        UiAnchor::TopCenter => 1,
        UiAnchor::TopRight => 2,
        UiAnchor::CenterLeft => 3,
        UiAnchor::Center => 4,
        UiAnchor::CenterRight => 5,
        UiAnchor::BottomLeft => 6,
        UiAnchor::BottomCenter => 7,
        UiAnchor::BottomRight => 8,
    }
}

/// Converts a zero-based combobox dropdown index into its corresponding [`UiAnchor`] variant.
#[inline]
#[must_use]
pub fn index_to_anchor(idx: usize) -> UiAnchor {
    match idx {
        0 => UiAnchor::TopLeft,
        1 => UiAnchor::TopCenter,
        2 => UiAnchor::TopRight,
        3 => UiAnchor::CenterLeft,
        4 => UiAnchor::Center,
        5 => UiAnchor::CenterRight,
        6 => UiAnchor::BottomLeft,
        7 => UiAnchor::BottomCenter,
        8 => UiAnchor::BottomRight,
        _ => UiAnchor::Center,
    }
}

/// Canonical component identifier of the 2D screen transform card (`ae_plugin_api::UiElement`).
///
/// Shared by the card header (delete button tag derivation through
/// [`UiScope::action_tag`]) and by the Inspector panel, which maps a click
/// on that tag into `EngineUiAction::RemoveComponent`. Both sides must use this single constant
/// so the encoded tag and the removed component name can never diverge.
pub const UI_ELEMENT_COMPONENT_NAME: &str = "UiElement";

/// Renders the declarative `📐 2D Screen Transform` card by mutating `UiElement` in-place
/// without intermediate `let` variables or heap allocations.
pub fn draw_ui_transform_card(scope: &mut UiScope<'_>, u: &mut UiElement) {
    scope.card_panel("UiTransformCard", |card| {
        card.card_header_desc(
            CardHeaderDescriptor::new("2D Screen Transform")
                .icon("📐")
                .color(card.theme().accent)
                .action("×", UiScope::action_tag(UI_ELEMENT_COMPONENT_NAME)),
        );

        // Row 1: Anchor Preset Selector Dropdown
        card.prop_combobox_mapped_styled(
            "Anchor:",
            anchor_to_index(u.anchor),
            &[
                "Top-Left",
                "Top-Center",
                "Top-Right",
                "Center-Left",
                "Center",
                "Center-Right",
                "Bottom-Left",
                "Bottom-Center",
                "Bottom-Right",
            ],
            ComboRowLayout::new(52.0, 90.0),
            &mut u.anchor,
            index_to_anchor,
        );

        // Row 2: Offset X & Y (px)
        card.prop_vec2("Offset", &mut u.offset, ["X", "Y"], 1.0);

        // Row 3: Size W & H (px)
        card.prop_vec2("Size", &mut u.size, ["W", "H"], 1.0);

        // Row 4: Pivot X & Y (0.0 .. 1.0)
        card.prop_vec2("Pivot", &mut u.pivot, ["X", "Y"], 0.05);

        // Row 5: Z-Index (Layer) and Alpha
        card.prop_i32("Layer (Z):", &mut u.z_index, -1000..=1000);
        card.prop_f32("Alpha (α):", &mut u.alpha, 0.0..=1.0, 0.05);

        // Row 6: Visibility Checkbox
        card.prop_checkbox("Visible", &mut u.visible);
    });
}

/// Builds the `📐 2D Screen Transform` card inside [`UiScope`] and dispatches any edit onto `action_bus`.
pub fn build_ui_transform_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_with::<UiElement>(
        scope,
        world,
        entity,
        UI_ELEMENT_COMPONENT_NAME,
        action_bus,
        draw_ui_transform_card,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_draw_ui_transform_card_standalone() {
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut element = UiElement {
            anchor: UiAnchor::Center,
            offset: [15.0, 25.0],
            size: [120.0, 45.0],
            pivot: [0.5, 0.5],
            z_index: 3,
            alpha: 0.9,
            visible: true,
        };

        let mut scope = UiScope::new(&mut tree, root);
        draw_ui_transform_card(&mut scope, &mut element);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("UiTransformCard")),
            "UiTransformCard container must be rendered"
        );
        tree.assert_node_exists("NumBox_Offset_X");
        tree.assert_node_exists("NumBox_Offset_Y");
        tree.assert_node_exists("NumBox_Size_W");
        tree.assert_node_exists("NumBox_Size_H");
        tree.assert_node_exists("NumBox_Pivot_X");
        tree.assert_node_exists("NumBox_Pivot_Y");
    }
}
