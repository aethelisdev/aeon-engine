// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Text section and measurement descriptors for typography rendering.

use irisui_core::{Color, Rect, TextAlign, TextWrap, UiLayer};
use std::borrow::Cow;

/// A descriptor containing text content, styling, color, and bounding constraints.
#[derive(Debug, Clone, PartialEq)]
pub struct TextSection<'a> {
    /// The string content to render.
    pub text: Cow<'a, str>,
    /// Font size in pixels.
    pub font_size: f32,
    /// Line height in pixels.
    pub line_height: f32,
    /// Foreground text color.
    pub color: Color,
    /// Horizontal text alignment.
    pub align: TextAlign,
    /// Text wrapping behavior mode.
    pub wrap: TextWrap,
    /// Bounding rectangle in screen-space coordinates where text should be placed.
    pub bounds: Rect,
    /// Optional scissor clipping rectangle in screen-space coordinates.
    pub clip_bounds: Option<Rect>,
    /// Stacking context layer determining rendering and occlusion priority.
    pub layer: UiLayer,
}

impl<'a> TextSection<'a> {
    /// Creates a new `TextSection` with default typography metrics on [`UiLayer::Content`].
    #[inline]
    pub fn new(text: impl Into<Cow<'a, str>>, bounds: Rect) -> Self {
        Self {
            text: text.into(),
            font_size: 14.0,
            line_height: 18.0,
            color: Color::WHITE,
            align: TextAlign::Left,
            wrap: TextWrap::Auto,
            bounds,
            clip_bounds: None,
            layer: UiLayer::Content,
        }
    }

    /// Sets the stacking context layer for this text section.
    #[inline]
    pub fn with_layer(mut self, layer: UiLayer) -> Self {
        self.layer = layer;
        self
    }

    /// Sets the font size and line height.
    #[inline]
    pub fn with_font_size(mut self, size: f32, line_height: f32) -> Self {
        self.font_size = size;
        self.line_height = line_height;
        self
    }

    /// Sets the text color.
    #[inline]
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Sets the text alignment.
    #[inline]
    pub fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Sets the text wrapping behavior mode.
    #[inline]
    pub fn with_wrap(mut self, wrap: TextWrap) -> Self {
        self.wrap = wrap;
        self
    }

    /// Sets the scissor clipping bounds.
    #[inline]
    pub fn with_clip(mut self, clip: Option<Rect>) -> Self {
        self.clip_bounds = clip;
        self
    }
}
