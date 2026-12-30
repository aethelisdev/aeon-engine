// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests verifying the declarative `LineRenderer` Inspector card, conditional parameter
//! sections, icon assignment, embedded curve/gradient widgets, and bake action intents.

use ae_ecs::World;
use ae_plugin_api::{
    LineAlignment, LineCapStyle, LineCornerStyle, LineRenderMode, LineRenderer, LineSubdivision,
    LineTextureMode,
};
use irisui::core::UiTree;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

use super::card::draw_line_renderer_card_with_state;
use crate::ui::iris_bridge::icons::ICON_LINE_RENDERER;
use crate::ui::iris_bridge::inspector::add_menu::catalog::{
    BUILTIN_COMPONENTS, menu_icon_for_component,
};
use crate::ui::line_renderer_types::{LineRendererEditorState, LineUiAction};
use crate::ui::types::EngineUiAction;
use irisui::widgets::cascading_menu::CascadingMenuIcon;

fn collect_node_texts(tree: &UiTree) -> Vec<String> {
    tree.iter().filter_map(|(_, n)| n.text.clone()).collect()
}

#[test]
fn test_line_renderer_registered_in_builtin_catalog_with_svg_icon() {
    assert!(
        BUILTIN_COMPONENTS
            .iter()
            .any(|s| s.component_name == "LineRenderer" && s.is_visible_in_mode(true))
    );
    assert!(
        BUILTIN_COMPONENTS
            .iter()
            .any(|s| s.component_name == "LineRenderer" && s.is_visible_in_mode(false))
    );
    assert!(matches!(
        menu_icon_for_component("LineRenderer"),
        CascadingMenuIcon::Texture(uv) if uv == ICON_LINE_RENDERER
    ));
}

#[test]
fn test_line_renderer_card_skips_absent_and_renders_editors_and_conditional_fields() {
    let mut world = World::new();
    let empty = world.spawn(());
    let line_ent = world.spawn((LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [1.0, 0.5, 0.0]],
        alignment: LineAlignment::ParallelTransport {
            initial_normal: [0.0, 1.0, 0.0],
        },
        render_mode: LineRenderMode::Cutout { alpha_cutoff: 0.4 },
        corner_style: LineCornerStyle::Round { segments: 4 },
        cap_style: LineCapStyle::Round { segments: 4 },
        subdivision: LineSubdivision::CatmullRom {
            subdivisions_per_segment: 6,
            alpha: 0.5,
        },
        texture_mode: LineTextureMode::Tile {
            units_per_repeat: 2.0,
        },
        ..Default::default()
    },));

    let mut bus = ActionBus::<EngineUiAction>::new();
    let mut state = LineRendererEditorState::default();

    // Negative case: entity without LineRenderer emits zero nodes.
    let mut empty_tree = UiTree::new();
    let empty_root = empty_tree.create_root().expect("root");
    {
        let mut scope = UiScope::new(&mut empty_tree, empty_root);
        draw_line_renderer_card_with_state(&mut scope, &world, empty, &mut state, &mut bus);
    }
    assert!(collect_node_texts(&empty_tree).is_empty());

    // Positive case: renders card title, SVG icon, CurveEditor, GradientEditor, and Bake actions.
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_line_renderer_card_with_state(&mut scope, &world, line_ent, &mut state, &mut bus);
    }
    let texts = collect_node_texts(&tree);
    assert!(texts.iter().any(|t| t == "Line Renderer"));
    assert!(texts.iter().any(|t| t == "Width Curve"));
    assert!(texts.iter().any(|t| t == "Color Gradient"));
    assert!(texts.iter().any(|t| t == "Init Normal"));
    assert!(texts.iter().any(|t| t == "2 pts"));
    assert!(texts.iter().any(|t| t == "Bake to Model"));
    assert!(texts.iter().any(|t| t == "Bake Collider2D"));
    assert!(
        tree.iter()
            .any(|(_, n)| n.name.as_deref() == Some("CurveEditorCanvas"))
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.name.as_deref() == Some("GradientEditor"))
    );
    assert!(
        tree.iter()
            .any(|(_, n)| n.texture_uv == Some(ICON_LINE_RENDERER))
    );
    assert!(bus.is_empty());
}

#[test]
fn test_line_renderer_bake_button_emits_line_ui_action() {
    let mut world = World::new();
    let ent = world.spawn((LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        ..Default::default()
    },));
    let mut bus = ActionBus::<EngineUiAction>::new();
    let mut state = LineRendererEditorState::default();

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_line_renderer_card_with_state(&mut scope, &world, ent, &mut state, &mut bus);
    }
    let model_tag = tree
        .iter()
        .find(|(_, n)| n.text.as_deref() == Some("Bake to Model"))
        .and_then(|(_, n)| {
            if n.tag != 0 {
                Some(n.tag)
            } else {
                n.parent.and_then(|pid| tree.get(pid)).map(|p| p.tag)
            }
        })
        .expect("Bake to Model button tag");

    tree.event_state.frame_clicked_tag = Some(model_tag);
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_line_renderer_card_with_state(&mut scope, &world, ent, &mut state, &mut bus);
    }
    let emitted: Vec<_> = bus.drain().collect();
    assert!(matches!(
        emitted.as_slice(),
        [EngineUiAction::Line(LineUiAction::BakeToModel(e))] if *e == ent
    ));
}
