// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Universal UI ECS components, anchoring, layout constraints, prefab links, and asset headers.

pub mod atomic_controls;
pub mod canvas;
pub mod composite_containers;
pub mod composite_controls;
pub mod composite_data;
pub mod composite_device;
pub mod composite_menus;
pub mod effects;
pub mod effects_paint;
pub mod effects_surface;
pub mod element;
pub mod prefab_link;
pub mod schema;
#[cfg(test)]
mod tests;
pub mod widgets;

pub use atomic_controls::{UiRadioOption, UiSpinBox, UiToggleGroup};
pub use composite_containers::{
    UiScrollBar, UiScrollOrientation, UiScrollView, UiScrollVisibility, UiSplitter,
    UiSplitterOrientation, UiToast, UiToastSeverity,
};
pub use composite_controls::{
    UiColorParseError, UiColorPicker, UiColorPickerMode, hsva_to_rgba, rgba_to_hsva,
};
pub use composite_data::{
    UiTable, UiTableColumn, UiTableRow, UiTableSortDirection, UiTreeNode, UiTreeView,
    UiTreeVisibleRow, UiVirtualList,
};
pub use composite_device::{UiActionBar, UiActionBarSlot, UiKeybindWidget, UiVirtualJoystick};
pub use composite_menus::{
    UiContextMenu, UiContextMenuItem, UiDropdown, UiRadialMenu, UiRadialMenuItem, UiTabs, UiTooltip,
};
pub use effects::{UiFilterOp, UiFilterStack, UiLayerBlendMeta, UiMask, UiMaskShape};
pub use effects_paint::{
    MAX_GRADIENT_STOPS, UiBoxShadow, UiGradient, UiGradientKind, UiGradientStop, UiShaderEffect,
    UiShaderEffectKind, UiShadowLayer, UiVectorCanvas, UiVectorPathCmd, UiVectorShape,
};
pub use effects_surface::{
    ExternalTextureId, UiParticleEmitter, UiRenderTargetSurface, UiRetainedLayer, UiSurfaceFitMode,
};

pub use canvas::{
    UiCanvas, UiCanvasGroup, UiCanvasRenderMode, UiCanvasScaleMode, UiLayoutDirection, UiSafeArea,
    UiWorldAnchor, UiWorldSpaceBillboardMode,
};
pub use element::{
    UiAnchor, UiAspectMode, UiAspectRatio, UiDirtyFlags, UiElement, UiElementV1, UiPadding, UiRect,
    UiRelayoutBoundary, UiRenderTransform, UiSizeConstraint,
};
pub use prefab_link::{
    UiExposedPropKind, UiExposedPropOverride, UiPrefabInstanceLink, UiPropertyOverride, UiSlot,
};
pub use schema::{CURRENT_UI_ASSET_FORMAT_VERSION, UiAssetHeader, UiAssetHeaderError, UiAssetKind};
pub use widgets::{
    UiButton, UiCheckbox, UiImage, UiLayoutGroup, UiLayoutType, UiPanel, UiProgressBar,
    UiSliceMode, UiSlider, UiText, UiTextAlignment, UiTextEffects, UiTextInput,
};
