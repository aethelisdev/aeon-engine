// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Unit tests for Rich Text parsing, `[icon:...]`, `[action:...]`, `<a href=...>`,
//! `AutoFit`, `Ellipsis`, and `PseudoLocalization 1.5x`.

use super::*;
use crate::traits::MonospaceMockTextMeasurer;
use ae_plugin_api::UiLayoutDirection;

#[test]
fn test_parse_rich_text_nested_styles_inline_slots_and_links() {
    let input = "Press [b][action:interact][/b] to collect [color=#ff8800][icon:gold_coin] 50[/color] (<a href=\"shop:open\">Shop</a>)";
    let parsed = parse_rich_text(input);

    assert!(parsed.links.len() == 1);
    assert_eq!(parsed.links[0].href, "shop:open");
    let slice: String = parsed
        .plain_text
        .chars()
        .skip(parsed.links[0].glyph_start)
        .take(parsed.links[0].glyph_end - parsed.links[0].glyph_start)
        .collect();
    assert_eq!(slice, "Shop");

    assert!(parsed.segments.iter().any(|s| matches!(
        s,
        RichTextSegment::ActionGlyph { action_name, style, .. }
            if action_name == "interact" && style.bold
    )));
    assert!(parsed.segments.iter().any(|s| matches!(
        s,
        RichTextSegment::InlineIcon { asset_key, style, .. }
            if asset_key == "gold_coin" && style.color.is_some()
    )));
}

#[test]
fn test_autofit_ellipsis_and_pseudo_localization_bounds() {
    let measurer = MonospaceMockTextMeasurer::default();

    // 1) AutoFit shrinks font from max 32 down until "Hello World Line" fits inside 80x24
    let auto_opts = UiTextOptions {
        auto_fit: true,
        min_font_size: 6.0,
        max_font_size: 32.0,
        overflow: UiTextOverflowMode::Clip,
        ..Default::default()
    };
    let fitted = measure_and_fit_rich_text(
        "Hello World Line",
        24.0,
        UiLayoutDirection::Ltr,
        Some(80.0),
        Some(24.0),
        &auto_opts,
        &measurer,
    );
    assert!(fitted.resolved_font_size < 24.0 && fitted.resolved_font_size >= 6.0);
    assert!(fitted.measured.width <= 80.1 && fitted.measured.height <= 24.1);

    // 2) Ellipsis truncates long text cleanly inside narrow width (max 5 chars + "..." at font 10 -> char_w = 6)
    let ell_opts = UiTextOptions {
        overflow: UiTextOverflowMode::Ellipsis,
        ..Default::default()
    };
    let truncated = measure_and_fit_rich_text(
        "[color=red]ABCDEFGHIJKLMNOPQRSTUVWXYZ[/color]",
        10.0,
        UiLayoutDirection::Ltr,
        Some(48.0),
        Some(14.0),
        &ell_opts,
        &measurer,
    );
    assert!(truncated.truncated_with_ellipsis);
    assert!(truncated.display_text.ends_with("..."));
    assert!(truncated.measured.width <= 48.1);

    // 3) Pseudo-localization preserves [action:interact] tag while expanding visible text >= 1.5x
    let pseudo = apply_pseudo_localization("Press [action:interact] Start");
    assert!(pseudo.contains("[action:interact]"));
    let parsed_base = parse_rich_text("Press [action:interact] Start");
    let parsed_pseudo = parse_rich_text(&pseudo);
    assert!(parsed_pseudo.total_glyph_count * 2 >= parsed_base.total_glyph_count * 3);

    // Negative boundary: malformed/unclosed brackets and empty strings must never panic
    let malformed = parse_rich_text("[color=#ZZZZ][unclosed [size=NaN] <a href=>text");
    assert!(!malformed.plain_text.is_empty());
}
