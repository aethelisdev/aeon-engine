// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Styling definition and Fluent builder API for UI nodes.

use crate::color::Color;
use crate::geometry::{Border, BoxShadow, CornerRadii, Insets, Size};

/// Flexbox layout direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexDirection {
    /// Items are placed horizontally from left to right.
    #[default]
    Row,
    /// Items are placed vertically from top to bottom.
    Column,
    /// Items are placed horizontally in reverse order.
    RowReverse,
    /// Items are placed vertically in reverse order.
    ColumnReverse,
}

/// Alignment along the cross axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignItems {
    /// Items are aligned to the start of the cross axis.
    FlexStart,
    /// Items are aligned to the end of the cross axis.
    FlexEnd,
    /// Items are centered along the cross axis.
    Center,
    /// Items are stretched to fill the cross axis.
    #[default]
    Stretch,
}

/// Alignment along the main axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JustifyContent {
    /// Items are packed toward the start of the main axis.
    #[default]
    FlexStart,
    /// Items are packed toward the end of the main axis.
    FlexEnd,
    /// Items are centered along the main axis.
    Center,
    /// Items are evenly distributed with equal space between them.
    SpaceBetween,
    /// Items are evenly distributed with equal space around them.
    SpaceAround,
    /// Items are evenly distributed with equal space between and on edges.
    SpaceEvenly,
}

/// Flexbox wrapping behavior across multiple lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexWrap {
    /// Items are placed in a single continuous line.
    #[default]
    NoWrap,
    /// Items wrap onto multiple lines along the cross axis.
    Wrap,
    /// Items wrap onto multiple lines in reverse order along the cross axis.
    WrapReverse,
}

/// Text horizontal alignment within its container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    /// Text is aligned to the left edge.
    #[default]
    Left,
    /// Text is centered horizontally within the available width.
    Center,
    /// Text is aligned to the right edge.
    Right,
}

/// Text wrapping behavior within a container or bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum TextWrap {
    /// Automatically wraps text at word boundaries if the bounding box height allows multiple lines
    /// (i.e. `bounds_height >= line_height * 1.4`), otherwise preserves single-line rendering.
    #[default]
    Auto,
    /// Disables text wrapping, rendering the text as a single unbroken line.
    None,
    /// Wraps text at word boundaries whenever it exceeds the available bounding width.
    Word,
}

/// Layout positioning method determining how a widget is placed within its container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Position {
    /// Positioned according to the normal flex flow of the parent.
    #[default]
    Relative,
    /// Positioned relative to containing bounds via inset offsets (`top`, `right`, `bottom`, `left`).
    Absolute,
}

/// Complete styling specification for a widget node.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Style {
    /// Background color of the widget.
    pub background_color: Color,
    /// Rounded corner radii for SDF rendering.
    pub corner_radii: CornerRadii,
    /// Border stroke thickness and color.
    pub border: Border,
    /// Drop shadow specification.
    pub box_shadow: Option<BoxShadow>,
    /// Optional background color applied when the widget is hovered.
    ///
    /// Evaluated dynamically by the render compiler without mutating node layout or requiring AST rebuilds.
    pub hover_background: Option<Color>,
    /// Optional border stroke applied when the widget is hovered.
    ///
    /// Evaluated dynamically by the render compiler without mutating node layout or requiring AST rebuilds.
    pub hover_border: Option<Border>,
    /// Optional background color applied when the widget holds keyboard input focus.
    ///
    /// Evaluated dynamically by the render compiler without mutating node layout or requiring AST rebuilds.
    pub focus_background: Option<Color>,
    /// Optional border stroke applied when the widget holds keyboard input focus.
    ///
    /// Evaluated dynamically by the render compiler without mutating node layout or requiring AST rebuilds.
    pub focus_border: Option<Border>,
    /// Inner padding insets.
    pub padding: Insets,
    /// Outer margin insets.
    pub margin: Insets,
    /// Explicit width constraint in pixels (if specified).
    pub width: Option<f32>,
    /// Explicit height constraint in pixels (if specified).
    pub height: Option<f32>,
    /// Minimum width constraint in pixels.
    pub min_width: Option<f32>,
    /// Minimum height constraint in pixels.
    pub min_height: Option<f32>,
    /// Maximum width constraint in pixels.
    pub max_width: Option<f32>,
    /// Maximum height constraint in pixels.
    pub max_height: Option<f32>,
    /// Direction of flex items.
    pub flex_direction: FlexDirection,
    /// Flexbox wrapping behavior across multiple lines.
    pub flex_wrap: FlexWrap,
    /// Space between flex children in pixels.
    pub gap: f32,
    /// Alignment of flex items along the cross axis.
    pub align_items: AlignItems,
    /// Justification of flex items along the main axis.
    pub justify_content: JustifyContent,
    /// Flex grow factor.
    pub flex_grow: f32,
    /// Flex shrink factor.
    pub flex_shrink: f32,
    /// Overall opacity multiplier in range `[0.0, 1.0]`.
    pub opacity: f32,
    /// Whether children exceeding this widget's bounds should be clipped.
    pub clip_children: bool,
    /// Layout positioning method (relative or absolute).
    pub position: Position,
    /// Top inset offset in logical points when absolutely positioned.
    pub inset_top: Option<f32>,
    /// Right inset offset in logical points when absolutely positioned.
    pub inset_right: Option<f32>,
    /// Bottom inset offset in logical points when absolutely positioned.
    pub inset_bottom: Option<f32>,
    /// Left inset offset in logical points when absolutely positioned.
    pub inset_left: Option<f32>,
    /// Vertical scroll offset in pixels applied to children during layout.
    pub scroll_offset_y: f32,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            background_color: Color::TRANSPARENT,
            corner_radii: CornerRadii::ZERO,
            border: Border::NONE,
            box_shadow: None,
            padding: Insets::ZERO,
            margin: Insets::ZERO,
            width: None,
            height: None,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            gap: 0.0,
            align_items: AlignItems::Stretch,
            justify_content: JustifyContent::FlexStart,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            opacity: 1.0,
            clip_children: false,
            position: Position::Relative,
            inset_top: None,
            inset_right: None,
            inset_bottom: None,
            inset_left: None,
            scroll_offset_y: 0.0,
            hover_background: None,
            hover_border: None,
            focus_background: None,
            focus_border: None,
        }
    }
}

impl Style {
    /// Creates a new default style.
    #[inline]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets the background color.
    #[inline]
    pub fn background(mut self, color: Color) -> Self {
        self.background_color = color;
        self
    }

    /// Sets uniform corner radii for all four corners.
    #[inline]
    pub fn border_radius(mut self, radius: f32) -> Self {
        self.corner_radii = CornerRadii::all(radius);
        self
    }

    /// Sets individual corner radii.
    #[inline]
    pub fn corner_radii(mut self, radii: CornerRadii) -> Self {
        self.corner_radii = radii;
        self
    }

    /// Sets uniform border width and color.
    #[inline]
    pub fn border(mut self, width: f32, color: Color) -> Self {
        self.border = Border::uniform(width, color);
        self
    }

    /// Sets drop shadow parameters.
    #[inline]
    pub fn box_shadow(mut self, offset_x: f32, offset_y: f32, blur: f32, color: Color) -> Self {
        self.box_shadow = Some(BoxShadow::new(offset_x, offset_y, blur, 0.0, color));
        self
    }

    /// Sets uniform inner padding.
    #[inline]
    pub fn padding(mut self, padding: f32) -> Self {
        self.padding = Insets::all(padding);
        self
    }

    /// Sets directional inner padding insets.
    #[inline]
    pub fn padding_insets(mut self, insets: Insets) -> Self {
        self.padding = insets;
        self
    }

    /// Sets uniform outer margin.
    #[inline]
    pub fn margin(mut self, margin: f32) -> Self {
        self.margin = Insets::all(margin);
        self
    }

    /// Sets directional outer margin insets.
    #[inline]
    pub fn margin_insets(mut self, insets: Insets) -> Self {
        self.margin = insets;
        self
    }

    /// Sets explicit fixed width in pixels.
    #[inline]
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets explicit fixed height in pixels.
    #[inline]
    pub fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// Sets minimum allowed width constraint in pixels.
    #[inline]
    #[must_use]
    pub fn min_width(mut self, min_width: f32) -> Self {
        self.min_width = Some(min_width);
        self
    }

    /// Sets minimum allowed height constraint in pixels.
    #[inline]
    #[must_use]
    pub fn min_height(mut self, min_height: f32) -> Self {
        self.min_height = Some(min_height);
        self
    }

    /// Sets maximum allowed width constraint in pixels.
    #[inline]
    pub fn max_width(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self
    }

    /// Sets maximum allowed height constraint in pixels.
    #[inline]
    pub fn max_height(mut self, max_height: f32) -> Self {
        self.max_height = Some(max_height);
        self
    }

    /// Sets explicit fixed size dimensions.
    #[inline]
    pub fn size(mut self, size: Size) -> Self {
        self.width = Some(size.width);
        self.height = Some(size.height);
        self
    }

    /// Sets layout direction to horizontal flex row.
    #[inline]
    pub fn flex_row(mut self) -> Self {
        self.flex_direction = FlexDirection::Row;
        self
    }

    /// Sets layout direction to vertical flex column.
    #[inline]
    pub fn flex_col(mut self) -> Self {
        self.flex_direction = FlexDirection::Column;
        self
    }

    /// Sets flex wrapping behavior across multiple lines.
    #[inline]
    pub fn flex_wrap(mut self, wrap: FlexWrap) -> Self {
        self.flex_wrap = wrap;
        self
    }

    /// Sets space between children in pixels.
    #[inline]
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Sets flex cross-axis alignment.
    #[inline]
    pub fn align_items(mut self, align: AlignItems) -> Self {
        self.align_items = align;
        self
    }

    /// Sets flex main-axis justification.
    #[inline]
    pub fn justify_content(mut self, justify: JustifyContent) -> Self {
        self.justify_content = justify;
        self
    }

    /// Sets the flex grow factor.
    #[inline]
    pub fn flex_grow(mut self, grow: f32) -> Self {
        self.flex_grow = grow;
        self
    }

    /// Sets the flex shrink factor.
    #[inline]
    pub fn flex_shrink(mut self, shrink: f32) -> Self {
        self.flex_shrink = shrink;
        self
    }

    /// Sets whether children exceeding bounds are clipped.
    #[inline]
    pub fn clip_children(mut self, clip: bool) -> Self {
        self.clip_children = clip;
        self
    }

    /// Sets overall opacity multiplier in `[0.0, 1.0]`.
    #[inline]
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity.clamp(0.0, 1.0);
        self
    }

    /// Sets positioning mode to absolute.
    #[inline]
    pub fn position_absolute(mut self) -> Self {
        self.position = Position::Absolute;
        self
    }

    /// Sets top offset in pixels for absolute positioning.
    #[inline]
    pub fn top(mut self, top: f32) -> Self {
        self.inset_top = Some(top);
        self
    }

    /// Sets right offset in pixels for absolute positioning.
    #[inline]
    pub fn right(mut self, right: f32) -> Self {
        self.inset_right = Some(right);
        self
    }

    /// Sets bottom offset in pixels for absolute positioning.
    #[inline]
    pub fn bottom(mut self, bottom: f32) -> Self {
        self.inset_bottom = Some(bottom);
        self
    }

    /// Sets left offset in pixels for absolute positioning.
    #[inline]
    pub fn left(mut self, left: f32) -> Self {
        self.inset_left = Some(left);
        self
    }

    /// Sets vertical scroll offset in pixels applied to inner children.
    #[must_use]
    #[inline]
    pub fn scroll_offset_y(mut self, offset: f32) -> Self {
        self.scroll_offset_y = offset;
        self
    }

    /// Sets the background color applied when the widget is hovered.
    ///
    /// Allows declarative specification of hover visuals that are evaluated directly
    /// by the retained render compiler without triggering widget hierarchy re-creation.
    #[must_use]
    #[inline]
    pub fn hover_background(mut self, color: Color) -> Self {
        self.hover_background = Some(color);
        self
    }

    /// Sets the uniform border stroke width and color applied when the widget is hovered.
    ///
    /// Allows declarative specification of hover outline highlights evaluated directly
    /// by the retained render compiler without triggering widget hierarchy re-creation.
    #[must_use]
    #[inline]
    pub fn hover_border(mut self, width: f32, color: Color) -> Self {
        self.hover_border = Some(Border::uniform(width, color));
        self
    }

    /// Sets explicit border specifications applied when the widget is hovered.
    ///
    /// Allows fine-grained per-side border definitions for hover states.
    #[must_use]
    #[inline]
    pub fn hover_border_spec(mut self, border: Border) -> Self {
        self.hover_border = Some(border);
        self
    }

    /// Sets the background color applied when the widget holds keyboard input focus.
    ///
    /// Allows declarative specification of focus visuals evaluated directly
    /// by the retained render compiler without triggering widget hierarchy re-creation.
    #[must_use]
    #[inline]
    pub fn focus_background(mut self, color: Color) -> Self {
        self.focus_background = Some(color);
        self
    }

    /// Sets the uniform border stroke width and color applied when the widget holds keyboard input focus.
    ///
    /// Allows declarative specification of focus outline highlights evaluated directly
    /// by the retained render compiler without triggering widget hierarchy re-creation.
    #[must_use]
    #[inline]
    pub fn focus_border(mut self, width: f32, color: Color) -> Self {
        self.focus_border = Some(Border::uniform(width, color));
        self
    }

    /// Sets explicit border specifications applied when the widget holds keyboard input focus.
    ///
    /// Allows fine-grained per-side border definitions for focus states.
    #[must_use]
    #[inline]
    pub fn focus_border_spec(mut self, border: Border) -> Self {
        self.focus_border = Some(border);
        self
    }
}

impl From<Color> for Style {
    /// Constructs a default [`Style`] populated with the specified solid background color.
    ///
    /// Enables ergonomic passing of raw [`Color`] values into container and panel builders
    /// that accept `impl Into<Style>`.
    #[inline]
    fn from(color: Color) -> Self {
        Self::new().background(color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_style_hover_properties() {
        let style = Style::new()
            .background(Color::BLACK)
            .hover_background(Color::RED)
            .hover_border(2.0, Color::GREEN);

        assert_eq!(style.background_color, Color::BLACK);
        assert_eq!(style.hover_background, Some(Color::RED));
        assert_eq!(style.hover_border, Some(Border::uniform(2.0, Color::GREEN)));
    }

    #[test]
    fn test_style_focus_properties() {
        let style = Style::new()
            .background(Color::BLACK)
            .focus_background(Color::BLUE)
            .focus_border(1.5, Color::CYAN);

        assert_eq!(style.background_color, Color::BLACK);
        assert_eq!(style.focus_background, Some(Color::BLUE));
        assert_eq!(style.focus_border, Some(Border::uniform(1.5, Color::CYAN)));
    }
}
