// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Layout Primitives & Context Scope (`irisui-widgets::declarative`)
//!
//! Provides a modern, declarative hierarchical UI builder interface resembling
//! modern UI frameworks. Panels use declarative scopes (`row`, `column`, `card`,
//! `button`, `checkbox`, `drag_float`, `drag_vec3`) instead of manually tracking
//! pixel coordinates, parallel target lists, or constructing monolithic boilerplate builders.

pub mod caret_sync;
pub mod layout;
pub mod scope;
pub mod subtree;
#[cfg(test)]
mod tests;
pub mod types;
pub mod widget;

pub use caret_sync::{
    build_caret_aware_compile_options, build_caret_aware_text_options, sync_caret_blink_for_tree,
    sync_caret_blink_with_delta_for_tree,
};
pub use layout::{
    layout_subtree, measure_content_height, measure_content_height_constrained, measure_height,
    measure_height_constrained, measure_width,
};
pub use scope::{
    ActionBarButton, AnchoredPopupConfig, AnchoredSelectOption, AnchoredSelectPillSpec,
    AssetSlotConfig, AssetSlotResponse, CONTEXT_MENU_DEFAULT_WIDTH, CONTEXT_MENU_ITEM_HEIGHT,
    CascadingMenuEntry, CascadingPopupConfig, CollapsingBuilder, CollapsingCardBuilder,
    CollapsingResponse, CollectionEditResponse, ColorPickerPopupConfig, ColorPickerPopupResponse,
    ColorPickerPopupTags, ComboBoxActionResponse, CommandInputBarResponse, CommandInputBarSpec,
    ContainerResponseExt, ContextMenuExt, DataTableBuilder, DataTableConfig, DropdownCardConfig,
    DualActionBarResponse, EditableListRow, EditableMapRow, InputBoxProps, InputBoxStyle,
    LabeledStatusDescriptor, LiveTextProps, PopupCardStyle, PopupExt, PopupPlacement,
    PropertyActionRow, PropertyColorResponse, PropertyPaletteConfig, PropertyPaletteResponse,
    PropertySliderOptions, PropertyTextOptions, PropertyTextResponse, PropertyVec3Options,
    PropertyVec3Response, PropertyVec3Target, ScrollAreaConfig, ScrollAreaOptions, ScrubberMarker,
    ScrubberResponse, ScrubberTrackSpec, SelectPillTriggerStyle, TableColumnSpec, TableColumnWidth,
    TextInputField, TimeRulerSpec, TimeRulerStyle, TooltipExt, TrackLaneGroupSpec, TrackLaneSpec,
    TreeNodeProps, TreeRowProps, TreeRowResponse, TreeSelectionEvent, TreeViewConfig,
    TreeViewProps, UiScope, VirtualGridBuilder, VirtualGridConfig, VirtualTreeBuilder,
    VirtualTreeConfig, WrappedLabelDescriptor, calculate_visible_slice_and_caret,
    measure_text_advance, property_vec3_axis_tag, property_vec3_reset_tag, resolve_hsv_from_color,
    resolve_property_vec3_for_seed, resolve_property_vec3_for_seeds, resolve_property_vec3_tag,
};
pub use subtree::{SubtreeSession, rebuild_leaf_subtree};
pub use types::{
    ScopeId, WidgetResponse, combine_seeds, eval_numeric_expression, format_compact_float,
    hash_label, hash_label_with_seed, split_label_id,
};
pub use widget::{
    BoxSelectResponse, BoxSelectSpec, Button, Checkbox, Chip, ColorPicker, ColorPickerResponse,
    ColorSwatch, ComboBox, ComboBoxResponse, CurveEditor, CurveEditorKey, CurveEditorResponse,
    CurveEditorState, CurvePreset, DragVec3, EmptyBox, GradientEditor, GradientEditorResponse,
    GradientEditorState, GradientEditorStop, NumericDrag, PanZoomBoxResponse, PanZoomBoxSpec,
    PanZoomScope, PanZoomSpec, PanZoomTransform, PanZoomViewportResponse, PinGuideSpec,
    ScalarResponse, ScrollAreaView, TitleBar, TitleBarAction, TitleBarBuilder, TitleBarResponse,
    Toolbar, ToolbarButton, ToolbarGroup, ToolbarGroupScope, ToolbarScope, TransitionArrowResponse,
    TransitionArrowSpec, TransitionEdgeGeometry, Vec3Response, ViewportDropOverlay, Widget,
    canonicalize_virtual_rect, compute_transition_edge_geometry, rects_overlap_virtual,
    snap_scalar, title_bar_close_tag, title_bar_maximize_tag, title_bar_minimize_tag,
};
