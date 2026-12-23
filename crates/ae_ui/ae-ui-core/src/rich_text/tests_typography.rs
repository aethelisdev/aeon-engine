// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Golden unit tests for OpenType features, inline widgets, Ruby/vertical layout,
//! color-emoji run classification, `Text-on-Path`, and CJK/Thai UAX #14 line breaking.

use super::{
    ArcLengthPath, BreakOpportunity, InlineWidgetSpan, RubyAnnotation, UiOpenTypeFeatureSet,
    UiOpenTypeFeatureTag, UiWritingMode, classify_emoji_runs, compute_break_opportunities,
    layout_ruby_pair, layout_vertical_text, wrap_text_uax14,
};
use crate::traits::MonospaceMockTextMeasurer;
use ae_plugin_api::UiVectorPathCmd;

#[test]
fn test_opentype_features_and_inline_widget_sanitization() {
    let set = UiOpenTypeFeatureSet::new()
        .with_liga(true)
        .with_tnum(true)
        .with_smcp(true);
    assert!(set.is_enabled(UiOpenTypeFeatureTag::LIGA));
    assert!(set.is_enabled(UiOpenTypeFeatureTag::TNUM));
    assert!(set.is_enabled(UiOpenTypeFeatureTag::SMCP));
    assert!(!set.is_enabled(UiOpenTypeFeatureTag::DLIG));
    assert_eq!(UiOpenTypeFeatureTag::TNUM.as_str(), "tnum");
    assert_eq!(
        UiOpenTypeFeatureTag::from_ascii_bytes(*b"ss01").map(|t| t.as_str().to_string()),
        Some("ss01".to_string())
    );
    assert_eq!(UiOpenTypeFeatureTag::from_ascii_bytes([0, 1, 2, 3]), None);
    assert_eq!(set.entries().len(), 3);

    // Negative/NaN inline widget sizes clamp cleanly to 0.0.
    let span = InlineWidgetSpan::new("badge", 4, f32::NAN, -12.0, f32::INFINITY);
    assert_eq!(span.width, 0.0);
    assert_eq!(span.height, 0.0);
    assert_eq!(span.baseline_offset, 0.0);
}

#[test]
fn test_ruby_pair_and_vertical_rl_layout_golden() {
    let ruby = RubyAnnotation {
        base_text: "漢".to_string(),
        ruby_text: "かん".to_string(),
        ruby_scale: 0.5,
        gap_px: 2.0,
    };
    let placed = layout_ruby_pair(&ruby, 20.0, 32.0, 20.0);
    assert_eq!(placed.total_advance, 32.0);
    assert!((placed.base_x - 6.0).abs() < 1e-5);
    assert!((placed.ruby_x - 0.0).abs() < 1e-5);
    assert!((placed.ruby_y_offset + 22.0).abs() < 1e-5);
    assert!((placed.ruby_font_size - 10.0).abs() < 1e-5);

    // VerticalRl places column 0 on the rightmost X and rotates ASCII letters 90° CW.
    let cells = layout_vertical_text("漢字A", 20.0, 4.0, 40.0, UiWritingMode::VerticalRl);
    assert_eq!(cells.len(), 3);
    assert_eq!(cells[0].column, 0);
    assert_eq!(cells[2].column, 1);
    assert!((cells[0].x - 24.0).abs() < 1e-5);
    assert!((cells[2].x - 0.0).abs() < 1e-5);
    assert!(!cells[0].rotate_cw_90);
    assert!(cells[2].rotate_cw_90);
}

#[test]
fn test_color_emoji_run_classification_and_text_on_path() {
    let runs = classify_emoji_runs("HP 100 ❤️‍🔥 OK");
    assert!(
        runs.iter()
            .any(|r| r.is_color_emoji && r.text.contains('❤'))
    );
    assert!(
        runs.iter()
            .any(|r| !r.is_color_emoji && r.text.contains("HP"))
    );

    // Straight horizontal segment from (0,0) -> (100,0).
    let path = ArcLengthPath::from_polyline(&[[0.0, 0.0], [f32::NAN, 0.0], [100.0, 0.0]]);
    assert!((path.total_length() - 100.0).abs() < 1e-4);
    let glyphs = path.place_glyphs(&[20.0, 20.0], 10.0, -5.0);
    assert_eq!(glyphs.len(), 2);
    assert!((glyphs[0].position[0] - 20.0).abs() < 1e-4);
    assert!((glyphs[0].position[1] - -5.0).abs() < 1e-4);
    assert!(glyphs[0].angle_rad.abs() < 1e-5);
    assert!((glyphs[1].position[0] - 40.0).abs() < 1e-4);

    // Flattened Bezier curve path reuses flatten_vector_commands cleanly.
    let curve = ArcLengthPath::from_commands(
        &[
            UiVectorPathCmd::MoveTo([0.0, 0.0]),
            UiVectorPathCmd::QuadTo {
                ctrl: [50.0, 40.0],
                to: [100.0, 0.0],
            },
        ],
        0.5,
    );
    assert!(curve.total_length() > 100.0);
    assert!(
        ArcLengthPath::from_polyline(&[[0.0, 0.0]])
            .place_glyphs(&[10.0], 0.0, 0.0)
            .is_empty()
    );
}

#[test]
fn test_uax14_cjk_kinsoku_and_thai_line_breaking() {
    // Kinsoku prohibition prevents break immediately before '。'.
    let cjk_ops = compute_break_opportunities("漢字。");
    assert_eq!(cjk_ops.len(), 2);
    assert_eq!(cjk_ops[0].1, BreakOpportunity::Allowed);
    assert_eq!(cjk_ops[1].1, BreakOpportunity::Forbidden);

    // Thai combining vowel mark U+0E34 must never be split from its base consonant.
    let thai = "กิข";
    let thai_ops = compute_break_opportunities(thai);
    assert_eq!(thai_ops[0].1, BreakOpportunity::Forbidden);
    assert_eq!(thai_ops[1].1, BreakOpportunity::Allowed);

    // Wrapping fits within max_width and handles empty input cleanly.
    let measurer = MonospaceMockTextMeasurer::default();
    assert!(wrap_text_uax14("", 100.0, &measurer, 16.0).is_empty());
    let wrapped = wrap_text_uax14("hello world test", 80.0, &measurer, 16.0);
    assert!(wrapped.len() >= 2);
}
