// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # 2D Visual UI Designer Types & Semantic Tags
//!
//! Defines deterministic `UiTag` constants, panel view parameters, and persistent
//! state wrapper for the native Iris UI `PanZoomViewport`-backed designer panel.

pub use ae_uidesign::{CanvasAspectRatio, UiDesignerState, UiDragState, UiElementType};
use irisui::prelude::*;

pub use crate::ui::iris_bridge::ui_designer::tags::{
    UI_DESIGNER_TAG_ADD_ELEMENT_BTN, UI_DESIGNER_TAG_ANCHORS_BTN, UI_DESIGNER_TAG_ASPECT_BTN,
    UI_DESIGNER_TAG_CANVAS_BOARD, UI_DESIGNER_TAG_GRID_BTN, UI_DESIGNER_TAG_HEATMAP_BTN,
    UI_DESIGNER_TAG_LETTERBOX, UI_DESIGNER_TAG_OUTLINER_PANEL, UI_DESIGNER_TAG_OUTLINER_SCROLL,
    UI_DESIGNER_TAG_OUTLINER_SEARCH, UI_DESIGNER_TAG_OUTLINER_SEARCH_CLEAR,
    UI_DESIGNER_TAG_OUTLINER_TOGGLE_BTN, UI_DESIGNER_TAG_PANEL_ROOT,
    UI_DESIGNER_TAG_PUSH_DEVICE_BTN, UI_DESIGNER_TAG_RULERS_BTN, UI_DESIGNER_TAG_SMART_SNAP_BTN,
    UI_DESIGNER_TAG_SNAP_BTN, UI_DESIGNER_TAG_TOOLBAR, UI_DESIGNER_TAG_ZOOM_IN,
    UI_DESIGNER_TAG_ZOOM_OUT, UI_DESIGNER_TAG_ZOOM_RESET, encode_element_tag, make_add_item_tag,
    make_aspect_item_tag, make_outliner_eye_tag, make_outliner_lock_tag, make_outliner_row_tag,
};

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
    /// Evaluates the active `.aeuianim` clip at the current scrub time onto matching ECS entities with Undo.
    ApplyAnimPreview,
    /// Evaluates the active `.aeuianim` clip while interactively scrubbing without pushing per-frame Undo entries.
    ScrubAnimPreview,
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
    /// Editable per-property `AssetGuid` inputs for `ExposedPropValue::Asset`.
    pub exposed_asset_guids: std::collections::BTreeMap<String, TextInputState>,
    /// Editable per-property `EntityGuid` inputs for `ExposedPropValue::Slot`.
    pub exposed_slot_guids: std::collections::BTreeMap<String, TextInputState>,
    /// Editable ViewModel dotted property path input for `SetViewModelProp`.
    pub action_prop_path: TextInputState,
    /// Editable typed literal value input (`true`/`false`, int, float, or text) for `SetViewModelProp`.
    pub action_vm_value: TextInputState,
    /// Editable custom widget type name for `UiAnimTargetPreset::WidgetProperty`.
    pub anim_widget_type: TextInputState,
    /// Editable reflected property name for `UiAnimTargetPreset::WidgetProperty`.
    pub anim_widget_prop: TextInputState,
    /// Editable `.aeuianim` event marker name input.
    pub anim_event_name: TextInputState,
    /// Editable `.aeuianim` event marker payload input.
    pub anim_event_payload: TextInputState,
    /// Editable BCP-47 locale tag input for `LocaleAssetOverrideTable`.
    pub loc_ov_locale: TextInputState,
    /// Editable base `AssetGuid` input for `LocaleAssetOverrideTable`.
    pub loc_ov_base_guid: TextInputState,
    /// Editable replacement `AssetGuid` input for `LocaleAssetOverrideTable`.
    pub loc_ov_target_guid: TextInputState,
}

/// Resizable logical widths (in pixels) for each UI Designer side pane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiDesignerPaneWidths {
    /// Width of the left-hand UI Outliner pane.
    pub outliner: f32,
    /// Width of the Responsive/WCAG Audit pane.
    pub audit: f32,
    /// Width of the Prototype/Template Variants pane.
    pub prototype: f32,
    /// Width of the Visual Git Diff pane.
    pub diff: f32,
    /// Width of the Live UI Debugger pane.
    pub debugger: f32,
}

impl Default for UiDesignerPaneWidths {
    fn default() -> Self {
        Self {
            outliner: 196.0,
            audit: 224.0,
            prototype: 260.0,
            diff: 244.0,
            debugger: 240.0,
        }
    }
}

/// Resizable logical heights (in pixels) for UI Designer bottom drawers.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiDesignerDrawerHeights {
    /// Height of the bottom `.aeuianim` timeline and curve drawer.
    pub anim: f32,
    /// Height of the bottom Logic / State Machine / Action Graph drawer.
    pub logic: f32,
}

impl Default for UiDesignerDrawerHeights {
    fn default() -> Self {
        Self {
            anim: 204.0,
            logic: 224.0,
        }
    }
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
    /// Draggable logical widths for all resizable side panes.
    pub pane_widths: UiDesignerPaneWidths,
    /// Draggable logical heights for the bottom `Anim` and `Logic` drawers.
    pub drawer_heights: UiDesignerDrawerHeights,
}
