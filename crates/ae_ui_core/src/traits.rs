// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure headless platform and engine integration traits (`UiTextMeasurer`, `UiClipboard`,
//! and `UiFeedbackEvent`) isolating `ae_ui_core` from font, OS clipboard, and audio crates.

use ae_plugin_api::{AssetGuid, UiLayoutDirection};
use std::collections::VecDeque;

/// Input descriptor passed to [`UiTextMeasurer::measure_text`] during intrinsic layout sizing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiTextMeasureRequest<'a> {
    /// UTF-8 text payload to shape and wrap.
    pub text: &'a str,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Optional wrapping width constraint in logical pixels (`None` disables word wrapping).
    pub max_width: Option<f32>,
    /// Multiplier applied to nominal line height (default `1.2`).
    pub line_height_scale: f32,
    /// Active writing direction resolved for RTL/LTR text shaping.
    pub direction: UiLayoutDirection,
    /// Font asset/face key used by concrete shapers (`0` = default system UI font).
    pub font_id: u64,
}

impl<'a> UiTextMeasureRequest<'a> {
    /// Constructs a text measurement request with standard `1.2` line height and LTR direction.
    #[must_use]
    pub const fn new(text: &'a str, font_size: f32, max_width: Option<f32>) -> Self {
        Self {
            text,
            font_size,
            max_width,
            line_height_scale: 1.2,
            direction: UiLayoutDirection::Ltr,
            font_id: 0,
        }
    }
}

/// Measured dimensions returned by [`UiTextMeasurer::measure_text`].
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct UiMeasuredText {
    /// Tight rendered width in logical pixels.
    pub width: f32,
    /// Total wrapped block height in logical pixels.
    pub height: f32,
    /// Number of wrapped lines produced.
    pub line_count: u32,
    /// Baseline offset from the top of the first line in logical pixels.
    pub first_line_baseline: f32,
}

/// Headless text sizing abstraction injected into `taffy` intrinsic measure callbacks.
///
/// Unit tests inject deterministic mock measurers while runtime hosts provide shaped font
/// metrics so `ae_ui_core` remains completely independent of GPU/text rasterizer backends.
pub trait UiTextMeasurer {
    /// Measures the logical bounding box of `req` under its `max_width` wrapping constraint.
    fn measure_text(&self, req: &UiTextMeasureRequest<'_>) -> UiMeasuredText;
}

/// Deterministic fixed-advance monospace [`UiTextMeasurer`] for headless tests and fallbacks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonospaceMockTextMeasurer {
    /// Character advance width as a ratio of `font_size` (default `0.6`).
    pub advance_ratio: f32,
}

impl Default for MonospaceMockTextMeasurer {
    fn default() -> Self {
        Self { advance_ratio: 0.6 }
    }
}

impl UiTextMeasurer for MonospaceMockTextMeasurer {
    fn measure_text(&self, req: &UiTextMeasureRequest<'_>) -> UiMeasuredText {
        let font_size = if req.font_size.is_finite() && req.font_size > 0.0 {
            req.font_size
        } else {
            0.0
        };
        let line_scale = if req.line_height_scale.is_finite() && req.line_height_scale > 0.0 {
            req.line_height_scale
        } else {
            1.2
        };
        let ratio = if self.advance_ratio.is_finite() && self.advance_ratio > 0.0 {
            self.advance_ratio
        } else {
            0.6
        };
        let line_h = font_size * line_scale;
        let char_w = font_size * ratio;
        if req.text.is_empty() || font_size == 0.0 {
            return UiMeasuredText {
                width: 0.0,
                height: line_h,
                line_count: 1,
                first_line_baseline: font_size * 0.8,
            };
        }

        let max_cols = req
            .max_width
            .filter(|w| w.is_finite() && *w > 0.0 && char_w > 0.0)
            .map(|w| (w / char_w).floor().max(1.0) as usize);

        let mut lines: u32 = 0;
        let mut widest_cols: usize = 0;
        for raw_line in req.text.split('\n') {
            let count = raw_line.chars().count().max(1);
            match max_cols {
                Some(cap) => {
                    let wrapped = count.div_ceil(cap) as u32;
                    lines = lines.saturating_add(wrapped);
                    widest_cols = widest_cols.max(count.min(cap));
                }
                None => {
                    lines = lines.saturating_add(1);
                    widest_cols = widest_cols.max(count);
                }
            }
        }
        let lines = lines.max(1);
        UiMeasuredText {
            width: (widest_cols as f32) * char_w,
            height: (lines as f32) * line_h,
            line_count: lines,
            first_line_baseline: font_size * 0.8,
        }
    }
}

/// Platform-agnostic clipboard interface injected by `ae_runtime` / `ae_editor_app`.
///
/// Keeps `arboard` strictly outside `ae_ui_core` so headless server, Android, and CI tests
/// never touch OS display servers.
pub trait UiClipboard {
    /// Reads plain UTF-8 text from the active clipboard, returning `None` when empty or unavailable.
    fn get_text(&mut self) -> Option<String>;

    /// Writes plain UTF-8 text to the active clipboard, returning `true` on success.
    fn set_text(&mut self, text: &str) -> bool;
}

/// In-memory headless [`UiClipboard`] implementation for deterministic unit and replay tests.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryClipboard {
    contents: Option<String>,
}

impl UiClipboard for MemoryClipboard {
    fn get_text(&mut self) -> Option<String> {
        self.contents.clone()
    }

    fn set_text(&mut self, text: &str) -> bool {
        self.contents = Some(text.to_string());
        true
    }
}

/// Abstract audio and haptic UI interaction events emitted cleanly to platform hosts.
#[derive(Debug, Clone, PartialEq)]
pub enum UiFeedbackEvent {
    /// Requests UI interaction sound playback by semantic cue name or optional asset GUID.
    PlaySound {
        /// Optional audio asset override GUID.
        asset_guid: Option<AssetGuid>,
        /// Semantic cue identifier (e.g. `"ui.hover"`, `"ui.click"`, `"ui.error"`).
        cue: String,
        /// Linear gain in `[0.0, 1.0]`.
        volume: f32,
    },
    /// Requests controller or mobile haptic vibration feedback for a specific local player.
    HapticPulse {
        /// Local player slot index.
        player_index: u8,
        /// Normalized rumble/haptic intensity in `[0.0, 1.0]`.
        intensity: f32,
        /// Pulse duration in milliseconds.
        duration_ms: u32,
    },
}

/// Reusable bounded FIFO queue holding emitted [`UiFeedbackEvent`] entries for host draining.
#[derive(Debug, Clone, Default)]
pub struct UiFeedbackQueue {
    events: VecDeque<UiFeedbackEvent>,
}

impl UiFeedbackQueue {
    /// Creates an empty feedback queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Pushes a [`UiFeedbackEvent`] onto the back of the queue.
    pub fn push(&mut self, event: UiFeedbackEvent) {
        self.events.push_back(event);
    }

    /// Drains all queued feedback events in FIFO order.
    pub fn drain(&mut self) -> impl Iterator<Item = UiFeedbackEvent> + '_ {
        self.events.drain(..)
    }

    /// Returns the number of queued feedback events.
    #[must_use]
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// Returns `true` when no feedback events are pending.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_monospace_mock_text_measurer_wrapping_and_empty_inputs() {
        let measurer = MonospaceMockTextMeasurer::default();
        let empty = measurer.measure_text(&UiTextMeasureRequest::new("", 20.0, None));
        assert_eq!(empty.line_count, 1);
        assert_eq!(empty.width, 0.0);
        assert_eq!(empty.height, 24.0);

        // font_size = 10, char_w = 6.0; 10 chars with max_width = 25.0 => cap = 4 cols => ceil(10/4) = 3 lines
        let wrapped =
            measurer.measure_text(&UiTextMeasureRequest::new("0123456789", 10.0, Some(25.0)));
        assert_eq!(wrapped.line_count, 3);
        assert!((wrapped.width - 24.0).abs() < 1e-4);
        assert!((wrapped.height - 36.0).abs() < 1e-4);

        // Negative boundary: NaN font size does not propagate NaN
        let invalid =
            measurer.measure_text(&UiTextMeasureRequest::new("abc", f32::NAN, Some(f32::NAN)));
        assert!(invalid.width.is_finite() && invalid.height.is_finite());
    }

    #[test]
    fn test_memory_clipboard_and_feedback_queue_fifo() {
        let mut clip = MemoryClipboard::default();
        assert_eq!(clip.get_text(), None);
        assert!(clip.set_text("hello aeon"));
        assert_eq!(clip.get_text().as_deref(), Some("hello aeon"));

        let mut q = UiFeedbackQueue::new();
        q.push(UiFeedbackEvent::PlaySound {
            asset_guid: None,
            cue: "ui.click".to_string(),
            volume: 0.8,
        });
        q.push(UiFeedbackEvent::HapticPulse {
            player_index: 0,
            intensity: 0.5,
            duration_ms: 40,
        });
        let drained: Vec<_> = q.drain().collect();
        assert_eq!(drained.len(), 2);
        assert!(q.is_empty());
    }
}
