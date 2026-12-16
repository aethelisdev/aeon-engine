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
use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::SectionDesc;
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

fn draw_sliced_borders(scope: &mut UiScope<'_>, mode: &mut SpriteDrawMode) {
    match mode {
        SpriteDrawMode::Sliced { borders } => {
            fields::prop_f32(scope, "Border Left", &mut borders[0], 0.0..=100.0, 0.02);
            fields::prop_f32(scope, "Border Bottom", &mut borders[1], 0.0..=100.0, 0.02);
            fields::prop_f32(scope, "Border Right", &mut borders[2], 0.0..=100.0, 0.02);
            fields::prop_f32(scope, "Border Top", &mut borders[3], 0.0..=100.0, 0.02);
        }
        SpriteDrawMode::Simple | SpriteDrawMode::Tiled => {}
    }
}

fn draw_uv_bounds(scope: &mut UiScope<'_>, uv: &mut [f32; 4]) {
    fields::prop_f32(scope, "UV Min U", &mut uv[0], 0.0..=1.0, 0.01);
    fields::prop_f32(scope, "UV Min V", &mut uv[1], 0.0..=1.0, 0.01);
    fields::prop_f32(scope, "UV Max U", &mut uv[2], 0.0..=1.0, 0.01);
    fields::prop_f32(scope, "UV Max V", &mut uv[3], 0.0..=1.0, 0.01);
}

fn draw_sprite_renderer_body(card: &mut UiScope<'_>, sprite: &mut SpriteRenderer) {
    fields::prop_bool(card, "Enabled", &mut sprite.enabled);
    fields::prop_color_rgba(card, "Tint", &mut sprite.tint);
    fields::prop_bool_pair(
        card,
        "Flip",
        "X",
        &mut sprite.flip_x,
        "Y",
        &mut sprite.flip_y,
    );
    fields::prop_vec2(card, "Size", &mut sprite.size, ["W", "H"], 0.05);
    fields::prop_combobox(
        card,
        "Draw Mode",
        draw_mode_to_index(&sprite.draw_mode),
        &DRAW_MODE_LABELS,
        &mut sprite.draw_mode,
        index_to_draw_mode,
    );
    draw_sliced_borders(card, &mut sprite.draw_mode);
    fields::prop_i32(
        card,
        "Sorting Layer",
        &mut sprite.sorting_layer,
        -10_000..=10_000,
    );
    fields::prop_i32(
        card,
        "Order in Layer",
        &mut sprite.order_in_layer,
        -10_000..=10_000,
    );
    fields::sub_foldout(
        card,
        "sprite_extra",
        "Additional Settings",
        false,
        |extra| {
            fields::prop_vec2(extra, "Pivot", &mut sprite.pivot, ["X", "Y"], 0.05);
            draw_uv_bounds(extra, &mut sprite.uv_rect);
        },
    );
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
    edit_component_section::<SpriteRenderer>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "SpriteRendererCard",
            "SpriteRenderer",
            "Sprite Renderer",
            "🖼",
            Color::rgba(0.35, 0.78, 0.98, 1.0),
        )
        .atlas_icon(ICON_SPARKLE),
        action_bus,
        draw_sprite_renderer_body,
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
        assert!(sliced_texts.iter().any(|t| t == "Border Left"));
        assert!(sliced_texts.iter().any(|t| t == "Border Top"));

        // Tiled entity omits 9-slice border fields while keeping Size and Draw Mode.
        let mut tiled_tree = UiTree::new();
        let tiled_root = tiled_tree.create_root().expect("root");
        {
            let mut scope = UiScope::new(&mut tiled_tree, tiled_root);
            draw_sprite_renderer_card(&mut scope, &world, tiled_ent, &mut bus);
        }
        let tiled_texts = collect_node_texts(&tiled_tree);
        assert!(tiled_texts.iter().any(|t| t == "Size"));
        assert!(tiled_texts.iter().any(|t| t == "Draw Mode"));
        assert!(!tiled_texts.iter().any(|t| t == "Border Left"));
        assert!(bus.is_empty());
    }
}
