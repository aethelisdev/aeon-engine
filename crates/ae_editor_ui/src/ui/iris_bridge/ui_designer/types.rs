// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Types & Semantic Tags
//!
//! Defines deterministic `UiTag` constants, panel view parameters, and persistent
//! state wrapper for the native Iris UI `PanZoomViewport`-backed designer panel.

pub use ae_uidesign::{CanvasAspectRatio, UiDesignerState, UiDragState, UiElementType};
use irisui::prelude::*;

/// Tag for the UI Designer root panel container.
pub const UI_DESIGNER_TAG_PANEL_ROOT: u64 = UiTag::from_str("ui_designer.panel_root").raw();
/// Tag for the letterbox outer pan/zoom viewport container.
pub const UI_DESIGNER_TAG_LETTERBOX: u64 = UiTag::from_str("ui_designer.letterbox").raw();
/// Tag for the scaled virtual canvas board.
pub const UI_DESIGNER_TAG_CANVAS_BOARD: u64 = UiTag::from_str("ui_designer.canvas_board").raw();
/// Tag for the 34px top toolbar container.
pub const UI_DESIGNER_TAG_TOOLBAR: u64 = UiTag::from_str("ui_designer.toolbar").raw();

/// Tag for Aspect Ratio dropdown trigger button.
pub const UI_DESIGNER_TAG_ASPECT_BTN: u64 = UiTag::from_str("ui_designer.toolbar.aspect").raw();
/// Tag for Zoom Out button.
pub const UI_DESIGNER_TAG_ZOOM_OUT: u64 = UiTag::from_str("ui_designer.toolbar.zoom_out").raw();
/// Tag for Zoom Reset button.
pub const UI_DESIGNER_TAG_ZOOM_RESET: u64 = UiTag::from_str("ui_designer.toolbar.zoom_reset").raw();
/// Tag for Zoom In button.
pub const UI_DESIGNER_TAG_ZOOM_IN: u64 = UiTag::from_str("ui_designer.toolbar.zoom_in").raw();
/// Tag for Grid Snap cycle button.
pub const UI_DESIGNER_TAG_SNAP_BTN: u64 = UiTag::from_str("ui_designer.toolbar.snap").raw();
/// Tag for Anchor Guide lines toggle button.
pub const UI_DESIGNER_TAG_ANCHORS_BTN: u64 = UiTag::from_str("ui_designer.toolbar.anchors").raw();
/// Tag for visual Grid toggle button.
pub const UI_DESIGNER_TAG_GRID_BTN: u64 = UiTag::from_str("ui_designer.toolbar.grid").raw();
/// Tag for Smart Snap toggle button.
pub const UI_DESIGNER_TAG_SMART_SNAP_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.smart_snap").raw();
/// Tag for Canvas Rulers toggle button.
pub const UI_DESIGNER_TAG_RULERS_BTN: u64 = UiTag::from_str("ui_designer.toolbar.rulers").raw();
/// Tag for Overdraw Heatmap overlay toggle button.
pub const UI_DESIGNER_TAG_HEATMAP_BTN: u64 = UiTag::from_str("ui_designer.toolbar.heatmap").raw();
/// Tag for Add Element palette button.
pub const UI_DESIGNER_TAG_ADD_ELEMENT_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.add_element").raw();
/// Tag for Push to live device (`AETP`) toolbar button.
pub const UI_DESIGNER_TAG_PUSH_DEVICE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.push_device").raw();
/// Tag for Outliner pane visibility toggle button.
pub const UI_DESIGNER_TAG_OUTLINER_TOGGLE_BTN: u64 =
    UiTag::from_str("ui_designer.toolbar.outliner").raw();
/// Tag for the UI Outliner root side panel container.
pub const UI_DESIGNER_TAG_OUTLINER_PANEL: u64 = UiTag::from_str("ui_designer.outliner.panel").raw();
/// Tag for the UI Outliner search input box.
pub const UI_DESIGNER_TAG_OUTLINER_SEARCH: u64 =
    UiTag::from_str("ui_designer.outliner.search").raw();
/// Tag for the UI Outliner search clear button.
pub const UI_DESIGNER_TAG_OUTLINER_SEARCH_CLEAR: u64 =
    UiTag::from_str("ui_designer.outliner.search_clear").raw();
/// Tag for the UI Outliner scrollable rows area.
pub const UI_DESIGNER_TAG_OUTLINER_SCROLL: u64 =
    UiTag::from_str("ui_designer.outliner.scroll").raw();

const UI_DESIGNER_TAG_ASPECT_ITEM_BASE: UiTag = UiTag::from_str("ui_designer.aspect_item");
const UI_DESIGNER_TAG_ADD_ITEM_BASE: UiTag = UiTag::from_str("ui_designer.add_item");
const UI_DESIGNER_TAG_ELEMENT_BASE: UiTag = UiTag::from_str("ui_designer.elem");
const UI_DESIGNER_TAG_OUTLINER_ROW_BASE: UiTag = UiTag::from_str("ui_designer.outliner.row");
const UI_DESIGNER_TAG_OUTLINER_EYE_BASE: UiTag = UiTag::from_str("ui_designer.outliner.eye");
const UI_DESIGNER_TAG_OUTLINER_LOCK_BASE: UiTag = UiTag::from_str("ui_designer.outliner.lock");

/// Constructs a semantic tag for an aspect ratio preset item.
#[inline]
#[must_use]
pub const fn make_aspect_item_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_ASPECT_ITEM_BASE.indexed(idx as u64).raw()
}

/// Constructs a semantic tag for an add-element palette item.
#[inline]
#[must_use]
pub const fn make_add_item_tag(idx: usize) -> u64 {
    UI_DESIGNER_TAG_ADD_ITEM_BASE.indexed(idx as u64).raw()
}

/// Encodes an ECS entity handle into a stable 64-bit semantic element tag.
#[inline]
#[must_use]
pub const fn encode_element_tag(entity: ae_ecs::Entity) -> u64 {
    UI_DESIGNER_TAG_ELEMENT_BASE
        .indexed(entity.to_bits().get())
        .raw()
}

/// Encodes an ECS entity handle into its UI Outliner row tag.
#[inline]
#[must_use]
pub const fn make_outliner_row_tag(entity: ae_ecs::Entity) -> u64 {
    UI_DESIGNER_TAG_OUTLINER_ROW_BASE
        .indexed(entity.to_bits().get())
        .raw()
}

/// Encodes an ECS entity handle into its UI Outliner visibility toggle tag.
#[inline]
#[must_use]
pub const fn make_outliner_eye_tag(entity: ae_ecs::Entity) -> u64 {
    UI_DESIGNER_TAG_OUTLINER_EYE_BASE
        .indexed(entity.to_bits().get())
        .raw()
}

/// Encodes an ECS entity handle into its UI Outliner lock toggle tag.
#[inline]
#[must_use]
pub const fn make_outliner_lock_tag(entity: ae_ecs::Entity) -> u64 {
    UI_DESIGNER_TAG_OUTLINER_LOCK_BASE
        .indexed(entity.to_bits().get())
        .raw()
}

/// Disk-backed UI Designer asset categories routed through native save/open dialogs and loaders.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiDesignerAssetKind {
    /// `.aeuianim` keyframe animation clip.
    Anim,
    /// `.aeuism` visual state machine graph.
    StateMachine,
    /// `.aeuiaction` no-code trigger/action rule graph.
    ActionGraph,
    /// `.aeuitheme` design token palette.
    Theme,
    /// `.aeuistyle` stylesheet asset.
    Style,
    /// `.aeuiloc` localization string table.
    Locale,
    /// `.aeuibind` MVVM binding rules table.
    Binding,
    /// `.aeuitemplate` typed UI prefab template.
    Template,
    /// `.aeuiflow` screen-flow navigation graph.
    Flow,
}

/// External UI asset importers routed from the UI Designer menu and OS file dialogs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiAssetImportKind {
    /// Vector design document JSON (`*.uidesign.json` / `*.json`).
    DesignJson,
    /// Layered PSD hierarchy imported as `.aeuitree` (`*.psd`).
    Psd,
    /// Scalable vector graphics document imported as `UiVectorCanvas` (`*.svg`).
    Svg,
    /// Vector keyframe timeline JSON imported into `.aeuianim` (`*.json`).
    VectorAnimJson,
    /// Binary `"AEVS"` vector state machine imported into `UiStateMachineGraph` (`*.aevs`).
    VectorStateMachine,
}

impl UiAssetImportKind {
    /// Human-readable OS dialog filter label for this importer.
    #[must_use]
    pub const fn filter_label(self) -> &'static str {
        match self {
            Self::DesignJson => "UI Design JSON (*.json)",
            Self::Psd => "Layered PSD (*.psd)",
            Self::Svg => "Vector SVG (*.svg)",
            Self::VectorAnimJson => "Vector Keyframes JSON (*.json)",
            Self::VectorStateMachine => "Binary State Machine (*.aevs)",
        }
    }

    /// File extension list accepted by native OS file pickers.
    #[must_use]
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::DesignJson | Self::VectorAnimJson => &["json"],
            Self::Psd => &["psd"],
            Self::Svg => &["svg"],
            Self::VectorStateMachine => &["aevs", "bin"],
        }
    }
}

impl UiDesignerAssetKind {
    /// File extension (without leading dot) associated with this asset category.
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Anim => "aeuianim",
            Self::StateMachine => "aeuism",
            Self::ActionGraph => "aeuiaction",
            Self::Theme => "aeuitheme",
            Self::Style => "aeuistyle",
            Self::Locale => "aeuiloc",
            Self::Binding => "aeuibind",
            Self::Template => "aeuitemplate",
            Self::Flow => "aeuiflow",
        }
    }

    /// Human-readable OS file dialog filter label.
    #[must_use]
    pub const fn filter_label(self) -> &'static str {
        match self {
            Self::Anim => "Aeon UI Animation (*.aeuianim)",
            Self::StateMachine => "Aeon UI State Machine (*.aeuism)",
            Self::ActionGraph => "Aeon UI Action Graph (*.aeuiaction)",
            Self::Theme => "Aeon UI Theme (*.aeuitheme)",
            Self::Style => "Aeon UI Style (*.aeuistyle)",
            Self::Locale => "Aeon UI Locale (*.aeuiloc)",
            Self::Binding => "Aeon UI Bindings (*.aeuibind)",
            Self::Template => "Aeon UI Template (*.aeuitemplate)",
            Self::Flow => "Aeon UI Screen Flow (*.aeuiflow)",
        }
    }
}

/// Host-executed commands emitted by UI Designer authoring editors for disk I/O, compilation,
/// and undoable ECS preview application.
#[derive(Debug, Clone, PartialEq)]
pub enum UiDesignerHostAction {
    /// Opens a native OS save dialog for the specified UI Designer asset category.
    OpenSaveDialog(UiDesignerAssetKind),
    /// Opens a native OS open dialog for the specified UI Designer asset category.
    OpenLoadDialog(UiDesignerAssetKind),
    /// Saves the active in-memory asset of `kind` directly to `path`.
    SaveToPath {
        /// Target UI Designer asset category.
        kind: UiDesignerAssetKind,
        /// Destination file path on disk.
        path: std::path::PathBuf,
    },
    /// Loads and validates `path` into the active in-memory editor of `kind`.
    LoadFromPath {
        /// Target UI Designer asset category.
        kind: UiDesignerAssetKind,
        /// Source file path on disk.
        path: std::path::PathBuf,
    },
    /// Evaluates the active `.aeuianim` clip at the current scrub time onto matching ECS entities.
    ApplyAnimPreview,
    /// Compiles [`UiDesignerState::state_machine_editor`] and stores the runtime machine on state.
    CompileStateMachine,
    /// Applies active `.aeuitheme` tokens and `.aeuiloc` entries onto visible ECS UI entities with Undo.
    ApplyTokensToWorld,
    /// Writes an edited reflected widget property via [`ae_ui::prelude::UiWidgetRegistry::set_prop`].
    SetReflectedWidgetProp {
        /// Target ECS entity hosting the widget component.
        entity: ae_ecs::Entity,
        /// Registered widget type identifier (e.g. `"UiSpinBox"` or custom widget name).
        widget_type: &'static str,
        /// Reflected property descriptor name.
        property_name: &'static str,
        /// Validated replacement value emitted by the Inspector control.
        value: ae_ui::prelude::UiPropertyValue,
    },
    /// Opens a native OS file picker to compute a `git show HEAD:<file>` vs working-tree diff.
    OpenGitDiffDialog,
    /// Computes a text UI asset diff against `HEAD` for `path` and displays it in the Diff pane.
    ComputeFileGitDiff(std::path::PathBuf),
    /// Opens an OS file picker to import an external UI design, PSD, SVG, keyframe, or AEVS file.
    ImportUiAssetDialog(UiAssetImportKind),
    /// Directly imports `path` using the specified [`UiAssetImportKind`] importer.
    ImportUiAssetPath {
        /// Target importer category.
        kind: UiAssetImportKind,
        /// Source file path on disk.
        path: std::path::PathBuf,
    },
    /// Opens an OS save dialog exporting the active `.aeuiloc` table as CSV/PO/XLIFF.
    LocaleExchangeExportDialog(ae_assets::LocaleExchangeFormat),
    /// Opens an OS file picker importing a CSV/PO/XLIFF translation table into `.aeuiloc`.
    LocaleExchangeImportDialog(ae_assets::LocaleExchangeFormat),
    /// Scans project UI assets for cross-file reference usage and orphan diagnostics.
    ScanUiAssetUsage,
    /// Transmits active theme, stylesheet, and UI tree payloads over TCP/LAN `AETP`.
    PushToDevice,
}

/// Editable text input buffers backing UI Designer binding, locale, mock VM, and override forms.
///
/// Kept on [`UiDesignerPanelState`] because [`TextInputState`] belongs to `irisui` and must not
/// leak into the headless `ae_uidesign` crate.
#[derive(Debug, Default, Clone)]
pub struct UiDesignerDraftInputs {
    /// Editable ViewModel name input used when inserting a new MVVM binding.
    pub bind_view_model: TextInputState,
    /// Editable dotted source property path input used when inserting a new MVVM binding.
    pub bind_source_path: TextInputState,
    /// Editable localization table key input.
    pub locale_key: TextInputState,
    /// Editable localization template pattern value input.
    pub locale_value: TextInputState,
    /// Editable Mock ViewModel key input.
    pub mock_key: TextInputState,
    /// Editable Mock ViewModel replacement value input.
    pub mock_value: TextInputState,
    /// Editable template exposed/node property name input for override authoring.
    pub override_prop_name: TextInputState,
    /// Editable template property override value input.
    pub override_prop_value: TextInputState,
    /// Selected component index inside the template root node for overrides.
    pub override_comp_idx: usize,
    /// Editable primary text payload for the selected `.aeuiaction` action.
    pub action_param_text: TextInputState,
    /// Editable `.aeuitheme` design token key input.
    pub token_key: TextInputState,
    /// Editable `.aeuitheme` design token literal value input (`#RRGGBB`, float, bool, text).
    pub token_value: TextInputState,
    /// Editable `.aeuistyle` CSS/USS rule selector input.
    pub style_selector: TextInputState,
    /// Editable `.aeuistyle` rule declaration value input.
    pub style_value: TextInputState,
    /// Editable hexadecimal/decimal `AssetGuid` input for `ExposedPropValue::Asset`.
    pub exposed_asset_guid: TextInputState,
    /// Editable hexadecimal/decimal `EntityGuid` input for `ExposedPropValue::Slot`.
    pub exposed_slot_guid: TextInputState,
}

/// Persistent panel cache storing the most recently resolved pan/zoom transformation and search input.
#[derive(Debug, Default, Clone)]
pub struct UiDesignerPanelState {
    /// Latest geometric transform computed by [`PanZoomViewport`](irisui::prelude::PanZoomTransform).
    pub last_transform: PanZoomTransform,
    /// Stateful text input buffer backing the UI Outliner filter field.
    pub outliner_search_input: TextInputState,
    /// Editable draft text inputs backing binding, locale, mock VM, and template override editors.
    pub drafts: UiDesignerDraftInputs,
    /// Live UI debugger snapshot, hit-test trace, and per-widget CPU profiler state.
    pub debugger: ae_ui::UiDebuggerState,
}
