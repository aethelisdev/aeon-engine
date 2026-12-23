// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Declarative Iris UI pause menu builder shared by the editor Play viewport.
//!
//! Legacy non-canvas HUD fallback (`build_ingame_ecs_ui`) has been removed; all in-game ECS
//! [`UiCanvas`] trees render exclusively through [`crate::UnifiedRuntimeUiPass`].

use irisui_core::{AlignItems, Color, Insets, JustifyContent, Rect, Style, TextAlign};
use irisui_widgets::{Button, UiScope};

/// Semantic tag assigned to the In-Game Pause Menu Resume button.
pub const TAG_PLAY_RESUME: u64 = 2040;

/// Semantic tag assigned to the In-Game Pause Menu Exit button.
pub const TAG_PLAY_EXIT: u64 = 2041;

/// Builds the centered, interactive In-Game Pause Menu overlay when gameplay is paused.
///
/// Button click events are dispatched via semantic tags ([`TAG_PLAY_RESUME`], [`TAG_PLAY_EXIT`]).
pub fn build_in_game_pause_menu(scope: &mut UiScope<'_>, viewport_rect: Rect, exit_label: &str) {
    let card_w = 320.0;
    let card_h = 220.0;

    let backdrop_style = Style::new()
        .position_absolute()
        .left(0.0)
        .top(0.0)
        .width(viewport_rect.width)
        .height(viewport_rect.height)
        .background(Color::rgba(0.04, 0.05, 0.08, 0.70));

    let card_rect = Rect {
        x: (viewport_rect.width - card_w) * 0.5,
        y: (viewport_rect.height - card_h) * 0.5,
        width: card_w,
        height: card_h,
    };

    scope.container_named("InGamePauseBackdrop", backdrop_style, |card_scope| {
        build_pause_card(card_scope, card_rect, exit_label);
    });
}

fn build_pause_card(scope: &mut UiScope<'_>, card_rect: Rect, exit_label: &str) {
    let card_style = Style::new()
        .position_absolute()
        .left(card_rect.x)
        .top(card_rect.y)
        .flex_col()
        .align_items(AlignItems::Center)
        .padding_insets(Insets::new(24.0, 20.0, 20.0, 20.0))
        .gap(10.0)
        .width(card_rect.width)
        .height(card_rect.height)
        .background(Color::rgba(0.09, 0.11, 0.15, 0.96))
        .border(1.5, Color::rgba(0.0, 0.80, 1.0, 0.60))
        .border_radius(8.0)
        .box_shadow(0.0, 8.0, 24.0, Color::rgba(0.0, 0.0, 0.0, 0.80));

    scope.container_named("InGamePauseCard", card_style, |card| {
        card.container_named("InGamePauseTitle", Style::new(), |title| {
            title.label_custom(
                "GAME PAUSED",
                20.0,
                Color::rgba(1.0, 1.0, 1.0, 1.0),
                TextAlign::Center,
            );
        });

        card.label_custom(
            "Press P or choose an option below",
            11.0,
            Color::rgba(0.60, 0.68, 0.78, 1.0),
            TextAlign::Center,
        );

        let btn_group_style = Style::new()
            .flex_col()
            .align_items(AlignItems::Center)
            .gap(12.0)
            .width(230.0);

        card.container(btn_group_style, |btns| {
            let btn_style = Style::new()
                .width(180.0)
                .height(26.0)
                .padding_insets(Insets::new(5.0, 14.0, 5.0, 14.0))
                .background(Color::rgba(0.0, 0.30, 0.42, 0.60))
                .border(1.0, Color::rgba(0.0, 0.75, 0.95, 0.60))
                .border_radius(4.0)
                .align_items(AlignItems::Center)
                .justify_content(JustifyContent::Center);

            btns.add(
                Button::new("Resume Game")
                    .name("InGamePauseResumeButton")
                    .style(btn_style)
                    .tag(TAG_PLAY_RESUME),
            );
            btns.add(
                Button::new(exit_label)
                    .name("InGamePauseExitButton")
                    .style(btn_style)
                    .tag(TAG_PLAY_EXIT),
            );
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use irisui_core::{UiTree, WidgetId};

    fn collect_text_values(tree: &UiTree, current: WidgetId, out: &mut Vec<String>) {
        if let Some(node) = tree.get(current) {
            if let Some(t) = &node.text {
                out.push(t.clone());
            }
            for &child in &node.children {
                collect_text_values(tree, child, out);
            }
        }
    }

    #[test]
    fn test_pause_menu_builds_controls_with_semantic_tags() {
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("root");
        let vp = Rect::new(0.0, 0.0, 1280.0, 720.0);
        {
            let mut scope = UiScope::new(&mut tree, root);
            build_in_game_pause_menu(&mut scope, vp, "Exit Game");
        }

        let mut texts = Vec::new();
        collect_text_values(&tree, root, &mut texts);
        assert!(texts.iter().any(|t| t == "GAME PAUSED"));
        assert!(tree.find_node_by_tag(TAG_PLAY_RESUME).is_some());
        assert!(tree.find_node_by_tag(TAG_PLAY_EXIT).is_some());
    }
}
