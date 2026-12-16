// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Comprehensive headless tests for Flexbox, Grid, WrapBox, Overlay, RTL mirroring,
//! `ignore_layout` / `RectTransform` boundaries, intrinsic `UiTextMeasurer` wrapping,
//! `UiSafeArea`, `pixel_perfect` snapping, and negative/NaN boundary protection.

use super::*;
use crate::traits::MonospaceMockTextMeasurer;
use ae_ecs::World;
use ae_plugin_api::{
    Parent, UiAnchor, UiAspectMode, UiAspectRatio, UiCanvas, UiCanvasGroup, UiElement,
    UiLayoutDirection, UiLayoutGroup, UiLayoutType, UiPadding, UiRect, UiRenderTransform,
    UiSafeArea, UiSizeConstraint, UiText,
};

fn default_ctx(measurer: &MonospaceMockTextMeasurer) -> UiLayoutSolveContext<'_> {
    UiLayoutSolveContext {
        viewport_rect: UiRect::new(0.0, 0.0, 800.0, 600.0),
        safe_area: SafeAreaInsets::default(),
        dpi_scale: 1.0,
        default_direction: UiLayoutDirection::Ltr,
        text_measurer: measurer,
    }
}

#[test]
fn test_flexbox_intrinsic_wrapping_text_and_ignore_layout_boundary() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas {
        pixel_perfect: true,
        direction: UiLayoutDirection::Ltr,
        ..Default::default()
    },));
    // Vertical container (220px wide, 0 padding, 4px spacing) pinned at (10, 20)
    let panel = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 20.0], [220.0, 300.0]).with_pivot_zero(),
        UiLayoutGroup {
            layout_type: UiLayoutType::Vertical,
            spacing: 4.0,
            padding: [0.0; 4],
        },
    ));

    // Note: test local helper to adjust pivot cleanly
    let _ = world.mutate::<UiElement, _>(panel, |e| e.pivot = [0.0, 0.0]);

    // Text 1: 30 chars, font_size 10 -> char_w = 6px. Inside 220px width: cap = 36 cols -> 1 line (12px tall)
    // Text 2: 80 chars -> inside 220px width: cap = 36 cols -> ceil(80/36) = 3 lines (36px tall)
    let text_short = world.spawn((
        Parent(panel),
        UiElement::from_anchor(UiAnchor::TopLeft, [999.0, 999.0], [220.0, 0.0]), // anchor_min/max ignored!
        UiText::new("Short single line header", 10.0),
    ));
    let text_wrapped = world.spawn((
        Parent(panel),
        UiElement::from_anchor(UiAnchor::BottomRight, [500.0, 500.0], [220.0, 0.0]),
        UiText::new(
            "This is a significantly longer paragraph that wraps across three lines inside 220px",
            10.0,
        ),
    ));

    // Badge inside LayoutGroup opts out via ignore_layout = true -> anchored to TopRight of panel!
    let mut badge_elem = UiElement::from_anchor(UiAnchor::TopRight, [-8.0, 8.0], [24.0, 24.0]);
    badge_elem.ignore_layout = true;
    badge_elem.pivot = [1.0, 0.0];
    let badge = world.spawn((Parent(panel), badge_elem));

    let measurer = MonospaceMockTextMeasurer::default();
    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(&world, canvas, &default_ctx(&measurer));

    let s1 = solved.get(text_short).expect("short text solved");
    let s2 = solved.get(text_wrapped).expect("wrapped text solved");
    let b = solved.get(badge).expect("free badge solved");

    assert!(s1.participated_in_flow);
    assert!(s2.participated_in_flow);
    assert!(!b.participated_in_flow);

    // s1 should ignore its bogus anchored_position (999, 999) and sit at panel top-left (10, 20) with height 12
    assert_eq!(s1.rect.min_x, 10.0);
    assert_eq!(s1.rect.min_y, 20.0);
    assert_eq!(s1.rect.height(), 12.0);

    // s2 sits at 20 + 12 + 4 = 36 with wrapped 3-line height = 36
    assert_eq!(s2.rect.min_y, 36.0);
    assert_eq!(s2.rect.height(), 36.0);

    // Free badge anchors strictly to panel right edge (10 + 220 - 8 = 222 max_x, min_x = 198, min_y = 28)
    assert_eq!(b.rect, UiRect::new(198.0, 28.0, 222.0, 52.0));
}

#[test]
fn test_grid_wrapbox_overlay_and_rtl_mirroring() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas {
        direction: UiLayoutDirection::Rtl,
        pixel_perfect: false,
        ..Default::default()
    },));

    // 1) WrapBox under RTL: row items start from the RIGHT edge and advance leftward!
    let mut wrap_elem = UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [220.0, 100.0]);
    wrap_elem.pivot = [0.0, 0.0];
    let wrap_box = world.spawn((
        Parent(canvas),
        wrap_elem,
        UiLayoutFlow {
            kind: UiLayoutFlowKind::WrapBox,
            spacing: 10.0,
            cross_spacing: 5.0,
            padding: UiPadding::uniform(0.0),
            ..Default::default()
        },
    ));
    let w1 = world.spawn((
        Parent(wrap_box),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 20.0]),
    ));
    let w2 = world.spawn((
        Parent(wrap_box),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 20.0]),
    ));
    let w3 = world.spawn((
        Parent(wrap_box),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 20.0]),
    ));

    // 2) Grid container: 2 equal columns spanning 200px total -> 95px per column with 10px gap
    let mut grid_elem = UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [200.0, 100.0]);
    grid_elem.pivot = [0.0, 0.0];
    let grid = world.spawn((
        Parent(canvas),
        grid_elem,
        UiLayoutFlow {
            kind: UiLayoutFlowKind::Grid { columns: 2 },
            spacing: 10.0,
            cross_spacing: 0.0,
            padding: UiPadding::uniform(0.0),
            ..Default::default()
        },
    ));
    let g1 = world.spawn((
        Parent(grid),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [0.0, 30.0]),
    ));
    let g2 = world.spawn((
        Parent(grid),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [0.0, 30.0]),
    ));

    // 3) Free RectTransform child pinned TopLeft in LTR -> mirrors to TopRight under RTL!
    let mut pin_elem = UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 5.0], [40.0, 20.0]);
    pin_elem.pivot = [0.0, 0.0];
    let free_rtl = world.spawn((Parent(canvas), pin_elem));

    let measurer = MonospaceMockTextMeasurer::default();
    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(&world, canvas, &default_ctx(&measurer));

    let sw1 = solved.get(w1).expect("w1");
    let sw2 = solved.get(w2).expect("w2");
    let sw3 = solved.get(w3).expect("w3");
    // In RTL RowReverse WrapBox inside [800 - 220 = 580 .. 800], w1 is rightmost, w2 is left of w1, w3 wraps to row 2
    assert!(sw1.rect.min_x > sw2.rect.min_x);
    assert!(sw3.rect.min_y > sw1.rect.min_y);

    let sg1 = solved.get(g1).expect("g1");
    let sg2 = solved.get(g2).expect("g2");
    assert!((sg1.rect.width() - 95.0).abs() < 1e-2);
    assert!((sg2.rect.width() - 95.0).abs() < 1e-2);

    let sfree = solved.get(free_rtl).expect("free rtl");
    assert!((sfree.rect.max_x - 790.0).abs() < 1e-2);
    assert!((sfree.rect.min_x - 750.0).abs() < 1e-2);
}

#[test]
fn test_safe_area_pixel_perfect_snapping_vs_subpixel_render_transform() {
    let mut world = World::new();
    let canvas = world.spawn((
        UiCanvas {
            pixel_perfect: true,
            ..Default::default()
        },
        UiSafeArea {
            apply_left: true,
            apply_top: true,
            apply_right: true,
            apply_bottom: true,
            extra_insets: UiPadding::uniform(0.0),
        },
    ));

    let mut card_elem = UiElement::from_anchor(UiAnchor::TopLeft, [10.4, 20.7], [99.6, 50.3]);
    card_elem.pivot = [0.0, 0.0];
    let card = world.spawn((
        Parent(canvas),
        card_elem,
        UiRenderTransform {
            translation: [0.35, -0.65],
            scale: [1.0, 1.0],
            rotation_deg: 0.0,
            shear: [0.0, 0.0],
            pivot: [0.5, 0.5],
        },
        UiCanvasGroup {
            alpha: 0.5,
            isolated_layer: true,
            ..Default::default()
        },
        UiAspectRatio {
            ratio: 2.0,
            mode: UiAspectMode::WidthControlsHeight,
        },
    ));

    let measurer = MonospaceMockTextMeasurer::default();
    let ctx = UiLayoutSolveContext {
        viewport_rect: UiRect::new(0.0, 0.0, 800.0, 600.0),
        safe_area: SafeAreaInsets {
            left: 20.0,
            top: 44.0,
            right: 20.0,
            bottom: 34.0,
        },
        dpi_scale: 1.0,
        default_direction: UiLayoutDirection::Ltr,
        text_measurer: &measurer,
    };

    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(&world, canvas, &ctx);

    let root = solved.get(canvas).expect("canvas root");
    assert_eq!(root.rect, UiRect::new(20.0, 44.0, 780.0, 566.0));

    let node = solved.get(card).expect("card");
    // Static layout box snapped to integers (20 + 10.4 -> 30, 44 + 20.7 -> 65, width 100 -> height 50)
    assert_eq!(node.rect.min_x.fract(), 0.0);
    assert_eq!(node.rect.min_y.fract(), 0.0);
    assert_eq!(node.rect.width().fract(), 0.0);
    assert_eq!(node.rect.height().fract(), 0.0);
    // RenderTransform keeps exact sub-pixel translation!
    assert_eq!(node.render_transform.translation, [0.35, -0.65]);
    assert!((node.resolved_alpha - 0.5).abs() < 1e-6);

    // Negative boundary: 0x0 viewport safely returns empty layout without panic
    let zero_ctx = UiLayoutSolveContext {
        viewport_rect: UiRect::new(0.0, 0.0, 0.0, 0.0),
        safe_area: SafeAreaInsets::default(),
        dpi_scale: f32::NAN,
        default_direction: UiLayoutDirection::Ltr,
        text_measurer: &measurer,
    };
    assert!(solver.solve_canvas(&world, canvas, &zero_ctx).is_empty());

    // Size constraint & Overlay check in headless solver
    let mut overlay_elem = UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [100.0, 100.0]);
    overlay_elem.pivot = [0.0, 0.0];
    let overlay_parent = world.spawn((
        Parent(canvas),
        overlay_elem,
        UiLayoutFlow {
            kind: UiLayoutFlowKind::Overlay,
            ..Default::default()
        },
    ));
    let _overlay_child = world.spawn((
        Parent(overlay_parent),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [40.0, 40.0]),
        UiSizeConstraint {
            min_width: Some(60.0),
            ..Default::default()
        },
    ));
    let overlay_solved = solver.solve_canvas(&world, canvas, &ctx);
    assert!(overlay_solved.len() >= 4);
}

#[test]
fn test_taffy_rich_text_stripping_and_pseudo_localization_drives_intrinsic_height() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let mut col_elem = UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [180.0, 300.0]);
    col_elem.pivot = [0.0, 0.0];
    let col = world.spawn((
        Parent(canvas),
        col_elem,
        UiLayoutGroup {
            layout_type: UiLayoutType::Vertical,
            spacing: 0.0,
            padding: [0.0; 4],
        },
    ));

    // Markup tags ([color], [b]) must NOT inflate wrapped line height; visible text is only 10 chars!
    let rich_short = world.spawn((
        Parent(col),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [120.0, 0.0]),
        UiText::new("[color=#ff00ff][b]Short Text[/b][/color]", 10.0),
    ));

    // Same 10-char visible text with PseudoLocalization 1.5x fits >1.5x or expands width!
    let pseudo_node = world.spawn((
        Parent(col),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [60.0, 0.0]),
        UiText::new("[b]12345678[/b]", 10.0),
        crate::rich_text::UiTextOptions {
            pseudo_localization: true,
            ..Default::default()
        },
    ));

    let measurer = MonospaceMockTextMeasurer::default();
    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(&world, canvas, &default_ctx(&measurer));

    let s_short = solved.get(rich_short).expect("rich short solved");
    let s_pseudo = solved.get(pseudo_node).expect("pseudo solved");
    // Without stripping `[color=...]`, 49 chars at 6px = 294px would wrap into 3 lines (36px).
    // With Rich Text parser connected to taffy's measure callback, "Short Text" is 1 line = 12px!
    assert_eq!(s_short.rect.height(), 12.0);
    // With 1.5x pseudo-localization (~14 chars inside 60px width = 10 cols/line), wraps into 2 lines = 24px!
    assert!(s_pseudo.rect.height() >= 24.0);
}

#[test]
fn test_nested_ignore_layout_flow_container_beside_flow_siblings_does_not_clear_parent_taffy() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let outer = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [400.0, 200.0]).with_pivot_zero(),
        UiLayoutGroup {
            layout_type: UiLayoutType::Vertical,
            spacing: 4.0,
            padding: [0.0; 4],
        },
    ));
    let first_flow = world.spawn((
        Parent(outer),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [300.0, 50.0]).with_pivot_zero(),
    ));
    // Nested flow container opted out of outer flow sits on `first_flow` while `second_flow` follows.
    let nested_free_flow = world.spawn((
        Parent(first_flow),
        UiElement {
            ignore_layout: true,
            ..UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 10.0], [100.0, 40.0])
                .with_pivot_zero()
        },
        UiLayoutGroup {
            layout_type: UiLayoutType::Horizontal,
            spacing: 4.0,
            padding: [0.0; 4],
        },
    ));
    let nested_leaf = world.spawn((
        Parent(nested_free_flow),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [32.0, 20.0]).with_pivot_zero(),
    ));
    let second_flow = world.spawn((
        Parent(outer),
        UiElement::from_anchor(UiAnchor::TopLeft, [0.0, 0.0], [300.0, 40.0]).with_pivot_zero(),
    ));

    let measurer = MonospaceMockTextMeasurer::default();
    let mut solver = UiLayoutSolver::new();
    let solved = solver.solve_canvas(&world, canvas, &default_ctx(&measurer));

    assert!(solved.get(nested_leaf).is_some());
    let second_rect = solved.get(second_flow).expect("second sibling solved").rect;
    assert_eq!(second_rect.min_y, 54.0);
    assert_eq!(second_rect.height(), 40.0);
}

trait ElementTestExt {
    fn with_pivot_zero(self) -> Self;
}

impl ElementTestExt for UiElement {
    fn with_pivot_zero(mut self) -> Self {
        self.pivot = [0.0, 0.0];
        self
    }
}
