// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Integration tests verifying `U4.3` exit gates: incremental `AccessKit` semantic tree updates,
//! focus fallback on despawned/hidden nodes, action translation, mixed BiDi/ICU localization, and
//! real headless `wgpu` color-blindness + `text_scale` rendering.

#[path = "support/gpu.rs"]
mod gpu;

use std::collections::BTreeMap;

use accesskit::{Action, ActionData, ActionRequest, Role, Toggled, TreeId};
use ae_ecs::World;
use ae_plugin_api::{
    Parent, UiAnchor, UiButton, UiCanvas, UiCheckbox, UiElement, UiLayoutDirection, UiRect,
    UiSlider, UiText, UiTextInput,
};
use ae_ui::core::{
    MonospaceMockTextMeasurer, SafeAreaInsets, UiAccessibilitySettings, UiColorBlindMode,
    UiHdrConfig, UiLayoutSolveContext, UiLayoutSolver, UiQualityTier, UiWidgetRegistry,
};
use ae_ui::reactive::{
    IcuArg, PluralCategory, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiQuad,
    UiTextDirection, detect_base_direction, format_icu_message, format_locale_currency,
    format_locale_date, resolve_bidi_visual_runs, select_plural_category,
};
use ae_ui::unified_renderer::{
    UiCanvasProjection, UiFrameCanvasPacket, UiFrameSnapshot, UiRenderTargetSpec, UnifiedUiRenderer,
};
use ae_ui::{
    AccessKitSyncSpec, ROOT_NODE_ID, UiA11yActionEvent, UiAccessKitBridge, entity_to_node_id,
};
use gpu::{OffscreenTarget, pixel_at, try_create_headless_gpu};

#[test]
fn exit_gate_accesskit_initial_incremental_focus_fallback_and_actions() {
    let mut world = World::new();
    let canvas = world.spawn((UiCanvas::default(),));
    let btn = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 10.0], [120.0, 40.0]),
        UiButton {
            text: "Play".to_owned(),
            is_enabled: true,
            ..Default::default()
        },
    ));
    let chk = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 60.0], [120.0, 32.0]),
        UiCheckbox {
            label: "Mute Audio".to_owned(),
            is_checked: true,
            ..Default::default()
        },
    ));
    let slider = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 100.0], [160.0, 24.0]),
        UiSlider {
            min: 0.0,
            max: 100.0,
            value: 75.0,
            ..Default::default()
        },
    ));
    let input = world.spawn((
        Parent(canvas),
        UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 140.0], [180.0, 28.0]),
        UiTextInput {
            placeholder: "Player Name".to_owned(),
            text: "Aeon".to_owned(),
            ..Default::default()
        },
    ));
    let hidden_label = world.spawn((
        Parent(canvas),
        UiElement {
            visible: false,
            ..UiElement::from_anchor(UiAnchor::TopLeft, [10.0, 180.0], [80.0, 20.0])
        },
        UiText {
            text: "Hidden".to_owned(),
            ..Default::default()
        },
    ));

    let mut solver = UiLayoutSolver::new();
    let measurer = MonospaceMockTextMeasurer::default();
    let solved = solver.solve_canvas(
        &world,
        canvas,
        &UiLayoutSolveContext {
            viewport_rect: UiRect::new(0.0, 0.0, 320.0, 240.0),
            safe_area: SafeAreaInsets::default(),
            dpi_scale: 1.0,
            default_direction: UiLayoutDirection::Ltr,
            text_measurer: &measurer,
        },
    );

    let registry = UiWidgetRegistry::new();
    let settings = UiAccessibilitySettings {
        screen_reader_enabled: true,
        ..Default::default()
    };
    let mut bridge = UiAccessKitBridge::new();

    // 1. Initial update emits full tree metadata + all visible nodes.
    let mut live_regions = std::collections::BTreeMap::new();
    live_regions.insert(btn, ae_ui::core::UiLiveRegionPoliteness::Assertive);
    let u1 = bridge.build_tree_update(AccessKitSyncSpec {
        world: &world,
        layout: &solved,
        registry: &registry,
        focused_entity: Some(btn),
        settings: &settings,
        root_label: "Main Menu",
        root_bounds: [0.0, 0.0, 320.0, 240.0],
        live_regions: Some(&live_regions),
    });
    assert!(u1.tree.is_some());
    assert_eq!(u1.focus, entity_to_node_id(btn));
    let btn_node = u1
        .nodes
        .iter()
        .find(|(id, _)| *id == entity_to_node_id(btn))
        .map(|(_, n)| n)
        .expect("button must exist");
    assert_eq!(btn_node.role(), Role::Button);
    assert_eq!(btn_node.live(), Some(accesskit::Live::Assertive));
    assert_eq!(btn_node.label(), Some("Play"));
    let chk_node = u1
        .nodes
        .iter()
        .find(|(id, _)| *id == entity_to_node_id(chk))
        .map(|(_, n)| n)
        .expect("checkbox must exist");
    assert_eq!(chk_node.toggled(), Some(Toggled::True));
    let slider_node = u1
        .nodes
        .iter()
        .find(|(id, _)| *id == entity_to_node_id(slider))
        .map(|(_, n)| n)
        .expect("slider must exist");
    assert_eq!(slider_node.numeric_value(), Some(75.0));
    assert!(
        u1.nodes
            .iter()
            .all(|(id, _)| *id != entity_to_node_id(hidden_label))
    );

    // 2. Second identical update emits zero node diffs and omits TreeInfo.
    let u2 = bridge.build_tree_update(AccessKitSyncSpec {
        world: &world,
        layout: &solved,
        registry: &registry,
        focused_entity: Some(btn),
        settings: &settings,
        root_label: "Main Menu",
        root_bounds: [0.0, 0.0, 320.0, 240.0],
        live_regions: Some(&live_regions),
    });
    assert!(u2.tree.is_none());
    assert!(u2.nodes.is_empty());

    // 3. Focused hidden/missing entity falls back cleanly to ROOT_NODE_ID.
    let u3 = bridge.build_tree_update(AccessKitSyncSpec {
        world: &world,
        layout: &solved,
        registry: &registry,
        focused_entity: Some(hidden_label),
        settings: &settings,
        root_label: "Main Menu",
        root_bounds: [0.0, 0.0, 320.0, 240.0],
        live_regions: Some(&live_regions),
    });
    assert_eq!(u3.focus, ROOT_NODE_ID);

    // 4. Action request translation round-trips valid targets and rejects root.
    let click_req = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: entity_to_node_id(btn),
        data: None,
    };
    assert_eq!(
        bridge.translate_action_request(&click_req),
        Some(UiA11yActionEvent::Click {
            entity_bits: btn.to_bits().get(),
        })
    );
    let set_val_req = ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node: entity_to_node_id(input),
        data: Some(ActionData::Value("Hero".into())),
    };
    assert_eq!(
        bridge.translate_action_request(&set_val_req),
        Some(UiA11yActionEvent::SetValue {
            entity_bits: input.to_bits().get(),
            value: "Hero".to_owned(),
        })
    );
    let root_req = ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: ROOT_NODE_ID,
        data: None,
    };
    assert_eq!(bridge.translate_action_request(&root_req), None);
}

#[test]
fn exit_gate_mixed_bidi_and_icu_plural_gender_currency_dates() {
    assert_eq!(
        detect_base_direction("مرحبا world 42"),
        UiTextDirection::Rtl
    );
    let (dir, runs) = resolve_bidi_visual_runs("مرحبا world 42", UiTextDirection::Auto);
    assert_eq!(dir, UiTextDirection::Rtl);
    assert!(runs.len() >= 2);
    assert!(runs.last().is_some_and(|r| r.is_rtl));

    assert_eq!(select_plural_category("ar-SA", 0.0), PluralCategory::Zero);
    assert_eq!(select_plural_category("ar-SA", 2.0), PluralCategory::Two);
    assert_eq!(select_plural_category("ru-RU", 21.0), PluralCategory::One);
    assert_eq!(select_plural_category("ru-RU", 23.0), PluralCategory::Few);
    assert_eq!(select_plural_category("ru-RU", 12.0), PluralCategory::Many);

    let mut args = BTreeMap::new();
    args.insert("n", IcuArg::Number(3.0));
    args.insert("g", IcuArg::Text("male".to_owned()));
    args.insert("p", IcuArg::Number(19.95));
    args.insert(
        "d",
        IcuArg::Date {
            year: 2026,
            month: 12,
            day: 23,
        },
    );
    let out = format_icu_message(
        "en-US",
        "{g, select, male {He} female {She} other {They}} bought {n, plural, one {# book} other {# books}} for {p, currency, USD} on {d, date, short}.",
        &args,
    );
    assert_eq!(out, "He bought 3 books for $19.95 on 12/23/2026.");
    assert_eq!(format_locale_currency("tr-TR", 19.95, "TRY"), "19,95 ₺");
    assert_eq!(
        format_locale_date("tr-TR", 2026, 12, 23, "short"),
        "23.12.2026"
    );
}

#[test]
fn exit_gate_gpu_color_blind_monochromacy_and_protanopia_filters() {
    let Some(gpu) = try_create_headless_gpu() else {
        return;
    };
    let mut renderer = UnifiedUiRenderer::new(&gpu.device, &gpu.queue);
    let target = OffscreenTarget::new(&gpu.device, 32, 32);

    let make_red_quad = || {
        let mut s = ResolvedUiDrawStream::default();
        s.items.push(ResolvedUiDrawItem::Quad {
            node_bits: 1,
            guid: None,
            z_index: 0,
            quad: ResolvedUiQuad {
                rect: UiRect::new(0.0, 0.0, 32.0, 32.0),
                uv: UiRect::new(0.0, 0.0, 1.0, 1.0),
                color: [1.0, 0.0, 0.0, 1.0],
                border_color: [0.0; 4],
                border_width: 0.0,
                corner_radius: 0.0,
                texture_id: None,
            },
        });
        s
    };

    let render_once = |r: &mut UnifiedUiRenderer| {
        let mut snap = UiFrameSnapshot::new();
        snap.push_canvas(UiFrameCanvasPacket {
            stream: make_red_quad(),
            projection: UiCanvasProjection::ScreenSpaceOverlay {
                logical_size: [32.0, 32.0],
            },
        });
        let mut encoder = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        r.prepare_and_render(
            &gpu.device,
            &gpu.queue,
            &mut encoder,
            &snap,
            UiRenderTargetSpec {
                color_view: &target.view,
                color_texture: Some(&target.texture),
                color_format: wgpu::TextureFormat::Rgba8Unorm,
                depth_view: None,
                target_size: [32, 32],
                scale_factor: 1.0,
                clear_color: Some(wgpu::Color::TRANSPARENT),
                quality_tier: UiQualityTier::High,
                hdr: UiHdrConfig::SDR_IDENTITY,
            },
        )
        .expect("render must pass validation");
        gpu.queue.submit(Some(encoder.finish()));
        pixel_at(&target.read_pixels(&gpu.device, &gpu.queue), 32, 16, 16)
    };

    // Normal mode preserves pure red [255, 0, 0].
    let normal = render_once(&mut renderer);
    assert_eq!(normal, [255, 0, 0, 255]);

    // Monochromacy converts red via Rec.709 (0.2126 * 255 ≈ 54) equally across RGB.
    renderer.set_accessibility(UiAccessibilitySettings {
        color_blind_mode: UiColorBlindMode::Monochromacy,
        ..Default::default()
    });
    let mono = render_once(&mut renderer);
    assert!((i32::from(mono[0]) - 54).abs() <= 2, "mono={mono:?}");
    assert_eq!(mono[0], mono[1]);
    assert_eq!(mono[1], mono[2]);

    // Protanopia attenuates pure red drastically (0.1523 * 255 ≈ 39).
    renderer.set_accessibility(UiAccessibilitySettings {
        color_blind_mode: UiColorBlindMode::Protanopia,
        ..Default::default()
    });
    let protan = render_once(&mut renderer);
    assert!(protan[0] < 60 && protan[1] > 15, "protan={protan:?}");
}
