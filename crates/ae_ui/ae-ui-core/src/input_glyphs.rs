// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Device-reactive input glyph sets (`UiInputGlyphSet`: Keyboard/Mouse, 4 standard gamepad
//! layouts, Touch), `[action:...]` Rich Text resolver, and gamepad cursor auto-hide policy
//! (`U3.2c`).

pub mod glyphs;
#[cfg(test)]
mod tests;

pub use glyphs::{
    UiDeviceCursorPolicy, UiInputDeviceFamily, UiInputGlyphEntry, UiInputGlyphSet,
    UiResolvedActionSlot, render_rich_text_with_action_prompts, resolve_rich_text_action_glyphs,
};
