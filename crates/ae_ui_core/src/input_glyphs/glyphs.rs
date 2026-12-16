// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven `[action:...]` glyph mapping (`KeyboardMouse`, `Xbox`, `PlayStation`, `Switch`,
//! `SteamDeck`, `Touch`), Rich Text token resolver, and headless pointer cursor visibility state.

use crate::rich_text::{ParsedRichText, RichTextSegment, RichTextStyleState};
use ae_plugin_api::AssetGuid;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// UI device profile determining icon sets for `[action:...]` Rich Text prompts and pointer visibility.
///
/// Mirrors `ae_input::InputDeviceKind` cleanly without pulling `winit` into `ae_ui_core`.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub enum UiInputDeviceFamily {
    /// Keyboard keys and mouse buttons.
    #[default]
    KeyboardMouse,
    /// Microsoft Xbox (`A`/`B`/`X`/`Y`/`LB`/`RB`).
    Xbox,
    /// Sony PlayStation (`Cross`/`Circle`/`Square`/`Triangle`/`L1`/`R1`).
    PlayStation,
    /// Nintendo Switch (`B`/`A`/`Y`/`X`/`L`/`R`).
    Switch,
    /// Valve Steam Deck / generic HID controller prompts.
    SteamDeck,
    /// Mobile/tablet touchscreen prompts.
    Touch,
}

impl UiInputDeviceFamily {
    /// Returns `true` for all four gamepad controller profiles.
    #[must_use]
    pub const fn is_gamepad(self) -> bool {
        matches!(
            self,
            Self::Xbox | Self::PlayStation | Self::Switch | Self::SteamDeck
        )
    }

    /// Canonical asset folder prefix for default prompt sprites.
    #[must_use]
    pub const fn asset_prefix(self) -> &'static str {
        match self {
            Self::KeyboardMouse => "kbm",
            Self::Xbox => "xbox",
            Self::PlayStation => "playstation",
            Self::Switch => "switch",
            Self::SteamDeck => "steamdeck",
            Self::Touch => "touch",
        }
    }
}

/// Visual icon asset key and text fallback badge mapped to a `(device, action_name)` pair.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiInputGlyphEntry {
    /// Logical texture/atlas key rendered inline inside Rich Text (e.g., `"glyphs/xbox/a.png"`).
    pub asset_key: String,
    /// Optional explicit texture asset GUID override.
    pub asset_guid: Option<AssetGuid>,
    /// Text fallback displayed when an inline icon atlas sprite is unavailable (e.g., `"[A]"`).
    pub fallback_label: String,
}

impl UiInputGlyphEntry {
    /// Creates a glyph mapping entry from an inline asset key and fallback caption badge.
    #[must_use]
    pub fn new(asset_key: impl Into<String>, fallback_label: impl Into<String>) -> Self {
        Self {
            asset_key: asset_key.into(),
            asset_guid: None,
            fallback_label: fallback_label.into(),
        }
    }
}

/// Lookup table mapping logical gameplay/UI action names across all supported device layouts.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct UiInputGlyphSet {
    bindings: BTreeMap<UiInputDeviceFamily, BTreeMap<String, UiInputGlyphEntry>>,
}

impl UiInputGlyphSet {
    /// Creates an empty glyph mapping table.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Builds a complete standard prompt set covering Keyboard/Mouse, Xbox, PlayStation, Switch,
    /// Steam Deck, and Touch for core UI and gameplay actions (`UiConfirm`, `UiCancel`,
    /// `UiTabPrev`, `UiTabNext`, `Interact`, `Jump`).
    #[must_use]
    pub fn with_standard_ui_defaults() -> Self {
        let mut set = Self::new();
        let pairs: &[(&str, [(&str, &str); 6])] = &[
            (
                "UiConfirm",
                [
                    ("enter", "[Enter]"),
                    ("a", "[A]"),
                    ("cross", "[Cross]"),
                    ("b", "[B]"),
                    ("a", "[A]"),
                    ("tap", "[Tap]"),
                ],
            ),
            (
                "UiCancel",
                [
                    ("esc", "[Esc]"),
                    ("b", "[B]"),
                    ("circle", "[Circle]"),
                    ("a", "[A]"),
                    ("b", "[B]"),
                    ("back", "[Back]"),
                ],
            ),
            (
                "UiTabPrev",
                [
                    ("q", "[Q]"),
                    ("lb", "[LB]"),
                    ("l1", "[L1]"),
                    ("l", "[L]"),
                    ("l1", "[L1]"),
                    ("swipe_left", "[<]"),
                ],
            ),
            (
                "UiTabNext",
                [
                    ("e", "[E]"),
                    ("rb", "[RB]"),
                    ("r1", "[R1]"),
                    ("r", "[R]"),
                    ("r1", "[R1]"),
                    ("swipe_right", "[>]"),
                ],
            ),
            (
                "Interact",
                [
                    ("e", "[E]"),
                    ("x", "[X]"),
                    ("square", "[Square]"),
                    ("y", "[Y]"),
                    ("x", "[X]"),
                    ("interact_btn", "[Interact]"),
                ],
            ),
            (
                "Jump",
                [
                    ("space", "[Space]"),
                    ("a", "[A]"),
                    ("cross", "[Cross]"),
                    ("b", "[B]"),
                    ("a", "[A]"),
                    ("jump_btn", "[Jump]"),
                ],
            ),
        ];

        let families = [
            UiInputDeviceFamily::KeyboardMouse,
            UiInputDeviceFamily::Xbox,
            UiInputDeviceFamily::PlayStation,
            UiInputDeviceFamily::Switch,
            UiInputDeviceFamily::SteamDeck,
            UiInputDeviceFamily::Touch,
        ];

        for &(action, specs) in pairs {
            for (idx, &family) in families.iter().enumerate() {
                let (icon_slug, badge) = specs[idx];
                set.bind(
                    family,
                    action,
                    UiInputGlyphEntry::new(
                        format!("glyphs/{}/{icon_slug}.png", family.asset_prefix()),
                        badge,
                    ),
                );
            }
        }
        set
    }

    /// Registers or replaces the glyph entry for `(device, action_name)`.
    pub fn bind(
        &mut self,
        device: UiInputDeviceFamily,
        action_name: impl Into<String>,
        entry: UiInputGlyphEntry,
    ) {
        self.bindings
            .entry(device)
            .or_default()
            .insert(action_name.into(), entry);
    }

    /// Resolves `action_name` for `device` (exact match first, then ASCII case-insensitive fallback).
    #[must_use]
    pub fn resolve(
        &self,
        device: UiInputDeviceFamily,
        action_name: &str,
    ) -> Option<&UiInputGlyphEntry> {
        let table = self.bindings.get(&device)?;
        if let Some(exact) = table.get(action_name) {
            return Some(exact);
        }
        table
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(action_name))
            .map(|(_, entry)| entry)
    }
}

/// Resolved inline glyph entry produced for a `[action:...]` segment inside [`ParsedRichText`].
#[derive(Debug, Clone, PartialEq)]
pub struct UiResolvedActionSlot {
    /// Logical action name inside `[action:action_name]`.
    pub action_name: String,
    /// Display glyph slot index aligned with [`ParsedRichText`].
    pub glyph_index: usize,
    /// Inherited Rich Text styling (tint, font size override, link).
    pub style: RichTextStyleState,
    /// Resolved glyph icon/fallback badge entry (falls back to `[action_name]` when unmapped).
    pub glyph: UiInputGlyphEntry,
    /// `true` when `glyph_set` held an explicit mapping for `(device, action_name)`.
    pub mapped: bool,
}

/// Resolves every `[action:...]` token inside `parsed` against `glyph_set` for active `device`.
///
/// Unmapped actions degrade gracefully into a safe literal `[action_name]` fallback badge without
/// failing layout or paint passes.
#[must_use]
pub fn resolve_rich_text_action_glyphs(
    parsed: &ParsedRichText,
    glyph_set: &UiInputGlyphSet,
    device: UiInputDeviceFamily,
) -> Vec<UiResolvedActionSlot> {
    let mut resolved = Vec::new();
    for segment in &parsed.segments {
        if let RichTextSegment::ActionGlyph {
            action_name,
            style,
            glyph_index,
        } = segment
        {
            match glyph_set.resolve(device, action_name) {
                Some(entry) => resolved.push(UiResolvedActionSlot {
                    action_name: action_name.clone(),
                    glyph_index: *glyph_index,
                    style: style.clone(),
                    glyph: entry.clone(),
                    mapped: true,
                }),
                None => resolved.push(UiResolvedActionSlot {
                    action_name: action_name.clone(),
                    glyph_index: *glyph_index,
                    style: style.clone(),
                    glyph: UiInputGlyphEntry::new("", format!("[{action_name}]")),
                    mapped: false,
                }),
            }
        }
    }
    resolved
}

/// Formats `parsed` into a plain fallback label string replacing every `[action:...]` slot with
/// its device-specific prompt badge (used by fallback label renderers and accessibility labels).
#[must_use]
pub fn render_rich_text_with_action_prompts(
    parsed: &ParsedRichText,
    glyph_set: &UiInputGlyphSet,
    device: UiInputDeviceFamily,
) -> String {
    let mut out = String::with_capacity(parsed.plain_text.len());
    for seg in &parsed.segments {
        match seg {
            RichTextSegment::Text { text, .. } => out.push_str(text),
            RichTextSegment::InlineIcon { asset_key, .. } => {
                out.push('[');
                out.push_str(asset_key);
                out.push(']');
            }
            RichTextSegment::ActionGlyph { action_name, .. } => {
                if let Some(entry) = glyph_set.resolve(device, action_name) {
                    out.push_str(&entry.fallback_label);
                } else {
                    out.push('[');
                    out.push_str(action_name);
                    out.push(']');
                }
            }
        }
    }
    out
}

/// Reactive UI-layer device switch tracker driving prompt updates and gamepad cursor auto-hiding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiDeviceCursorPolicy {
    /// Currently active input hardware family.
    pub active_device: UiInputDeviceFamily,
    /// When `true`, pointer cursor automatically hides on switching to any gamepad profile.
    pub hide_cursor_on_gamepad: bool,
}

impl Default for UiDeviceCursorPolicy {
    fn default() -> Self {
        Self {
            active_device: UiInputDeviceFamily::KeyboardMouse,
            hide_cursor_on_gamepad: true,
        }
    }
}

impl UiDeviceCursorPolicy {
    /// Updates active device family and returns `true` when device switched (signaling callers to
    /// invalidate `[action:...]` text nodes and sync OS cursor visibility).
    pub fn set_active_device(&mut self, device: UiInputDeviceFamily) -> bool {
        let changed = self.active_device != device;
        self.active_device = device;
        changed
    }

    /// Returns `true` when pointer cursor should be shown for [`Self::active_device`].
    #[must_use]
    pub const fn cursor_visible(self) -> bool {
        match self.active_device {
            UiInputDeviceFamily::KeyboardMouse => true,
            UiInputDeviceFamily::Touch => false,
            _ => !self.hide_cursor_on_gamepad,
        }
    }
}
