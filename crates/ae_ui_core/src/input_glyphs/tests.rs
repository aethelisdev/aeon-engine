// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

use super::{
    UiDeviceCursorPolicy, UiInputDeviceFamily, UiInputGlyphSet,
    render_rich_text_with_action_prompts, resolve_rich_text_action_glyphs,
};
use crate::rich_text::parse_rich_text;

#[test]
fn exit_gate_device_change_updates_action_glyphs_across_all_layouts_and_hides_cursor() {
    let glyph_set = UiInputGlyphSet::with_standard_ui_defaults();
    let parsed = parse_rich_text("Press [action:interact] to talk, [action:UiCancel] to close");

    let kbm_slots =
        resolve_rich_text_action_glyphs(&parsed, &glyph_set, UiInputDeviceFamily::KeyboardMouse);
    assert_eq!(kbm_slots.len(), 2);
    assert_eq!(kbm_slots[0].glyph.asset_key, "glyphs/kbm/e.png");
    assert_eq!(kbm_slots[1].glyph.asset_key, "glyphs/kbm/esc.png");
    assert_eq!(
        render_rich_text_with_action_prompts(
            &parsed,
            &glyph_set,
            UiInputDeviceFamily::KeyboardMouse
        ),
        "Press [E] to talk, [Esc] to close"
    );

    // Switching across Xbox, PlayStation, Switch, SteamDeck, and Touch updates asset keys + labels dynamically.
    let ps_slots =
        resolve_rich_text_action_glyphs(&parsed, &glyph_set, UiInputDeviceFamily::PlayStation);
    assert_eq!(ps_slots[0].glyph.asset_key, "glyphs/playstation/square.png");
    assert_eq!(ps_slots[1].glyph.asset_key, "glyphs/playstation/circle.png");
    assert_eq!(
        render_rich_text_with_action_prompts(&parsed, &glyph_set, UiInputDeviceFamily::PlayStation),
        "Press [Square] to talk, [Circle] to close"
    );

    let switch_prompt =
        render_rich_text_with_action_prompts(&parsed, &glyph_set, UiInputDeviceFamily::Switch);
    assert_eq!(switch_prompt, "Press [Y] to talk, [A] to close");

    let xbox_prompt =
        render_rich_text_with_action_prompts(&parsed, &glyph_set, UiInputDeviceFamily::Xbox);
    assert_eq!(xbox_prompt, "Press [X] to talk, [B] to close");

    let touch_prompt =
        render_rich_text_with_action_prompts(&parsed, &glyph_set, UiInputDeviceFamily::Touch);
    assert_eq!(touch_prompt, "Press [Interact] to talk, [Back] to close");

    // Auto cursor hiding activates on any gamepad profile and restores on KeyboardMouse.
    let mut cursor_policy = UiDeviceCursorPolicy::default();
    assert!(cursor_policy.cursor_visible());
    assert!(cursor_policy.set_active_device(UiInputDeviceFamily::Xbox));
    assert!(!cursor_policy.cursor_visible());
    assert!(!cursor_policy.set_active_device(UiInputDeviceFamily::Xbox));
    assert!(cursor_policy.set_active_device(UiInputDeviceFamily::KeyboardMouse));
    assert!(cursor_policy.cursor_visible());

    // Negative check: unknown action degrades gracefully to bracketed literal without failing.
    let unknown_parsed = parse_rich_text("Use [action:UnmappedAction]");
    let unknown_slots =
        resolve_rich_text_action_glyphs(&unknown_parsed, &glyph_set, UiInputDeviceFamily::Xbox);
    assert_eq!(unknown_slots.len(), 1);
    assert!(!unknown_slots[0].mapped);
    assert_eq!(unknown_slots[0].glyph.fallback_label, "[UnmappedAction]");
}
