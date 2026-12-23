// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live Region announcement queue, platform-agnostic TTS backend contract, and heading/dyslexia
//! typography accessibility helpers (`settings`, `live_region`, `switch_access`).

pub mod live_region;
pub mod settings;
pub mod switch_access;

pub use live_region::{
    MAX_LIVE_ANNOUNCEMENTS, NullTtsBackend, RecordingTtsBackend, UiLiveAnnouncement,
    UiLiveRegionPoliteness, UiLiveRegionQueue, UiTtsBackend,
};
pub use settings::{
    MAX_TEXT_SCALE, MIN_TEXT_SCALE, UiAccessibilitySettings, UiColorBlindMode,
    UiDyslexiaFontProfile, UiHeadingLevel, mul_mat3_mat3_rows,
};
pub use switch_access::{UiSwitchScanMode, UiSwitchScanner};
