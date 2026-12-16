// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic seeded fuzzing suite verifying zero panics and zero `NaN`/non-finite outputs
//! across arbitrary UI hierarchies, RTL layouts, malformed Rich Text, geometry, virtual lists,
//! and world anchors.

use super::driver::{UiLayoutInvariantViolation, UiTestDriver};
use ae_ecs::Entity;
use ae_plugin_api::{
    UiAspectMode, UiAspectRatio, UiCanvas, UiCanvasGroup, UiCanvasScaleMode, UiDirtyFlags,
    UiElement, UiLayoutDirection, UiPadding, UiRect, UiRelayoutBoundary, UiRenderTransform,
    UiSafeArea, UiSizeConstraint, UiText, UiWorldAnchor,
};
use ae_ui_core::dirty::DirtyReason;
use ae_ui_core::geometry::{
    UiQuadGeometry, UiRadialFillDirection, UiRadialOrigin, UiTriangleGeometry,
    generate_nine_slice_quads, generate_preserve_aspect_quad, generate_radial_360_triangles,
    generate_tiled_quads,
};
use ae_ui_core::layout_solver::{
    SafeAreaInsets, UiLayoutAlign, UiLayoutFlow, UiLayoutFlowKind, UiLayoutJustify,
};
use ae_ui_core::rich_text::{
    UiTextOptions, UiTextOverflowMode, apply_pseudo_localization, measure_and_fit_rich_text,
    parse_rich_text,
};
use ae_ui_core::traits::MonospaceMockTextMeasurer;
use ae_ui_core::virtual_list::{
    UiVirtualListController, VirtualListItemSizeMode, VirtualListOrientation, VirtualSlotAssignment,
};
use ae_ui_core::world_anchor::{UiWorldAnchorProjectionInput, project_world_anchor};

/// Deterministic SplitMix64 pseudo-random generator guaranteeing bit-identical fuzz runs across
/// platforms and test invocations without depending on `rand` or system time.
#[derive(Debug, Clone)]
pub struct DeterministicPrng {
    state: u64,
}

impl DeterministicPrng {
    /// Seeds a deterministic generator from `seed` (zero seeds remain distinct via fixed mix).
    #[must_use]
    pub const fn new(seed: u64) -> Self {
        Self { state: seed }
    }

    /// Generates the next uniform `u64` sample.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Generates an integer in `[0, upper_exclusive)` (returns `0` when `upper_exclusive == 0`).
    pub fn next_usize(&mut self, upper_exclusive: usize) -> usize {
        if upper_exclusive == 0 {
            return 0;
        }
        usize::try_from(self.next_u64() % (upper_exclusive as u64)).unwrap_or(0)
    }

    /// Generates a boolean with roughly 50% probability.
    pub fn next_bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }

    /// Generates an adversarial `f32` mixing normal range values, `0.0`, negatives, `NaN`, and `inf`.
    pub fn next_adversarial_f32(&mut self, min: f32, max: f32) -> f32 {
        match self.next_usize(16) {
            0 => f32::NAN,
            1 => f32::INFINITY,
            2 => f32::NEG_INFINITY,
            3 => 0.0,
            4 => -0.0,
            5 => -100.0,
            _ => {
                let unit = ((self.next_u64() >> 40) as f32) / 16_777_215.0;
                min + (max - min) * unit
            }
        }
    }

    /// Generates an `i32` spanning negative, zero, and positive values.
    pub fn next_i32(&mut self, min: i32, max: i32) -> i32 {
        if max <= min {
            return min;
        }
        let span = u64::from(min.abs_diff(max)) + 1;
        let offset = i32::try_from(self.next_u64() % span).unwrap_or(0);
        min.saturating_add(offset)
    }
}

/// Configuration parameters controlling adversarial fuzz scenario counts and complexity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiFuzzConfig {
    /// Master deterministic PRNG seed.
    pub seed: u64,
    /// Number of random UI canvas trees solved by [`run_layout_fuzz_suite`].
    pub tree_cases: usize,
    /// Number of nodes spawned per fuzz canvas tree.
    pub nodes_per_tree: usize,
    /// Number of malformed Rich Text payloads evaluated by [`run_rich_text_fuzz_suite`].
    pub text_cases: usize,
    /// Number of geometry / virtual list / world anchor iterations in [`run_primitives_fuzz_suite`].
    pub primitive_cases: usize,
}

impl Default for UiFuzzConfig {
    fn default() -> Self {
        Self {
            seed: 0xAE04_1500_0000_0001,
            tree_cases: 64,
            nodes_per_tree: 24,
            text_cases: 256,
            primitive_cases: 128,
        }
    }
}

/// Summary counters returned after executing a deterministic fuzz suite cleanly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiFuzzReport {
    /// Total fuzz scenarios executed without panic or `NaN`.
    pub cases_executed: usize,
    /// Total solved nodes verified across layout fuzz iterations.
    pub nodes_verified: usize,
    /// Checksum mixing solved output dimensions to assert cross-run determinism.
    pub deterministic_checksum: u64,
}

/// Fuzzes random multi-depth UI hierarchies combining `0x0`, negative, `NaN`, RTL mirroring,
/// `UiLayoutFlow`, `UiAspectRatio`, `UiRenderTransform`, Rich Text nodes, and pointer hit tests.
pub fn run_layout_fuzz_suite(
    config: &UiFuzzConfig,
) -> Result<UiFuzzReport, UiLayoutInvariantViolation> {
    let mut rng = DeterministicPrng::new(config.seed);
    let measurer = MonospaceMockTextMeasurer::default();
    let mut report = UiFuzzReport::default();

    for case_idx in 0..config.tree_cases {
        let (vp_w, vp_h) = sample_viewport(&mut rng, case_idx);
        let mut driver = UiTestDriver::new(vp_w, vp_h);
        driver.set_dpi_scale(rng.next_adversarial_f32(0.5, 3.0));
        driver.set_default_direction(sample_direction(&mut rng));
        driver.set_safe_area(SafeAreaInsets {
            left: rng.next_adversarial_f32(-16.0, 64.0),
            top: rng.next_adversarial_f32(-16.0, 96.0),
            right: rng.next_adversarial_f32(-16.0, 64.0),
            bottom: rng.next_adversarial_f32(-16.0, 96.0),
        });

        let canvas = driver.spawn_canvas(sample_canvas(&mut rng));
        attach_optional_modifiers(&mut driver, &mut rng, canvas);

        let mut entities = Vec::with_capacity(config.nodes_per_tree + 1);
        entities.push(canvas);
        for _ in 0..config.nodes_per_tree {
            let parent = entities[rng.next_usize(entities.len())];
            let child = spawn_fuzzed_node(&mut driver, &mut rng, parent);
            entities.push(child);
        }

        driver.step_layout(canvas, &measurer);
        driver.verify_layout_invariants()?;

        // Exercise incremental dirty tracking and re-solve with mutated viewport/RTL.
        let target = entities[rng.next_usize(entities.len())];
        let _ = driver.mark_dirty(target, UiDirtyFlags::all(), DirtyReason::HierarchyChanged);
        driver.set_default_direction(sample_direction(&mut rng));
        driver.step_layout(canvas, &measurer);
        driver.verify_layout_invariants()?;

        for _ in 0..4 {
            let px = rng.next_adversarial_f32(-50.0, 1400.0);
            let py = rng.next_adversarial_f32(-50.0, 1000.0);
            let _ = driver.hit_test([px, py]);
        }

        report.cases_executed += 1;
        report.nodes_verified += driver.last_layout().len();
        report.deterministic_checksum = mix_layout_checksum(report.deterministic_checksum, &driver);
    }

    Ok(report)
}

/// Fuzzes [`parse_rich_text`], [`apply_pseudo_localization`], and [`measure_and_fit_rich_text`]
/// across malformed markup tags, nested broken tags, CJK/Turkish/emoji UTF-8, `NaN`, and `0x0` boxes.
#[must_use]
pub fn run_rich_text_fuzz_suite(config: &UiFuzzConfig) -> UiFuzzReport {
    let mut rng = DeterministicPrng::new(config.seed ^ 0x517C_C1B7_2722_0A95);
    let measurer = MonospaceMockTextMeasurer::default();
    let mut report = UiFuzzReport::default();

    for _ in 0..config.text_cases {
        let raw = build_malformed_rich_text(&mut rng);
        let parsed = parse_rich_text(&raw);
        let pseudo = apply_pseudo_localization(&raw);

        let options = UiTextOptions {
            rich_text: rng.next_bool(),
            auto_fit: rng.next_bool(),
            min_font_size: rng.next_adversarial_f32(-8.0, 24.0),
            max_font_size: rng.next_adversarial_f32(4.0, 72.0),
            overflow: match rng.next_usize(3) {
                0 => UiTextOverflowMode::Overflow,
                1 => UiTextOverflowMode::Clip,
                _ => UiTextOverflowMode::Ellipsis,
            },
            pseudo_localization: rng.next_bool(),
            line_height_scale: rng.next_adversarial_f32(-1.0, 3.0),
        };

        let base_font = rng.next_adversarial_f32(-4.0, 48.0);
        let dir = sample_direction(&mut rng);
        let max_w = if rng.next_bool() {
            Some(rng.next_adversarial_f32(-20.0, 320.0))
        } else {
            None
        };
        let max_h = if rng.next_bool() {
            Some(rng.next_adversarial_f32(-20.0, 200.0))
        } else {
            None
        };

        let fitted =
            measure_and_fit_rich_text(&raw, base_font, dir, max_w, max_h, &options, &measurer);
        assert!(fitted.resolved_font_size.is_finite());
        assert!(fitted.measured.width.is_finite() && fitted.measured.width >= 0.0);
        assert!(fitted.measured.height.is_finite() && fitted.measured.height >= 0.0);
        assert!(fitted.measured.first_line_baseline.is_finite());

        report.cases_executed += 1;
        report.nodes_verified += parsed.segments.len() + pseudo.len();
        report.deterministic_checksum = report
            .deterministic_checksum
            .wrapping_mul(1_099_511_628_211)
            ^ u64::from(fitted.measured.width.to_bits())
            ^ u64::from(fitted.measured.height.to_bits());
    }

    report
}

/// Fuzzes CPU geometry generators, Fenwick `UiVirtualListController`, and `project_world_anchor`
/// ensuring finite outputs and bounded emissions under `NaN`/`0x0`/degenerate inputs.
#[must_use]
pub fn run_primitives_fuzz_suite(config: &UiFuzzConfig) -> UiFuzzReport {
    let mut rng = DeterministicPrng::new(config.seed ^ 0xA24B_AED4_963E_E407);
    let mut report = UiFuzzReport::default();
    let mut quads: Vec<UiQuadGeometry> = Vec::new();
    let mut tris: Vec<UiTriangleGeometry> = Vec::new();
    let mut slots: Vec<VirtualSlotAssignment> = Vec::new();

    for _ in 0..config.primitive_cases {
        fuzz_geometry_step(&mut rng, &mut quads, &mut tris);
        fuzz_virtual_list_step(&mut rng, &mut slots);
        fuzz_world_anchor_step(&mut rng);
        report.cases_executed += 1;
        report.nodes_verified += quads.len() + tris.len() + slots.len();
        report.deterministic_checksum = report
            .deterministic_checksum
            .wrapping_mul(31)
            .wrapping_add(report.nodes_verified as u64);
    }

    report
}

fn sample_viewport(rng: &mut DeterministicPrng, case_idx: usize) -> (f32, f32) {
    match case_idx {
        0 => (0.0, 0.0),
        1 => (f32::NAN, 600.0),
        2 => (-320.0, 240.0),
        3 => (f32::INFINITY, f32::NEG_INFINITY),
        _ => (
            rng.next_adversarial_f32(-10.0, 1920.0),
            rng.next_adversarial_f32(-10.0, 1080.0),
        ),
    }
}

fn sample_direction(rng: &mut DeterministicPrng) -> UiLayoutDirection {
    match rng.next_usize(3) {
        0 => UiLayoutDirection::Ltr,
        1 => UiLayoutDirection::Rtl,
        _ => UiLayoutDirection::Inherit,
    }
}

fn sample_canvas(rng: &mut DeterministicPrng) -> UiCanvas {
    let scale_mode = match rng.next_usize(3) {
        0 => UiCanvasScaleMode::ConstantPixelSize {
            scale_factor: rng.next_adversarial_f32(-1.0, 3.0),
        },
        1 => UiCanvasScaleMode::ScaleWithScreenSize {
            reference_resolution: [
                rng.next_adversarial_f32(-100.0, 1920.0),
                rng.next_adversarial_f32(-100.0, 1080.0),
            ],
            match_width_or_height: rng.next_adversarial_f32(-0.5, 1.5),
        },
        _ => UiCanvasScaleMode::ConstantPhysicalSize {
            fallback_dpi: rng.next_adversarial_f32(-10.0, 320.0),
        },
    };
    UiCanvas {
        scale_mode,
        pixel_perfect: rng.next_bool(),
        direction: sample_direction(rng),
        ..UiCanvas::default()
    }
}

fn spawn_fuzzed_node(
    driver: &mut UiTestDriver,
    rng: &mut DeterministicPrng,
    parent: Entity,
) -> Entity {
    let elem = UiElement {
        anchor_min: [
            rng.next_adversarial_f32(-0.5, 1.5),
            rng.next_adversarial_f32(-0.5, 1.5),
        ],
        anchor_max: [
            rng.next_adversarial_f32(-0.5, 1.5),
            rng.next_adversarial_f32(-0.5, 1.5),
        ],
        anchored_position: [
            rng.next_adversarial_f32(-200.0, 400.0),
            rng.next_adversarial_f32(-200.0, 400.0),
        ],
        size_delta: [
            rng.next_adversarial_f32(-50.0, 320.0),
            rng.next_adversarial_f32(-50.0, 200.0),
        ],
        pivot: [
            rng.next_adversarial_f32(-0.5, 1.5),
            rng.next_adversarial_f32(-0.5, 1.5),
        ],
        z_index: rng.next_i32(-8, 16),
        alpha: rng.next_adversarial_f32(-0.2, 1.2),
        visible: rng.next_usize(6) != 0,
        raycast_target: rng.next_bool(),
        hit_test_padding: [
            rng.next_adversarial_f32(-8.0, 24.0),
            rng.next_adversarial_f32(-8.0, 24.0),
            rng.next_adversarial_f32(-8.0, 24.0),
            rng.next_adversarial_f32(-8.0, 24.0),
        ],
        ignore_layout: rng.next_bool(),
        ..UiElement::default()
    };

    let entity = if rng.next_usize(3) == 0 {
        let text = UiText::new(
            build_malformed_rich_text(rng),
            rng.next_adversarial_f32(-2.0, 32.0),
        );
        let opts = rng.next_bool().then_some(UiTextOptions {
            pseudo_localization: rng.next_bool(),
            auto_fit: rng.next_bool(),
            ..UiTextOptions::default()
        });
        driver.spawn_text(parent, elem, text, opts)
    } else {
        driver.spawn_element(parent, elem)
    };
    attach_optional_modifiers(driver, rng, entity);
    entity
}

fn attach_optional_modifiers(
    driver: &mut UiTestDriver,
    rng: &mut DeterministicPrng,
    entity: Entity,
) {
    if rng.next_usize(3) == 0 {
        let flow = UiLayoutFlow {
            kind: match rng.next_usize(5) {
                0 => UiLayoutFlowKind::Horizontal,
                1 => UiLayoutFlowKind::Vertical,
                2 => UiLayoutFlowKind::Grid {
                    columns: u16::try_from(rng.next_usize(5)).unwrap_or(2),
                },
                3 => UiLayoutFlowKind::WrapBox,
                _ => UiLayoutFlowKind::Overlay,
            },
            spacing: rng.next_adversarial_f32(-8.0, 24.0),
            cross_spacing: rng.next_adversarial_f32(-8.0, 24.0),
            padding: UiPadding {
                left: rng.next_adversarial_f32(-4.0, 24.0),
                top: rng.next_adversarial_f32(-4.0, 24.0),
                right: rng.next_adversarial_f32(-4.0, 24.0),
                bottom: rng.next_adversarial_f32(-4.0, 24.0),
            },
            align_items: match rng.next_usize(4) {
                0 => UiLayoutAlign::Start,
                1 => UiLayoutAlign::Center,
                2 => UiLayoutAlign::End,
                _ => UiLayoutAlign::Stretch,
            },
            justify_content: match rng.next_usize(6) {
                0 => UiLayoutJustify::Start,
                1 => UiLayoutJustify::Center,
                2 => UiLayoutJustify::End,
                3 => UiLayoutJustify::SpaceBetween,
                4 => UiLayoutJustify::SpaceAround,
                _ => UiLayoutJustify::SpaceEvenly,
            },
            default_grid_columns: u16::try_from(rng.next_usize(4)).unwrap_or(2),
        };
        let _ = driver.world_mut().insert_one(entity, flow);
    }
    if rng.next_bool() {
        let _ = driver.world_mut().insert_one(
            entity,
            UiSizeConstraint {
                min_width: Some(rng.next_adversarial_f32(-5.0, 80.0)),
                min_height: Some(rng.next_adversarial_f32(-5.0, 60.0)),
                max_width: Some(rng.next_adversarial_f32(0.0, 400.0)),
                max_height: Some(rng.next_adversarial_f32(0.0, 300.0)),
                flex_grow: rng.next_adversarial_f32(-1.0, 3.0),
                flex_shrink: rng.next_adversarial_f32(-1.0, 2.0),
                flex_basis: rng
                    .next_bool()
                    .then(|| rng.next_adversarial_f32(-10.0, 120.0)),
            },
        );
    }
    if rng.next_usize(4) == 0 {
        let _ = driver.world_mut().insert_one(
            entity,
            UiAspectRatio {
                ratio: rng.next_adversarial_f32(-2.0, 3.0),
                mode: match rng.next_usize(4) {
                    0 => UiAspectMode::FitParent,
                    1 => UiAspectMode::EnvelopeParent,
                    2 => UiAspectMode::WidthControlsHeight,
                    _ => UiAspectMode::HeightControlsWidth,
                },
            },
        );
    }
    if rng.next_usize(3) == 0 {
        let _ = driver.world_mut().insert_one(
            entity,
            UiRenderTransform {
                translation: [
                    rng.next_adversarial_f32(-20.0, 20.0),
                    rng.next_adversarial_f32(-20.0, 20.0),
                ],
                scale: [
                    rng.next_adversarial_f32(-1.0, 2.0),
                    rng.next_adversarial_f32(-1.0, 2.0),
                ],
                rotation_deg: rng.next_adversarial_f32(-360.0, 360.0),
                shear: [
                    rng.next_adversarial_f32(-1.0, 1.0),
                    rng.next_adversarial_f32(-1.0, 1.0),
                ],
                pivot: [
                    rng.next_adversarial_f32(-0.5, 1.5),
                    rng.next_adversarial_f32(-0.5, 1.5),
                ],
            },
        );
    }
    if rng.next_usize(5) == 0 {
        let _ = driver.world_mut().insert_one(
            entity,
            UiCanvasGroup {
                alpha: rng.next_adversarial_f32(-0.5, 1.5),
                interactable: rng.next_bool(),
                blocks_raycasts: rng.next_bool(),
                ignore_parent_groups: rng.next_bool(),
                isolated_layer: rng.next_bool(),
            },
        );
    }
    if rng.next_usize(4) == 0 {
        let _ = driver
            .world_mut()
            .insert_one(entity, UiRelayoutBoundary::default());
    }
    if rng.next_usize(6) == 0 {
        let _ = driver.world_mut().insert_one(
            entity,
            UiSafeArea {
                apply_left: rng.next_bool(),
                apply_top: rng.next_bool(),
                apply_right: rng.next_bool(),
                apply_bottom: rng.next_bool(),
                ..UiSafeArea::default()
            },
        );
    }
}

fn build_malformed_rich_text(rng: &mut DeterministicPrng) -> String {
    const TOKENS: &[&str] = &[
        "",
        "[b]",
        "[/b]",
        "[i]",
        "[/i]",
        "[color=#FF00AA]",
        "[color=bad",
        "[color=#ZZZZZZ]",
        "[/color]",
        "[size=24]",
        "[size=-9]",
        "[size=NaN]",
        "[/size]",
        "[icon:interact]",
        "[icon:]",
        "[action:jump]",
        "[action:",
        "<a href=\"https://aeon.dev\">",
        "<a href=",
        "</a>",
        "Türkçe şığüöç İŞ",
        "日本語テキスト",
        "   multiple   spaces\nnewline  ",
        "[[nested]]",
        "[/]",
    ];
    let token_count = 1 + rng.next_usize(8);
    let mut out = String::new();
    for idx in 0..token_count {
        if idx > 0 && rng.next_bool() {
            out.push(' ');
        }
        out.push_str(TOKENS[rng.next_usize(TOKENS.len())]);
    }
    out
}

fn fuzz_geometry_step(
    rng: &mut DeterministicPrng,
    quads: &mut Vec<UiQuadGeometry>,
    tris: &mut Vec<UiTriangleGeometry>,
) {
    let bounds = UiRect {
        min_x: rng.next_adversarial_f32(-50.0, 200.0),
        min_y: rng.next_adversarial_f32(-50.0, 200.0),
        max_x: rng.next_adversarial_f32(-50.0, 400.0),
        max_y: rng.next_adversarial_f32(-50.0, 400.0),
    };
    let tex = [
        rng.next_adversarial_f32(-10.0, 256.0),
        rng.next_adversarial_f32(-10.0, 256.0),
    ];
    let borders = [
        rng.next_adversarial_f32(-8.0, 64.0),
        rng.next_adversarial_f32(-8.0, 64.0),
        rng.next_adversarial_f32(-8.0, 64.0),
        rng.next_adversarial_f32(-8.0, 64.0),
    ];
    let uv = UiRect::new(0.0, 0.0, 1.0, 1.0);
    let color = [1.0, 1.0, 1.0, 1.0];

    if let Some(q) = generate_preserve_aspect_quad(bounds, tex, uv, color) {
        assert!(q.rect.min_x.is_finite() && q.rect.max_x.is_finite());
        assert!(q.rect.min_y.is_finite() && q.rect.max_y.is_finite());
    }
    generate_nine_slice_quads(bounds, tex, borders, uv, color, quads);
    for q in quads.iter() {
        assert!(q.rect.min_x.is_finite() && q.rect.max_x.is_finite());
        assert!(q.uv.min_x.is_finite() && q.uv.max_y.is_finite());
    }
    generate_tiled_quads(bounds, tex, uv, color, quads);
    for q in quads.iter() {
        assert!(q.rect.min_x.is_finite() && q.rect.max_x.is_finite());
        assert!(q.uv.max_x.is_finite() && q.uv.max_y.is_finite());
    }
    generate_radial_360_triangles(
        bounds,
        rng.next_adversarial_f32(-0.5, 1.5),
        UiRadialOrigin::Top,
        if rng.next_bool() {
            UiRadialFillDirection::Clockwise
        } else {
            UiRadialFillDirection::CounterClockwise
        },
        uv,
        color,
        tris,
    );
    for tri in tris.iter() {
        for v in tri.positions {
            assert!(v[0].is_finite() && v[1].is_finite());
        }
    }
}

fn fuzz_virtual_list_step(rng: &mut DeterministicPrng, slots: &mut Vec<VirtualSlotAssignment>) {
    let mut ctrl = UiVirtualListController::new(
        if rng.next_bool() {
            VirtualListOrientation::Vertical
        } else {
            VirtualListOrientation::Horizontal
        },
        if rng.next_bool() {
            VirtualListItemSizeMode::Variable {
                estimated_extent: rng.next_adversarial_f32(-10.0, 64.0),
            }
        } else {
            VirtualListItemSizeMode::Fixed {
                item_size: [
                    rng.next_adversarial_f32(-10.0, 80.0),
                    rng.next_adversarial_f32(-10.0, 80.0),
                ],
                cross_axis_count: u32::try_from(rng.next_usize(4)).unwrap_or(1),
            }
        },
    );
    ctrl.item_spacing = rng.next_adversarial_f32(-4.0, 16.0);
    let count = rng.next_usize(64);
    ctrl.set_item_count(count);
    for _ in 0..8 {
        if count > 0 {
            ctrl.report_measured_item_extent(
                rng.next_usize(count),
                rng.next_adversarial_f32(-10.0, 120.0),
            );
        }
    }
    ctrl.scroll_offset = rng.next_adversarial_f32(-100.0, 2000.0);
    let vp_extent = rng.next_adversarial_f32(-20.0, 600.0);
    ctrl.clamp_scroll(vp_extent);
    ctrl.compute_visible_slots(vp_extent, slots);
    assert!(ctrl.scroll_offset.is_finite());
    assert!(ctrl.total_content_extent().is_finite());
    for slot in slots.iter() {
        assert!(slot.main_offset.is_finite() && slot.main_extent.is_finite());
    }
}

fn fuzz_world_anchor_step(rng: &mut DeterministicPrng) {
    let input = UiWorldAnchorProjectionInput {
        view_proj_col_major: glam::Mat4::IDENTITY.to_cols_array(),
        viewport_rect: UiRect {
            min_x: 0.0,
            min_y: 0.0,
            max_x: rng.next_adversarial_f32(-10.0, 1920.0),
            max_y: rng.next_adversarial_f32(-10.0, 1080.0),
        },
        base_world_pos: [
            rng.next_adversarial_f32(-50.0, 50.0),
            rng.next_adversarial_f32(-50.0, 50.0),
            rng.next_adversarial_f32(-50.0, 50.0),
        ],
        anchor: UiWorldAnchor {
            world_offset: [
                rng.next_adversarial_f32(-5.0, 5.0),
                rng.next_adversarial_f32(-5.0, 5.0),
                rng.next_adversarial_f32(-5.0, 5.0),
            ],
            screen_offset: [
                rng.next_adversarial_f32(-20.0, 20.0),
                rng.next_adversarial_f32(-20.0, 20.0),
            ],
            clamp_to_screen: rng.next_bool(),
            hide_when_behind_camera: rng.next_bool(),
            ..UiWorldAnchor::default()
        },
    };
    let out = project_world_anchor(&input);
    assert!(out.screen_pos[0].is_finite() && out.screen_pos[1].is_finite());
    assert!(out.ndc_depth.is_finite());
}

fn mix_layout_checksum(acc: u64, driver: &UiTestDriver) -> u64 {
    let mut hash = acc;
    for &entity in driver.last_layout().ordered_entities() {
        if let Some(node) = driver.last_layout().get(entity) {
            hash = hash.wrapping_mul(1_099_511_628_211)
                ^ u64::from(node.rect.min_x.to_bits())
                ^ u64::from(node.rect.min_y.to_bits())
                ^ u64::from(node.rect.max_x.to_bits())
                ^ u64::from(node.rect.max_y.to_bits());
        }
    }
    hash
}
