// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Individual widget node representations stored within the generational arena.

use crate::color::Color;
use crate::dirty::DirtyFlags;
use crate::geometry::{Point, Rect, Size};
use crate::id::WidgetId;
use crate::style::{Style, TextAlign, TextWrap};

/// Type-safe host identifier for externally managed 2D textures (e.g. 3D Viewport render target).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ExternalTextureId(pub u64);

/// Compositing mode determining how a node's external texture interacts with cached static UI passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExternalTextureComposite {
    /// Punches an `alpha = 0` window into offscreen static UI caches so host-updated render
    /// targets (such as a 3D viewport) remain visible underneath transparent UI overlays.
    #[default]
    Cutout,
    /// Composites with straight-alpha blending in exact Z-order over prior UI quads without
    /// punching a cutout hole into cached static layers (e.g. sprite and icon previews).
    AlphaOver,
}

/// Semantic functional role of a UI node for layout, rendering, and occlusion management.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WidgetRole {
    /// Default general-purpose container or leaf widget.
    #[default]
    Default,
    /// Thin visual divider separator.
    Separator,
    /// Small icon indicator inside a dropdown item.
    DropdownIcon,
    /// Keyboard shortcut text label inside a dropdown item.
    DropdownShortcut,
    /// Main text label inside a dropdown item.
    DropdownLabel,
    /// Clickable menu or dropdown row item.
    DropdownItem,
    /// Floating popup or dropdown menu container.
    DropdownPopup,
    /// Modal dialog card or window (e.g. Preferences, About, Asset Preview).
    ModalWindow,
    /// Draggable modal window header or title bar strip.
    ModalTitlebar,
    /// Floating draggable tool window.
    FloatingWindow,
    /// Draggable floating tool window header or title bar strip.
    FloatingTitlebar,
    /// Canvas for drawing real-time audio or profiler oscilloscope curves.
    OscilloscopeCanvas,
    /// High-frequency immediate canvas surface rendering volatile primitives (graphs, waves, timelines).
    ImmediateCanvas,
    /// Clickable menu bar header button (e.g. File, Edit, View, Window, Help).
    MenuBarItem,
    /// General-purpose clickable push button or action control.
    Button,
    /// Single-line or multi-line text input field.
    TextInput,
    /// Number scrub or drag input pill box control.
    NumericInput,
    /// Toggleable checkbox control.
    Checkbox,
    /// Color preview swatch or palette picker box.
    ColorSwatch,
    /// Interactive 2D saturation-value box or vertical hue spectrum area for color picking.
    ColorPickerArea,
    /// Docking panel tab header button.
    DockTab,
    /// Docking panel horizontal splitter divider line.
    DockSplitterHorizontal,
    /// Docking panel vertical splitter divider line.
    DockSplitterVertical,
    /// Visual progress bar or activity indicator container.
    ProgressBar,
    /// Small leading or trailing icon glyph inside a text input field (e.g. search magnifying glass).
    TextInputIcon,
    /// Animated blinking vertical caret cursor indicator inside an active text input field.
    TextInputCaret,
    /// Scroll area clipped viewport container holding scrollable child nodes.
    ScrollAreaViewport,
    /// Interactive 2D pan-and-zoom viewport container capturing wheel zoom and middle-drag panning.
    PanZoomViewport,
    /// Dedicated container accepting operating system external file drag-and-drop gestures.
    DropTarget,
    /// Vertical or horizontal scrollbar track background line.
    ScrollBarTrack,
    /// Draggable vertical or horizontal scrollbar thumb handle indicator.
    ScrollBarThumb,
    /// Floating transient indicator or hint balloon elevated to topmost Z-index.
    Tooltip,
}

/// Canonical hardware mouse cursor shapes supported across the Iris UI ecosystem.
///
/// Abstracted from host windowing crates to preserve `irisui-core`'s zero-dependency architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum WidgetCursor {
    /// Default context-independent arrow pointer.
    #[default]
    Default,
    /// Hand pointer indicating a clickable link, button, tab, or interactive item.
    Pointer,
    /// I-beam insertion cursor indicating selectable or editable text fields.
    Text,
    /// Precision crosshair cursor used in 2D canvases, color spectrums, and fine pickers.
    Crosshair,
    /// Open hand cursor indicating a draggable canvas, pan surface, or 3D orbit viewport.
    Grab,
    /// Closed gripping hand indicating an active dragging operation.
    Grabbing,
    /// Horizontal column resize cursor (left/right arrows) for splitters and sidebars.
    ColResize,
    /// Vertical row resize cursor (up/down arrows) for splitters and bottom trays.
    RowResize,
    /// East-west bidirectional resize/scrub cursor for numeric drag fields.
    EwResize,
    /// North-south bidirectional resize/scrub cursor for vertical sliders.
    NsResize,
    /// Diagonal resize cursor (Northeast-Southwest) for window corners.
    NeswResize,
    /// Diagonal resize cursor (Northwest-Southeast) for window corners.
    NwseResize,
    /// Prohibited action cursor indicating invalid drop zone or disabled action.
    NotAllowed,
}

/// Explicit rendering and interaction stacking layer (stacking context) in the UI hierarchy.
///
/// Higher layers are drawn on top of lower layers and receive pointer interactions first.
/// Furthermore, opaque containers in higher layers automatically occlude content and text
/// located on lower layers, preventing visual bleeding and unwanted click-throughs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub enum UiLayer {
    /// Background layer for canvases, grids, and desktop wallpaper beneath all content.
    Background = 0,
    /// Standard primary UI content layer for docked panels, toolbars, buttons, and inputs.
    #[default]
    Content = 1,
    /// Floating tool windows, detached inspector palettes, and auxiliary tool dialogs.
    Floating = 2,
    /// Modal dialog windows and critical prompts that capture focus and occlude background interaction.
    Modal = 3,
    /// Floating popup elements, dropdown menus, context menus, and combo-box flyouts.
    Popup = 4,
    /// Top-most transient indicators, tooltips, drag badges, and cursor overlays.
    Tooltip = 5,
}

impl UiLayer {
    /// Returns the zero-based index of this layer, matching its numerical order (0 to 5).
    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    /// All layers in order from lowest (Background) to highest (Tooltip).
    pub const ALL: [UiLayer; 6] = [
        UiLayer::Background,
        UiLayer::Content,
        UiLayer::Floating,
        UiLayer::Modal,
        UiLayer::Popup,
        UiLayer::Tooltip,
    ];
}

impl WidgetRole {
    /// Returns the recommended default stacking layer for this widget role.
    #[inline]
    pub const fn default_layer(&self) -> UiLayer {
        match self {
            WidgetRole::Default
            | WidgetRole::Separator
            | WidgetRole::OscilloscopeCanvas
            | WidgetRole::ImmediateCanvas
            | WidgetRole::MenuBarItem
            | WidgetRole::Button
            | WidgetRole::TextInput
            | WidgetRole::NumericInput
            | WidgetRole::Checkbox
            | WidgetRole::ColorSwatch
            | WidgetRole::DockTab
            | WidgetRole::DockSplitterHorizontal
            | WidgetRole::DockSplitterVertical
            | WidgetRole::ProgressBar
            | WidgetRole::TextInputIcon
            | WidgetRole::TextInputCaret
            | WidgetRole::ScrollAreaViewport
            | WidgetRole::PanZoomViewport
            | WidgetRole::DropTarget
            | WidgetRole::ScrollBarTrack
            | WidgetRole::ScrollBarThumb
            | WidgetRole::ColorPickerArea => UiLayer::Content,
            WidgetRole::FloatingWindow | WidgetRole::FloatingTitlebar => UiLayer::Floating,
            WidgetRole::ModalWindow | WidgetRole::ModalTitlebar => UiLayer::Modal,
            WidgetRole::DropdownPopup
            | WidgetRole::DropdownItem
            | WidgetRole::DropdownIcon
            | WidgetRole::DropdownShortcut
            | WidgetRole::DropdownLabel => UiLayer::Popup,
            WidgetRole::Tooltip => UiLayer::Tooltip,
        }
    }

    /// Returns the recommended default hardware cursor shape for this widget role, if any.
    #[inline]
    pub const fn default_cursor(&self) -> Option<WidgetCursor> {
        match self {
            WidgetRole::Button
            | WidgetRole::MenuBarItem
            | WidgetRole::DropdownItem
            | WidgetRole::Checkbox
            | WidgetRole::ColorSwatch
            | WidgetRole::DockTab => Some(WidgetCursor::Pointer),
            WidgetRole::TextInput => Some(WidgetCursor::Text),
            WidgetRole::NumericInput => None,
            WidgetRole::ColorPickerArea => Some(WidgetCursor::Crosshair),
            WidgetRole::DockSplitterHorizontal => Some(WidgetCursor::ColResize),
            WidgetRole::DockSplitterVertical => Some(WidgetCursor::RowResize),
            _ => None,
        }
    }

    /// Returns `true` if this role represents an intrinsically interactive control capable of consuming pointer clicks.
    ///
    /// Passive background containers, layout flexboxes, and non-actionable decoration elements return `false`
    /// to ensure unhandled pointer interactions fall through cleanly to underlying layers or 3D viewports.
    #[inline]
    pub const fn is_interactive(&self) -> bool {
        matches!(
            self,
            WidgetRole::Button
                | WidgetRole::MenuBarItem
                | WidgetRole::DropdownItem
                | WidgetRole::Checkbox
                | WidgetRole::TextInput
                | WidgetRole::NumericInput
                | WidgetRole::ColorSwatch
                | WidgetRole::ColorPickerArea
                | WidgetRole::PanZoomViewport
                | WidgetRole::DropTarget
                | WidgetRole::DockTab
                | WidgetRole::DockSplitterHorizontal
                | WidgetRole::DockSplitterVertical
                | WidgetRole::ScrollBarThumb
                | WidgetRole::ScrollBarTrack
                | WidgetRole::ModalWindow
                | WidgetRole::ModalTitlebar
                | WidgetRole::FloatingWindow
                | WidgetRole::FloatingTitlebar
        )
    }
}

/// A single node in the Retained-Mode UI tree stored in the central arena.
///
/// Each node holds hierarchical relationships (parent and children references via `WidgetId`),
/// current style parameters, fine-grained dirty flags, cached layout coordinates, and optional text payload.
#[derive(Debug, Clone)]
pub struct WidgetNode {
    /// The unique generational key of this node.
    pub id: WidgetId,
    /// Optional parent node key. `None` if this is the root node or a detached branch.
    pub parent: Option<WidgetId>,
    /// Ordered list of child node keys.
    pub children: Vec<WidgetId>,
    /// Visual and layout styling attributes.
    pub style: Style,
    /// Dirty tracking flags for selective recomputation.
    pub dirty: DirtyFlags,
    /// Cached absolute layout bounding rectangle in screen-space pixels.
    pub computed_rect: Rect,
    /// Intrinsic content size (e.g. measured text dimensions or image resolution).
    pub content_size: Size,
    /// Optional text payload displayed by this node.
    pub text: Option<String>,
    /// Optional texture UV coordinate rectangle `[min_u, min_v, max_u, max_v]` for icon/image rendering.
    pub texture_uv: Option<[f32; 4]>,
    /// Optional tint color multiplier for textured quad rendering.
    pub texture_tint: Option<Color>,
    /// Optional external texture identifier for drawing host-owned 2D images (e.g. Viewport RTT).
    pub external_texture: Option<ExternalTextureId>,
    /// Compositing mode used for `external_texture` during offscreen static UI caching.
    pub external_texture_composite: ExternalTextureComposite,
    /// Font size in pixels.
    pub font_size: f32,
    /// Line height in pixels.
    pub line_height: f32,
    /// Text RGBA foreground color.
    pub text_color: Color,
    /// Optional text RGBA foreground color applied dynamically when hovered.
    pub hover_text_color: Option<Color>,
    /// Optional text RGBA foreground color applied dynamically when focused.
    pub focus_text_color: Option<Color>,
    /// Optional texture tint multiplier applied dynamically when hovered.
    pub hover_texture_tint: Option<Color>,
    /// Text alignment.
    pub text_align: TextAlign,
    /// Text wrapping configuration mode.
    pub text_wrap: TextWrap,
    /// Whether this node and its subtree are visible.
    pub visible: bool,
    /// Whether this node can receive mouse and keyboard interaction events.
    pub interactive: bool,
    /// Semantic functional role for layout, rendering, and occlusion management.
    pub role: WidgetRole,
    /// Explicit stacking layer for Z-ordering, occlusion culling, and hit-test priority.
    pub layer: UiLayer,
    /// Optional hardware mouse cursor override when hovered over this node.
    pub cursor: Option<WidgetCursor>,
    /// User-defined numeric tag or action identifier associated with this node (e.g. dropdown item index).
    pub tag: u64,
    /// Optional debug name for inspection and profiling.
    pub name: Option<String>,
    /// Coordinate origin mode applied to [`CanvasPrimitive`](crate::canvas::CanvasPrimitive) items
    /// attached to this node during rendering.
    pub canvas_origin: crate::canvas::CanvasOrigin,
    /// Whether this node acts as an invalidation boundary for layout and dirty propagation.
    ///
    /// When a child node is marked dirty, upward propagation halts at the first ancestor where
    /// `is_boundary == true`, marking that boundary node and recording it in `UiTree::dirty_boundaries`.
    /// This allows partial sub-tree layout recalculation without invalidating the root tree.
    pub is_boundary: bool,
}

impl WidgetNode {
    /// Default standard font size in pixels.
    pub const DEFAULT_FONT_SIZE: f32 = 14.0;
    /// Default standard line height in pixels.
    pub const DEFAULT_LINE_HEIGHT: f32 = 18.0;

    /// Creates a new `WidgetNode` with default properties and full dirty flags.
    #[inline]
    pub fn new(id: WidgetId) -> Self {
        Self {
            id,
            parent: None,
            children: Vec::new(),
            style: Style::default(),
            dirty: DirtyFlags::ALL,
            computed_rect: Rect::ZERO,
            content_size: Size::ZERO,
            text: None,
            texture_uv: None,
            texture_tint: None,
            external_texture: None,
            external_texture_composite: ExternalTextureComposite::Cutout,
            font_size: Self::DEFAULT_FONT_SIZE,
            line_height: Self::DEFAULT_LINE_HEIGHT,
            text_color: Color::WHITE,
            hover_text_color: None,
            focus_text_color: None,
            hover_texture_tint: None,
            text_align: TextAlign::Left,
            text_wrap: TextWrap::Auto,
            visible: true,
            interactive: true,
            role: WidgetRole::Default,
            layer: UiLayer::Content,
            cursor: None,
            tag: 0,
            name: None,
            canvas_origin: crate::canvas::CanvasOrigin::Screen,
            is_boundary: false,
        }
    }

    /// Sets whether this node acts as an invalidation boundary in a fluent builder style.
    #[inline]
    pub fn with_boundary(mut self, is_boundary: bool) -> Self {
        self.is_boundary = is_boundary;
        self
    }

    /// Sets whether this node acts as an invalidation boundary.
    #[inline]
    pub fn set_boundary(&mut self, is_boundary: bool) {
        self.is_boundary = is_boundary;
    }

    /// Returns `true` if this node acts as an invalidation boundary.
    #[inline]
    pub const fn is_boundary(&self) -> bool {
        self.is_boundary
    }

    /// Sets the text wrapping configuration mode in a fluent builder style.
    #[inline]
    pub fn with_text_wrap(mut self, wrap: TextWrap) -> Self {
        self.text_wrap = wrap;
        self
    }

    /// Sets the hardware cursor shape override for this node in a fluent builder style.
    #[inline]
    pub fn with_cursor(mut self, cursor: WidgetCursor) -> Self {
        self.cursor = Some(cursor);
        self
    }

    /// Sets the hardware cursor shape override for this node.
    #[inline]
    pub fn set_cursor(&mut self, cursor: WidgetCursor) {
        self.cursor = Some(cursor);
    }

    /// Sets the text wrapping configuration mode on this node.
    #[inline]
    pub fn set_text_wrap(&mut self, wrap: TextWrap) {
        if self.text_wrap != wrap {
            self.text_wrap = wrap;
            self.dirty |= DirtyFlags::TEXT | DirtyFlags::LAYOUT | DirtyFlags::PAINT;
        }
    }

    /// Sets the user-defined numeric tag or action identifier in a fluent builder style.
    #[inline]
    pub fn with_tag(mut self, tag: u64) -> Self {
        self.tag = tag;
        self
    }

    /// Sets the user-defined numeric tag or action identifier on this node.
    #[inline]
    pub fn set_tag(&mut self, tag: u64) {
        self.tag = tag;
    }

    /// Sets the semantic functional role of the node, automatically updating the stacking layer if default.
    #[inline]
    pub fn with_role(mut self, role: WidgetRole) -> Self {
        self.role = role;
        if self.layer == UiLayer::Content {
            self.layer = role.default_layer();
        }
        self
    }

    /// Sets the semantic functional role on an existing mutable reference, automatically updating layer if default.
    #[inline]
    pub fn set_role(&mut self, role: WidgetRole) -> &mut Self {
        self.role = role;
        if self.layer == UiLayer::Content {
            self.layer = role.default_layer();
        }
        self
    }

    /// Sets the explicit stacking layer of the node (builder style).
    #[inline]
    pub fn with_layer(mut self, layer: UiLayer) -> Self {
        self.layer = layer;
        self
    }

    /// Sets the explicit stacking layer on an existing mutable reference.
    #[inline]
    pub fn set_layer(&mut self, layer: UiLayer) -> &mut Self {
        self.layer = layer;
        self
    }

    /// Sets the debug name of the node (builder style).
    #[inline]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// Sets the texture UV sub-rectangle for rendering an icon or image (builder style).
    #[inline]
    pub fn with_texture_uv(mut self, uv: [f32; 4]) -> Self {
        self.texture_uv = Some(uv);
        self
    }

    /// Sets the texture UV sub-rectangle on an existing mutable reference.
    #[inline]
    pub fn set_texture_uv(&mut self, uv: [f32; 4]) {
        self.texture_uv = Some(uv);
    }

    /// Sets the texture tint color multiplier (builder style).
    #[inline]
    pub fn with_texture_tint(mut self, tint: Color) -> Self {
        self.texture_tint = Some(tint);
        self
    }

    /// Sets the texture tint color multiplier on an existing mutable reference.
    #[inline]
    pub fn set_texture_tint(&mut self, tint: Color) {
        self.texture_tint = Some(tint);
    }

    /// Sets the external texture identifier (builder style).
    #[inline]
    pub fn with_external_texture(mut self, id: ExternalTextureId) -> Self {
        self.external_texture = Some(id);
        self
    }

    /// Sets the external texture identifier on an existing mutable reference.
    #[inline]
    pub fn set_external_texture(&mut self, id: Option<ExternalTextureId>) {
        self.external_texture = id;
    }

    /// Sets the compositing mode applied to `external_texture` during cached UI rendering.
    #[inline]
    pub fn set_external_texture_composite(&mut self, mode: ExternalTextureComposite) {
        self.external_texture_composite = mode;
    }

    /// Sets the debug name of the node on an existing mutable reference.
    #[inline]
    pub fn set_name(&mut self, name: impl Into<String>) {
        self.name = Some(name.into());
    }

    /// Sets the text content and marks `TEXT`, `LAYOUT`, and `PAINT` dirty flags.
    #[inline]
    pub fn set_text(&mut self, text: impl Into<String>) {
        let new_text = text.into();
        if self.text.as_deref() != Some(&new_text) {
            self.text = Some(new_text);
            self.dirty |= DirtyFlags::TEXT | DirtyFlags::LAYOUT | DirtyFlags::PAINT;
        }
    }

    /// Sets the text styling properties (font size, line height, color, alignment).
    #[inline]
    pub fn set_text_properties(
        &mut self,
        font_size: f32,
        line_height: f32,
        color: Color,
        align: TextAlign,
    ) {
        self.font_size = font_size;
        self.line_height = line_height;
        self.text_color = color;
        self.text_align = align;
        self.dirty |= DirtyFlags::TEXT | DirtyFlags::LAYOUT | DirtyFlags::PAINT;
    }

    /// Sets the style of the node and marks styling flags as dirty.
    #[inline]
    pub fn set_style(&mut self, style: Style) {
        if self.style != style {
            self.style = style;
            self.dirty |= DirtyFlags::STYLE | DirtyFlags::LAYOUT | DirtyFlags::PAINT;
        }
    }

    /// Marks specified dirty flags on this node.
    #[inline]
    pub fn mark_dirty(&mut self, flags: DirtyFlags) {
        self.dirty |= flags;
    }

    /// Clears specified dirty flags after processing.
    #[inline]
    pub fn clear_dirty(&mut self, flags: DirtyFlags) {
        self.dirty.remove(flags);
    }

    /// Tests if a given screen-space point falls within this node's cached bounding box.
    #[inline]
    pub fn hit_test(&self, point: Point) -> bool {
        self.visible && self.interactive && self.computed_rect.contains_point(point)
    }

    /// Sets the text foreground color applied dynamically when hovered in a fluent builder style.
    #[inline]
    pub fn with_hover_text_color(mut self, color: Color) -> Self {
        self.hover_text_color = Some(color);
        self
    }

    /// Sets the text foreground color applied dynamically when hovered on an existing node.
    #[inline]
    pub fn set_hover_text_color(&mut self, color: Color) {
        self.hover_text_color = Some(color);
        self.dirty |= DirtyFlags::PAINT;
    }

    /// Sets the text foreground color applied dynamically when focused in a fluent builder style.
    #[inline]
    pub fn with_focus_text_color(mut self, color: Color) -> Self {
        self.focus_text_color = Some(color);
        self
    }

    /// Sets the text foreground color applied dynamically when focused on an existing node.
    #[inline]
    pub fn set_focus_text_color(&mut self, color: Color) {
        self.focus_text_color = Some(color);
        self.dirty |= DirtyFlags::PAINT;
    }

    /// Sets the texture tint multiplier applied dynamically when hovered in a fluent builder style.
    #[inline]
    pub fn with_hover_texture_tint(mut self, tint: Color) -> Self {
        self.hover_texture_tint = Some(tint);
        self
    }

    /// Sets the texture tint multiplier applied dynamically when hovered on an existing node.
    #[inline]
    pub fn set_hover_texture_tint(&mut self, tint: Color) {
        self.hover_texture_tint = Some(tint);
        self.dirty |= DirtyFlags::PAINT;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_widget_role_default_and_mutation() {
        let dummy_id = WidgetId::default();
        let mut node = WidgetNode::new(dummy_id);
        assert_eq!(node.role, WidgetRole::Default);

        node.set_role(WidgetRole::DropdownPopup);
        assert_eq!(node.role, WidgetRole::DropdownPopup);

        let modal_node = WidgetNode::new(dummy_id).with_role(WidgetRole::ModalWindow);
        assert_eq!(modal_node.role, WidgetRole::ModalWindow);

        let canvas_node = WidgetNode::new(dummy_id).with_role(WidgetRole::OscilloscopeCanvas);
        assert_eq!(canvas_node.role, WidgetRole::OscilloscopeCanvas);
    }

    #[test]
    fn test_ui_layer_ordering_and_defaults() {
        assert!(UiLayer::Background < UiLayer::Content);
        assert!(UiLayer::Content < UiLayer::Floating);
        assert!(UiLayer::Floating < UiLayer::Modal);
        assert!(UiLayer::Modal < UiLayer::Popup);
        assert!(UiLayer::Popup < UiLayer::Tooltip);

        let dummy_id = WidgetId::default();
        let default_node = WidgetNode::new(dummy_id);
        assert_eq!(default_node.layer, UiLayer::Content);

        let modal_node = WidgetNode::new(dummy_id).with_role(WidgetRole::ModalWindow);
        assert_eq!(modal_node.layer, UiLayer::Modal);

        let popup_node = WidgetNode::new(dummy_id).with_role(WidgetRole::DropdownPopup);
        assert_eq!(popup_node.layer, UiLayer::Popup);

        let floating_node = WidgetNode::new(dummy_id).with_role(WidgetRole::FloatingWindow);
        assert_eq!(floating_node.layer, UiLayer::Floating);

        let custom_layer_node = WidgetNode::new(dummy_id).with_layer(UiLayer::Tooltip);
        assert_eq!(custom_layer_node.layer, UiLayer::Tooltip);
    }

    #[test]
    fn test_widget_node_tag() {
        let dummy_id = WidgetId::default();
        let mut node = WidgetNode::new(dummy_id);
        assert_eq!(node.tag, 0);

        node.set_tag(42);
        assert_eq!(node.tag, 42);

        let tagged = WidgetNode::new(dummy_id).with_tag(101);
        assert_eq!(tagged.tag, 101);
    }

    #[test]
    fn test_widget_node_hover_properties() {
        let dummy_id = WidgetId::default();
        let mut node = WidgetNode::new(dummy_id);
        assert_eq!(node.hover_text_color, None);
        assert_eq!(node.hover_texture_tint, None);

        node.set_hover_text_color(Color::RED);
        node.set_hover_texture_tint(Color::BLUE);
        assert_eq!(node.hover_text_color, Some(Color::RED));
        assert_eq!(node.hover_texture_tint, Some(Color::BLUE));

        let fluent = WidgetNode::new(dummy_id)
            .with_hover_text_color(Color::WHITE)
            .with_hover_texture_tint(Color::GREEN);
        assert_eq!(fluent.hover_text_color, Some(Color::WHITE));
        assert_eq!(fluent.hover_texture_tint, Some(Color::GREEN));
    }
}
