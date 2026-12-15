// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # SpriteRenderer Component Inspector Card
//!
//! Pure declarative inspector view for [`ae_plugin_api::SpriteRenderer`] exposing visibility,
//! planar world dimensions (`size`), [`SpriteDrawMode`] (`Simple`, `Sliced`, `Tiled`) with
//! conditional 9-slice border fields, color tint, flip toggles, sorting layers, and UV bounds.

use ae_plugin_api::{SpriteDrawMode, SpriteRenderer};
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use crate::ui::iris_bridge::icons::ICON_SPARKLE;
use crate::ui::iris_bridge::inspector::component_edit::edit_component_with;
use crate::ui::types::EngineUiAction;

const DRAW_MODE_LABELS: [&str; 3] = ["Simple", "Sliced", "Tiled"];

#[inline]
#[must_use]
const fn draw_mode_to_index(mode: &SpriteDrawMode) -> usize {
    match mode {
        SpriteDrawMode::Simple => 0,
        SpriteDrawMode::Sliced { .. } => 1,
        SpriteDrawMode::Tiled => 2,
    }
}

#[inline]
#[must_use]
const fn index_to_draw_mode(idx: usize) -> SpriteDrawMode {
    match idx {
        1 => SpriteDrawMode::sliced(0.25, 0.25, 0.25, 0.25),
        2 => SpriteDrawMode::Tiled,
        _ => SpriteDrawMode::Simple,
    }
}

fn draw_tint_row(scope: &mut UiScope<'_>, [r, g, b, a]: &mut [f32; 4]) {
    scope.prop_color_rgba("Tint:", (r, g, b, a));
}

fn draw_sliced_borders(scope: &mut UiScope<'_>, mode: &mut SpriteDrawMode) {
    match mode {
        SpriteDrawMode::Sliced { borders } => {
            scope.prop_f32("Border Left:", &mut borders[0], 0.0..=100.0, 0.02);
            scope.prop_f32("Border Bottom:", &mut borders[1], 0.0..=100.0, 0.02);
            scope.prop_f32("Border Right:", &mut borders[2], 0.0..=100.0, 0.02);
            scope.prop_f32("Border Top:", &mut borders[3], 0.0..=100.0, 0.02);
        }
        SpriteDrawMode::Simple | SpriteDrawMode::Tiled => {}
    }
}

fn draw_uv_and_sorting(scope: &mut UiScope<'_>, sprite: &mut SpriteRenderer) {
    scope.divider_themed();
    scope.prop_bool("Flip X:", &mut sprite.flip_x);
    scope.prop_bool("Flip Y:", &mut sprite.flip_y);
    scope.prop_i32(
        "Sorting Layer:",
        &mut sprite.sorting_layer,
        -10_000..=10_000,
    );
    scope.prop_i32(
        "Order in Layer:",
        &mut sprite.order_in_layer,
        -10_000..=10_000,
    );
    scope.prop_vec2("Pivot:", &mut sprite.pivot, ["X", "Y"], 0.05);
    scope.prop_f32("UV Min U:", &mut sprite.uv_rect[0], 0.0..=1.0, 0.01);
    scope.prop_f32("UV Min V:", &mut sprite.uv_rect[1], 0.0..=1.0, 0.01);
    scope.prop_f32("UV Max U:", &mut sprite.uv_rect[2], 0.0..=1.0, 0.01);
    scope.prop_f32("UV Max V:", &mut sprite.uv_rect[3], 0.0..=1.0, 0.01);
}

fn draw_sprite_renderer_body(card: &mut UiScope<'_>, sprite: &mut SpriteRenderer) {
    card.card_header_desc(
        UiScope::comp_card_desc(
            "SpriteRenderer",
            "Sprite Renderer",
            "🖼",
            Color::rgba(0.35, 0.78, 0.98, 1.0),
        )
        .atlas_icon(ICON_SPARKLE),
    );
    card.prop_bool("Enabled:", &mut sprite.enabled);
    draw_tint_row(card, &mut sprite.tint);
    card.prop_vec2("Size:", &mut sprite.size, ["W", "H"], 0.05);
    card.prop_combobox_mapped(
        "Draw Mode:",
        draw_mode_to_index(&sprite.draw_mode),
        &DRAW_MODE_LABELS,
        &mut sprite.draw_mode,
        index_to_draw_mode,
    );
    draw_sliced_borders(card, &mut sprite.draw_mode);
    draw_uv_and_sorting(card, sprite);
}

/// Renders the declarative [`SpriteRenderer`] component inspector card when present on `entity`.
///
/// Emits deferred undo/redo mutation actions through `action_bus` without intermediate `let`
/// bindings.
pub fn draw_sprite_renderer_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_with::<SpriteRenderer>(
        scope,
        world,
        entity,
        "SpriteRenderer",
        action_bus,
        |s, sprite| {
            s.card_panel("SpriteRendererCard", |card| {
                draw_sprite_renderer_body(card, sprite);
            });
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ecs::World;
    use irisui::core::UiTree;

    fn collect_node_texts(tree: &UiTree) -> Vec<String> {
        tree.iter().filter_map(|(_, n)| n.text.clone()).collect()
    }

    #[test]
    fn test_sprite_renderer_card_renders_conditional_sliced_borders_and_skips_absent_entity() {
        let mut world = World::new();
        let empty = world.spawn(());
        let sliced_ent = world.spawn((SpriteRenderer {
            enabled: false,
            size: [3.0, 2.0],
            draw_mode: SpriteDrawMode::sliced(0.2, 0.2, 0.2, 0.2),
            ..Default::default()
        },));
        let tiled_ent = world.spawn((SpriteRenderer {
            draw_mode: SpriteDrawMode::Tiled,
            ..Default::default()
        },));

        let mut bus = ActionBus::<EngineUiAction>::new();

        // Negative case: entity without SpriteRenderer produces zero card nodes.
        let mut empty_tree = UiTree::new();
        let empty_root = empty_tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut empty_tree, empty_root);
            draw_sprite_renderer_card(&mut scope, &world, empty, &mut bus);
        }
        assert!(collect_node_texts(&empty_tree).is_empty());

        // Sliced entity displays 9-slice border fields.
        let mut sliced_tree = UiTree::new();
        let sliced_root = sliced_tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut sliced_tree, sliced_root);
            draw_sprite_renderer_card(&mut scope, &world, sliced_ent, &mut bus);
        }
        let sliced_texts = collect_node_texts(&sliced_tree);
        assert!(sliced_texts.iter().any(|t| t == "Sprite Renderer"));
        assert!(sliced_texts.iter().any(|t| t == "Border Left:"));
        assert!(sliced_texts.iter().any(|t| t == "Border Top:"));

        // Tiled entity omits 9-slice border fields while keeping Size and Draw Mode.
        let mut tiled_tree = UiTree::new();
        let tiled_root = tiled_tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tiled_tree, tiled_root);
            draw_sprite_renderer_card(&mut scope, &world, tiled_ent, &mut bus);
        }
        let tiled_texts = collect_node_texts(&tiled_tree);
        assert!(tiled_texts.iter().any(|t| t == "Size:"));
        assert!(tiled_texts.iter().any(|t| t == "Draw Mode:"));
        assert!(!tiled_texts.iter().any(|t| t == "Border Left:"));
        assert!(bus.is_empty());
    }
}
