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
    assert!(texts.iter().any(|t| t == "P0"));
    assert!(texts.iter().any(|t| t == "P1"));
    assert!(bus.is_empty());
}

#[test]
fn test_line_renderer_preserves_single_probe_slots_and_stop_hdr_alpha_fields() {
    use super::mapping;
    use ae_plugin_api::{AssetHandle, EntityGuid, LineReflectionProbeMode};

    let guid = EntityGuid(0xDEAD_BEEF_1234_5678);
    assert_eq!(
        mapping::probe_to_idx(&LineReflectionProbeMode::Single(guid)),
        2
    );
    assert_eq!(
        mapping::idx_to_probe_preserving(2, LineReflectionProbeMode::Single(guid)),
        LineReflectionProbeMode::Single(guid)
    );

    let mut world = World::new();
    let ent = world.spawn((
        guid,
        ae_plugin_api::Name("Probe".to_owned()),
        LineRenderer {
            texture: Some(AssetHandle::default()),
            custom_shader: Some(AssetHandle::default()),
            material_source: Some(guid),
            reflection_probe_mode: LineReflectionProbeMode::Single(guid),
            ..Default::default()
        },
    ));
    let mut bus = ActionBus::<EngineUiAction>::new();
    let mut state = LineRendererEditorState::default();
    state.gradient_state.selected_stop = Some(0);

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let foldout_salt = 0x464F_4C44_4F55_5400_u64;
    tree.event_state.frame_clicked_tag = Some(UiScope::action_tag("line_tex_sort") ^ foldout_salt);
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_line_renderer_card_with_state(&mut scope, &world, ent, &mut state, &mut bus);
    }
    tree.event_state.frame_clicked_tag =
        Some(UiScope::action_tag("line_depth_mask") ^ foldout_salt);
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_line_renderer_card_with_state(&mut scope, &world, ent, &mut state, &mut bus);
    }
    let texts = collect_node_texts(&tree);
    assert!(texts.iter().any(|t| t == "Stop Color"));
    assert!(texts.iter().any(|t| t == "Stop HDR"));
    assert!(texts.iter().any(|t| t == "Stop Alpha"));
    assert!(texts.iter().any(|t| t == "Texture"));
    assert!(texts.iter().any(|t| t == "Shader"));
    assert!(texts.iter().any(|t| t == "Mat Source"));
    assert!(texts.iter().any(|t| t == "Probe Entity"));
    assert!(
        texts
            .iter()
            .any(|t| t.contains(&format!("Asset #{}", AssetHandle::default().as_ffi_u32())))
    );
    assert!(texts.iter().any(|t| t.contains("12345678")));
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
    let foldout_salt = 0x464F_4C44_4F55_5400_u64;
    tree.event_state.frame_clicked_tag = Some(UiScope::action_tag("line_tex_sort") ^ foldout_salt);
    {
        let mut scope = UiScope::new(&mut tree, root);
        draw_line_renderer_card_with_state(&mut scope, &world, ent, &mut state, &mut bus);
    }
    tree.event_state.frame_clicked_tag =
        Some(UiScope::action_tag("line_depth_mask") ^ foldout_salt);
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

#[test]
fn test_line_renderer_advanced_cross_section_twist_attrs_uv1_and_adaptive_controls() {
    use ae_plugin_api::{AssetHandle, LineCrossSection, LinePointAttributes};

    let mut world = World::new();
    let ent = world.spawn((LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]],
        cross_section: LineCrossSection::CustomProfile(vec![[-0.5, 0.0], [0.5, 0.0]]),
        point_attributes: vec![
            LinePointAttributes {
                width_scale: 1.5,
                twist_rad: 0.25,
                ..Default::default()
            },
            LinePointAttributes::default(),
        ],
        subdivision: LineSubdivision::Adaptive {
            max_angle_deg: 8.0,
            max_screen_error_px: 1.5,
            max_depth: 4,
        },
        uv1: ae_plugin_api::LineUvChannel {
            texture: Some(AssetHandle::default()),
            texture_mode: LineTextureMode::Tile {
                units_per_repeat: 2.0,
            },
            ..Default::default()
        },
        ..Default::default()
    },));
    let mut bus = ActionBus::<EngineUiAction>::new();
    let mut state = LineRendererEditorState::default();

    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let foldout_salt = 0x464F_4C44_4F55_5400_u64;
    for key in ["line_twist_attrs", "line_uv1_channel", "line_joins"] {
        tree.event_state.frame_clicked_tag = Some(UiScope::action_tag(key) ^ foldout_salt);
        let mut scope = UiScope::new(&mut tree, root);
        draw_line_renderer_card_with_state(&mut scope, &world, ent, &mut state, &mut bus);
    }
    let texts = collect_node_texts(&tree);
    assert!(texts.iter().any(|t| t == "Cross Sec"));
    assert!(texts.iter().any(|t| t == "Verts: 2"));
    assert!(texts.iter().any(|t| t == "V0"));
    assert!(texts.iter().any(|t| t == "Twist & Point Attrs"));
    assert!(texts.iter().any(|t| t == "W0"));
    assert!(texts.iter().any(|t| t == "Tw0"));
    assert!(texts.iter().any(|t| t == "C0 Color"));
    assert!(texts.iter().any(|t| t == "C0 HDR"));
    assert!(texts.iter().any(|t| t == "C0 Alpha"));
    assert!(texts.iter().any(|t| t == "UV1 Channel"));
    assert!(texts.iter().any(|t| t == "UV1 Texture"));
    assert!(texts.iter().any(|t| t == "UV1 Tile"));
    assert!(texts.iter().any(|t| t == "Max Angle"));
    assert!(
        tree.iter()
            .filter(|(_, n)| n.name.as_deref() == Some("CurveEditorCanvas"))
            .count()
            >= 2,
        "both width_curve and twist_curve must mount CurveEditor canvases"
    );
}

#[test]
fn test_line_renderer_truncation_notices_for_profile_and_point_attrs() {
    use ae_plugin_api::{LineCrossSection, LinePointAttributes};

    let mut world = World::new();
    let ent = world.spawn((LineRenderer {
        points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        cross_section: LineCrossSection::CustomProfile(vec![[0.0, 0.0]; 18]),
        point_attributes: vec![LinePointAttributes::default(); 18],
        ..Default::default()
    },));
    let mut bus = ActionBus::<EngineUiAction>::new();
    let mut state = LineRendererEditorState::default();
    let mut tree = UiTree::new();
    let root = tree.create_root().expect("root");
    let foldout_salt = 0x464F_4C44_4F55_5400_u64;
    tree.event_state.frame_clicked_tag =
        Some(UiScope::action_tag("line_twist_attrs") ^ foldout_salt);
    let mut scope = UiScope::new(&mut tree, root);
    draw_line_renderer_card_with_state(&mut scope, &world, ent, &mut state, &mut bus);
    let texts = collect_node_texts(&tree);
    assert_eq!(
        texts.iter().filter(|t| t.as_str() == "1-16 / 18").count(),
        2,
        "both CustomProfile and point_attributes must render pagination controls"
    );
}
