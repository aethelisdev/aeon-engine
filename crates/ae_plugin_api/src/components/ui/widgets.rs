// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular UI widget data components (`UiPanel`, `UiText`, `UiProgressBar`, `UiButton`,
//! `UiImage`, `UiSlider`, `UiCheckbox`, `UiTextInput`, `UiLayoutGroup`) and enum options.

use serde::{Deserialize, Serialize};

/// Texture image slicing and scaling modes for 2D UI elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiSliceMode {
    /// Stretches image to fill the element bounds.
    #[default]
    Stretch,
    /// Preserves texture aspect ratio fitted inside element bounds.
    Fit,
    /// Scales corners unstretched while stretching edges and center.
    NineSlice,
    /// Repeats texture tiles across the element bounds.
    Tile,
    /// Analytical radial 360-degree wedge sweep using `slice_border[0]` as normalized fill fraction
    /// (`[0.0, 1.0]`; `<= 0.0` defaults to `1.0`), `slice_border[1]` as origin (`0..=3` =
    /// Top/Right/Bottom/Left), and `slice_border[2] > 0.5` for counter-clockwise sweep.
    Radial360,
}

/// Horizontal text alignment options for typography labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiTextAlignment {
    /// Aligns glyphs flush with the left edge.
    #[default]
    Left,
    /// Centers glyphs horizontally within bounds.
    Center,
    /// Aligns glyphs flush with the right edge.
    Right,
}

/// Layout flow direction for auto-arranging child UI elements inside [`UiLayoutGroup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiLayoutType {
    /// Single-row horizontal flow.
    #[default]
    Horizontal,
    /// Single-column vertical flow.
    Vertical,
    /// Multi-cell uniform grid flow.
    Grid,
}

/// Panel container component providing styled background box and border framing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiPanel {
    /// Linear RGBA panel fill color.
    pub background_color: [f32; 4],
    /// Linear RGBA border stroke color.
    pub border_color: [f32; 4],
    /// Border thickness in logical pixels.
    pub border_width: f32,
    /// Corner radius in logical pixels.
    pub corner_radius: f32,
}

impl Default for UiPanel {
    fn default() -> Self {
        Self {
            background_color: [0.08, 0.10, 0.14, 0.85],
            border_color: [0.25, 0.35, 0.45, 0.80],
            border_width: 1.0,
            corner_radius: 4.0,
        }
    }
}

/// Typographic outline, drop-shadow geometry, and MSDF underlay glow parameters for [`UiText`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiTextEffects {
    /// Linear RGBA outline stroke color (`outline_color[3] > 0.0` and `outline_width > 0.0`).
    #[serde(default)]
    pub outline_color: [f32; 4],
    /// Outline stroke width in logical pixels (`0.0` disables outline).
    #[serde(default)]
    pub outline_width: f32,
    /// Horizontal and vertical offset `[dx, dy]` in logical pixels for [`UiText::shadow_color`].
    #[serde(default = "default_shadow_offset")]
    pub shadow_offset: [f32; 2],
    /// Edge softness factor in logical screen pixels for MSDF drop-shadow rendering.
    #[serde(default = "default_shadow_softness")]
    pub shadow_softness: f32,
    /// Optional RGBA color for soft dilated SDF underlay / glow behind glyphs.
    #[serde(default)]
    pub underlay_color: [f32; 4],
    /// Horizontal and vertical offset `[dx, dy]` in logical pixels for underlay rendering.
    #[serde(default)]
    pub underlay_offset: [f32; 2],
    /// Normalized signed-distance dilation (`0.0..=0.45`) expanding the underlay silhouette.
    #[serde(default)]
    pub underlay_dilate: f32,
    /// Softness radius in screen pixels feathering the underlay silhouette edges.
    #[serde(default)]
    pub underlay_softness: f32,
}

const fn default_shadow_offset() -> [f32; 2] {
    [1.5, 1.5]
}

const fn default_shadow_softness() -> f32 {
    0.5
}

impl Default for UiTextEffects {
    fn default() -> Self {
        Self {
            outline_color: [0.0, 0.0, 0.0, 0.0],
            outline_width: 0.0,
            shadow_offset: default_shadow_offset(),
            shadow_softness: default_shadow_softness(),
            underlay_color: [0.0, 0.0, 0.0, 0.0],
            underlay_offset: [0.0, 0.0],
            underlay_dilate: 0.0,
            underlay_softness: 0.0,
        }
    }
}

impl UiTextEffects {
    /// Returns `true` when all effect fields equal their [`Default`] configuration.
    #[must_use]
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Returns `true` when any effect requires MSDF distance-field rendering (`outline` or `underlay`).
    #[must_use]
    pub fn requires_msdf(&self) -> bool {
        (self.outline_width > 0.0 && self.outline_color[3] > 0.0005)
            || (self.underlay_color[3] > 0.0005
                && (self.underlay_dilate > 0.0 || self.underlay_softness > 0.0))
    }
}

/// Text label component rendered on a UI element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiText {
    /// Rendered UTF-8 label string.
    pub text: String,
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Linear RGBA text color.
    pub color: [f32; 4],
    /// Horizontal alignment mode.
    pub alignment: UiTextAlignment,
    /// Optional drop-shadow RGBA color.
    pub shadow_color: Option<[f32; 4]>,
    /// Extended outline, shadow offset/softness, and MSDF underlay effects.
    #[serde(default)]
    pub effects: UiTextEffects,
    /// Enables markup-safe 1.5x Pseudo-Localization expansion for overflow verification.
    #[serde(default)]
    pub pseudo_localization: bool,
}

impl Default for UiText {
    fn default() -> Self {
        Self {
            text: "Text Label".to_string(),
            font_size: 14.0,
            color: [1.0, 1.0, 1.0, 1.0],
            alignment: UiTextAlignment::Left,
            shadow_color: Some([0.0, 0.0, 0.0, 0.6]),
            effects: UiTextEffects::default(),
            pseudo_localization: false,
        }
    }
}

impl UiText {
    /// Creates a new text label with specified string and font size.
    pub fn new(text: impl Into<String>, font_size: f32) -> Self {
        Self {
            text: text.into(),
            font_size,
            color: [1.0, 1.0, 1.0, 1.0],
            alignment: UiTextAlignment::Left,
            shadow_color: Some([0.0, 0.0, 0.0, 0.6]),
            effects: UiTextEffects::default(),
            pseudo_localization: false,
        }
    }

    /// Builder method to specify text RGBA color.
    #[must_use]
    pub fn with_color(mut self, color: [f32; 4]) -> Self {
        self.color = color;
        self
    }

    /// Builder method to specify text alignment.
    #[must_use]
    pub fn with_alignment(mut self, alignment: UiTextAlignment) -> Self {
        self.alignment = alignment;
        self
    }

    /// Builder method to specify typographic outline, shadow, and underlay effects.
    #[must_use]
    pub const fn with_effects(mut self, effects: UiTextEffects) -> Self {
        self.effects = effects;
        self
    }
}

/// Progress bar component for meters and numeric gauge indicators.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiProgressBar {
    /// Minimum lower value bound.
    pub min: f32,
    /// Maximum upper value bound.
    pub max: f32,
    /// Current meter value within `[min, max]`.
    pub value: f32,
    /// Linear RGBA filled bar color.
    pub fill_color: [f32; 4],
    /// Linear RGBA background track color.
    pub background_color: [f32; 4],
    /// Linear RGBA border color.
    pub border_color: [f32; 4],
    /// Corner radius in logical pixels.
    pub corner_radius: f32,
}

impl Default for UiProgressBar {
    fn default() -> Self {
        Self {
            min: 0.0,
            max: 100.0,
            value: 65.0,
            fill_color: [0.15, 0.55, 0.95, 1.0],
            background_color: [0.08, 0.10, 0.14, 0.85],
            border_color: [0.25, 0.35, 0.45, 0.8],
            corner_radius: 4.0,
        }
    }
}

impl UiProgressBar {
    /// Computes the normalized fill percentage in range `[0.0, 1.0]`.
    #[inline]
    #[must_use]
    pub fn fraction(self) -> f32 {
        let range = self.max - self.min;
        if range.abs() < 1e-4 {
            0.0
        } else {
            ((self.value - self.min) / range).clamp(0.0, 1.0)
        }
    }
}

/// Interactive button component with multi-state visual feedback.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiButton {
    /// Display caption text.
    pub text: String,
    /// Resting RGBA background color.
    pub normal_color: [f32; 4],
    /// Hovered RGBA background color.
    pub hover_color: [f32; 4],
    /// Pressed RGBA background color.
    pub pressed_color: [f32; 4],
    /// Disabled RGBA background color.
    pub disabled_color: [f32; 4],
    /// Whether the button accepts interactions.
    pub is_enabled: bool,
}

impl Default for UiButton {
    fn default() -> Self {
        Self {
            text: "Button".to_string(),
            normal_color: [0.18, 0.22, 0.28, 1.0],
            hover_color: [0.26, 0.34, 0.44, 1.0],
            pressed_color: [0.12, 0.15, 0.20, 1.0],
            disabled_color: [0.10, 0.10, 0.12, 0.50],
            is_enabled: true,
        }
    }
}

impl UiButton {
    /// Creates a new button with specified label and default styling.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            ..Default::default()
        }
    }
}

/// Image / icon display component supporting custom sprites and 9-slice frames.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiImage {
    /// Optional runtime texture asset handle ID.
    pub sprite_id: Option<u64>,
    /// Linear RGBA tint color multiplier.
    pub tint: [f32; 4],
    /// Normalized `[u0, v0, u1, v1]` sampling coordinates.
    pub uv_rect: [f32; 4],
    /// Scaling / slicing behavior when rendered inside target bounds.
    pub slice_mode: UiSliceMode,
    /// Texture-pixel 9-slice border thicknesses `[left, top, right, bottom]` used when
    /// [`Self::slice_mode`] is [`UiSliceMode::NineSlice`].
    #[serde(default)]
    pub slice_border: [f32; 4],
}

impl Default for UiImage {
    fn default() -> Self {
        Self {
            sprite_id: None,
            tint: [1.0, 1.0, 1.0, 1.0],
            uv_rect: [0.0, 0.0, 1.0, 1.0],
            slice_mode: UiSliceMode::Stretch,
            slice_border: [0.0; 4],
        }
    }
}

/// Numerical slider component for scalar range controls.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiSlider {
    /// Minimum slider value.
    pub min: f32,
    /// Maximum slider value.
    pub max: f32,
    /// Current slider value.
    pub value: f32,
    /// Linear RGBA track color.
    pub track_color: [f32; 4],
    /// Linear RGBA handle/thumb color.
    pub thumb_color: [f32; 4],
    /// Optional discrete step increment.
    pub step: Option<f32>,
    /// Whether the slider accepts pointer, keyboard, and gamepad input.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiSlider {
    fn default() -> Self {
        Self {
            min: 0.0,
            max: 1.0,
            value: 0.5,
            track_color: [0.15, 0.18, 0.24, 1.0],
            thumb_color: [0.35, 0.65, 0.95, 1.0],
            step: None,
            is_enabled: true,
        }
    }
}

/// Boolean toggle checkbox component for settings and options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiCheckbox {
    /// Checked state.
    pub is_checked: bool,
    /// Accompanying caption label.
    pub label: String,
    /// Unchecked box background RGBA color.
    pub box_color: [f32; 4],
    /// Checked indicator RGBA color.
    pub check_color: [f32; 4],
    /// Whether the checkbox accepts pointer, keyboard, and gamepad toggling.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiCheckbox {
    fn default() -> Self {
        Self {
            is_checked: false,
            label: "Option".to_string(),
            box_color: [0.15, 0.18, 0.24, 1.0],
            check_color: [0.25, 0.85, 0.45, 1.0],
            is_enabled: true,
        }
    }
}

/// Interactive text input field supporting password masking, multiline word wrap, and read-only mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTextInput {
    /// Current editable string buffer.
    pub text: String,
    /// Placeholder text displayed while empty.
    pub placeholder: String,
    /// Optional character count upper cap.
    pub max_length: Option<usize>,
    /// Active text caret focus state.
    pub is_focused: bool,
    /// Masks rendered text with [`Self::password_mask_char`] and blocks clipboard Copy/Cut.
    #[serde(default)]
    pub is_password: bool,
    /// Mask character rendered when [`Self::is_password`] is `true` (default `'•'`).
    #[serde(default = "default_password_mask")]
    pub password_mask_char: char,
    /// Enables multi-line editing (`\n`) instead of single-line submission.
    #[serde(default)]
    pub multiline: bool,
    /// Wraps rendered/measured lines to container width during layout calculation.
    #[serde(default)]
    pub word_wrap: bool,
    /// Allows caret movement and copying (unless `is_password`) while blocking mutations.
    #[serde(default)]
    pub read_only: bool,
    /// Whether the text field accepts focus and keyboard/IME input.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
    /// Font size in logical pixels for layout measurement and rendering.
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    /// Linear RGBA input text color.
    #[serde(default = "default_white_rgba")]
    pub text_color: [f32; 4],
    /// Linear RGBA background fill color.
    #[serde(default = "default_input_bg_rgba")]
    pub background_color: [f32; 4],
    /// Linear RGBA border stroke color.
    #[serde(default = "default_input_border_rgba")]
    pub border_color: [f32; 4],
}

impl Default for UiTextInput {
    fn default() -> Self {
        Self {
            text: String::new(),
            placeholder: "Enter text...".to_string(),
            max_length: Some(64),
            is_focused: false,
            is_password: false,
            password_mask_char: default_password_mask(),
            multiline: false,
            word_wrap: false,
            read_only: false,
            is_enabled: true,
            font_size: default_font_size(),
            text_color: default_white_rgba(),
            background_color: default_input_bg_rgba(),
            border_color: default_input_border_rgba(),
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_password_mask() -> char {
    '•'
}

const fn default_font_size() -> f32 {
    14.0
}

const fn default_white_rgba() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

const fn default_input_bg_rgba() -> [f32; 4] {
    [0.10, 0.12, 0.17, 1.0]
}

const fn default_input_border_rgba() -> [f32; 4] {
    [0.25, 0.35, 0.45, 0.90]
}

/// Auto-layout group component for arranging child UI widgets in flow rows, columns, or grids.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiLayoutGroup {
    /// Flow axis / grid mode.
    pub layout_type: UiLayoutType,
    /// Gap in logical pixels between consecutive flow children.
    pub spacing: f32,
    /// Container inner padding `[left, top, right, bottom]` in logical pixels.
    pub padding: [f32; 4],
}

impl Default for UiLayoutGroup {
    fn default() -> Self {
        Self {
            layout_type: UiLayoutType::Vertical,
            spacing: 8.0,
            padding: [8.0, 8.0, 8.0, 8.0],
        }
    }
}
