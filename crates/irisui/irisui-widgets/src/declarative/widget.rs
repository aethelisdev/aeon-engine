// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Unified Declarative Widget Trait & Builders
//!
//! Provides the [`Widget`] trait and idiomatic builder structs ([`Button`], [`ToolbarButton`],
//! [`Checkbox`], [`EmptyBox`], [`crate::scroll_area::ScrollArea`], [`Toolbar`]) to eliminate combinatorial method explosion
//! (`*_tagged`, `*_named_*`, `*_styled_*`) in favor of a unified `scope.add(widget)` pattern.

pub mod button;
pub mod checkbox;
pub mod chip;
pub mod color_picker;
pub mod color_swatch;
pub mod combobox;
pub mod curve_editor;
mod curve_gradient_common;
pub mod drag_preview;
pub mod drag_vec2;
pub mod drag_vec3;
pub mod drop_target;
pub mod empty_box;
pub mod gradient_editor;
pub mod numeric_drag;
pub mod pan_zoom_viewport;
pub mod popup_hosts;
pub mod scroll_area;
pub mod title_bar;
pub mod toolbar;
pub mod toolbar_button;
pub mod virtual_list;

pub use button::Button;
pub use checkbox::Checkbox;
pub use chip::Chip;
pub use color_picker::{ColorPicker, ColorPickerResponse};
pub use color_swatch::ColorSwatch;
pub use combobox::{ComboBox, ComboBoxResponse};
pub use curve_editor::{
    CurveEditor, CurveEditorKey, CurveEditorResponse, CurveEditorState, CurvePreset, canvas_to_key,
    hit_test_key, key_to_canvas, sample_curve, sanitize_and_sort_keys,
};
pub use drag_preview::{
    DEFAULT_DRAG_PREVIEW_OFFSET, FloatingDragPreview, FloatingDragPreviewStyle, ViewportDropOverlay,
};
pub use drag_vec2::{DragVec2, Vec2Response};
pub use drag_vec3::{DragVec3, Vec3Response};
pub use drop_target::{DROP_TARGET_SEED, DropTargetId, DropTargetResponse};
pub use empty_box::EmptyBox;
pub use gradient_editor::{
    GradientEditor, GradientEditorResponse, GradientEditorState, GradientEditorStop, hit_test_stop,
    sample_gradient, sanitize_and_sort_stops, stop_t_to_x, x_to_stop_t,
};
pub use numeric_drag::{DEFAULT_PROPERTY_LABEL_WIDTH, DragCurve, NumericDrag, ScalarResponse};
pub use pan_zoom_viewport::{
    BoxSelectResponse, BoxSelectSpec, PanZoomBoxResponse, PanZoomBoxSpec, PanZoomScope,
    PanZoomSpec, PanZoomTransform, PanZoomViewportResponse, PinGuideSpec, TransitionArrowResponse,
    TransitionArrowSpec, TransitionEdgeGeometry, canonicalize_virtual_rect,
    compute_transition_edge_geometry, rects_overlap_virtual, snap_scalar,
};
pub use popup_hosts::{ContextMenuHost, DropdownHost, DropdownItem, POPUP_HOST_ITEM_SEED};
pub use scroll_area::ScrollAreaView;
pub use title_bar::{
    TITLE_BAR_CONTROL_SEED, TitleBar, TitleBarAction, TitleBarBuilder, TitleBarResponse,
    title_bar_close_tag, title_bar_maximize_tag, title_bar_minimize_tag,
};
pub use toolbar::{Toolbar, ToolbarGroup, ToolbarGroupScope, ToolbarScope};
pub use toolbar_button::ToolbarButton;
pub use virtual_list::{
    DEFAULT_OVERSCAN, VirtualList, VirtualListBuilder, VirtualListResponse, VirtualSlice,
    VirtualSliceParams, compute_slice, compute_virtual_slice,
};

use super::scope::core::UiScope;

/// Trait implemented by configurable declarative widgets.
///
/// Enables consumers to use the unified builder pattern:
/// ```ignore
/// scope.add(Button::new("▶ Play").fill(Color::GREEN).tag(PLAY_TAG));
/// ```
pub trait Widget {
    /// Return type produced by evaluating this widget in the UI scope.
    type Response;

    /// Evaluates and attaches this widget to the given UI scope.
    fn ui(self, scope: &mut UiScope<'_>) -> Self::Response;
}
