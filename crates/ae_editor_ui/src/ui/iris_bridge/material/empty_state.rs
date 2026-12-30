// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Material & Surface Studio Empty States
//!
//! Declarative centered empty state and fallback cards stretching cleanly inside
//! flexbox containers via [`UiScope`] without hardcoded width subtraction.

use crate::ui::iris_bridge::empty_state::{
    EmptyStateCardSpec, render_empty_state_card, render_empty_state_card_with_footer,
};
use crate::ui::iris_bridge::icons::{ICON_CUBE, ICON_MATERIAL, ICON_PLUS};
use crate::ui::iris_bridge::inspector::component_edit::emit_action_opt;
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Builds an empty-state placeholder card when no entity is currently selected directly on [`UiScope`].
pub fn build_no_entity_selected(scope: &mut UiScope<'_>) {
    render_empty_state_card(
        scope,
        &EmptyStateCardSpec {
            icon_uv: ICON_MATERIAL,
            icon_tint: Color::rgba(0.0, 0.85, 1.0, 0.65),
            title: "No Entity Selected",
            desc_line_1: "Select a 3D model or 2D sprite in the",
            desc_line_2: "viewport or hierarchy to edit materials.",
        },
    );
}

/// Builds an empty-state placeholder card when the selected entity has no `ModelId` or `SpriteId`.
pub fn build_no_renderable_geometry(
    scope: &mut UiScope<'_>,
    entity: Option<ae_ecs::Entity>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    render_empty_state_card_with_footer(
        scope,
        &EmptyStateCardSpec {
            icon_uv: ICON_CUBE,
            icon_tint: Color::rgba(0.95, 0.65, 0.25, 0.75),
            title: "No Renderable Geometry",
            desc_line_1: "Selected entity does not have a",
            desc_line_2: "3D Model or 2D Sprite component attached.",
        },
        |card| {
            card.container(
                Style::new()
                    .flex_row()
                    .justify_content(JustifyContent::Center)
                    .padding_insets(Insets::new(6.0, 0.0, 0.0, 0.0)),
                |r| {
                    r.button_with_icon_styled_tagged(
                        ICON_PLUS,
                        Color::rgba(0.0, 0.85, 1.0, 0.95),
                        "Add Texture / Sprite",
                        Some(160.0),
                        r.tag_for("Add Texture / Sprite"),
                    )
                    .on_click(|| {
                        emit_action_opt(
                            action_bus,
                            entity.map(EngineUiAction::PickAndAssignEntityTexture),
                        );
                    });
                },
            );
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_material_no_entity_selected_uses_material_tab_icon_and_left_labels() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut scope = UiScope::new(&mut tree, root);
        build_no_entity_selected(&mut scope);
        scope.finish_layout(Rect::new(0.0, 0.0, 320.0, 600.0));

        assert_eq!(
            tree.node_named("EmptySelectionIcon")
                .expect("EmptySelectionIcon must exist")
                .texture_uv,
            Some(ICON_MATERIAL)
        );
        let desc1 = tree
            .node_named("EmptySelectionDesc1")
            .expect("EmptySelectionDesc1 must exist");
        let desc2 = tree
            .node_named("EmptySelectionDesc2")
            .expect("EmptySelectionDesc2 must exist");
        assert_eq!(desc1.text_align, TextAlign::Left);
        assert_eq!(desc2.text_align, TextAlign::Left);
        assert_eq!(desc1.computed_rect.x, desc2.computed_rect.x);
    }

    #[test]
    fn test_material_no_renderable_geometry_handles_none_entity_safely() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root must be created");
        let mut bus = ActionBus::new();
        let mut scope = UiScope::new(&mut tree, root);
        build_no_renderable_geometry(&mut scope, None, &mut bus);
        scope.finish_layout(Rect::new(0.0, 0.0, 320.0, 600.0));

        assert_eq!(
            tree.node_named("EmptySelectionIcon")
                .expect("EmptySelectionIcon must exist")
                .texture_uv,
            Some(ICON_CUBE)
        );
        assert!(bus.drain().next().is_none());
    }
}
