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

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::{SectionDesc, draw_component_section};
use crate::ui::types::EngineUiAction;
use ae_plugin_api::{UiAnchor, UiElement};
use irisui::prelude::*;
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

const ANCHOR_LABELS: [&str; 9] = [
    "Top-Left",
    "Top-Center",
    "Top-Right",
    "Center-Left",
    "Center",
    "Center-Right",
    "Bottom-Left",
    "Bottom-Center",
    "Bottom-Right",
];

fn draw_ui_transform_fields(scope: &mut UiScope<'_>, u: &mut UiElement) {
    scope.edit_snapshot(
        &u.anchor_preset(),
        |s, preset| {
            fields::prop_combobox(
                s,
                "Anchor",
                anchor_to_index(*preset),
                &ANCHOR_LABELS,
                preset,
                index_to_anchor,
            );
        },
        |_, next| u.set_anchor_preset(next),
    );
    fields::prop_vec2(scope, "Offset", &mut u.anchored_position, ["X", "Y"], 1.0);
    fields::prop_vec2(scope, "Size", &mut u.size_delta, ["W", "H"], 1.0);
    fields::prop_vec2(scope, "Pivot", &mut u.pivot, ["X", "Y"], 0.05);
    scope.edit_snapshot(
        &[u.hit_test_padding[0], u.hit_test_padding[1]],
        |s, lt| fields::prop_vec2(s, "Hit Pad LT", lt, ["L", "T"], 1.0),
        |_, next| {
            u.hit_test_padding[0] = next[0];
            u.hit_test_padding[1] = next[1];
        },
    );
    scope.edit_snapshot(
        &[u.hit_test_padding[2], u.hit_test_padding[3]],
        |s, rb| fields::prop_vec2(s, "Hit Pad RB", rb, ["R", "B"], 1.0),
        |_, next| {
            u.hit_test_padding[2] = next[0];
            u.hit_test_padding[3] = next[1];
        },
    );
    fields::prop_i32(scope, "Layer (Z)", &mut u.z_index, -1000..=1000);
    fields::prop_f32(scope, "Alpha (α)", &mut u.alpha, 0.0..=1.0, 0.05);
    fields::prop_bool(scope, "Visible", &mut u.visible);
    fields::prop_bool(scope, "Raycast Target", &mut u.raycast_target);
    fields::prop_bool(scope, "Ignore Layout", &mut u.ignore_layout);
}

/// Renders the declarative `📐 2D Screen Transform` card by mutating `UiElement` in-place
/// without intermediate `let` variables or heap allocations.
pub fn draw_ui_transform_card(scope: &mut UiScope<'_>, u: &mut UiElement) {
    draw_component_section(
        scope,
        SectionDesc::new(
            "UiTransformCard",
            UI_ELEMENT_COMPONENT_NAME,
            "2D Screen Transform",
            "",
            scope.theme().accent,
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_UI_PANEL)
        .resettable(false),
        |body| draw_ui_transform_fields(body, u),
    );
}

/// Builds the `📐 2D Screen Transform` card inside [`UiScope`] and dispatches any edit onto `action_bus`.
pub fn build_ui_transform_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<UiElement>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "UiTransformCard",
            UI_ELEMENT_COMPONENT_NAME,
            "2D Screen Transform",
            "",
            scope.theme().accent,
        )
        .atlas_icon(crate::ui::iris_bridge::icons::ICON_UI_PANEL),
        action_bus,
        draw_ui_transform_fields,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_draw_ui_transform_card_standalone() {
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut element = UiElement::from_anchor(UiAnchor::Center, [15.0, 25.0], [120.0, 45.0])
            .with_z_index(3)
            .with_alpha(0.9);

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
