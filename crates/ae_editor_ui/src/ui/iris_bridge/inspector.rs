// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Scene Inspector and Component Property Editor
//!
//! Orchestrates the inspection, modification, reflection, and prefab export
//! of selected ECS entities via 100% hardware-accelerated Iris UI GPU SDF.

pub mod add_menu;
pub mod appearance;
pub mod card_registry;
pub mod color_picker_popup;
pub mod component_edit;
pub mod components;
pub mod fields;
pub mod footer;
pub mod header;
pub mod panel;
pub mod script_data_editor;
pub mod section;
pub mod state;
pub mod transform;
pub mod types;
pub mod ui_transform;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_popups;
#[cfg(test)]
mod tests_remove_component;
#[cfg(test)]
mod tests_scripting;
#[cfg(test)]
mod tests_undo;

pub use appearance::{
    DEFAULT_PALETTE, appearance_color_swatch_tag, appearance_hex_input_tag,
    appearance_palette_swatch_tag,
};
pub use color_picker_popup::{
    TAG_INSPECTOR_COLOR_PICKER_CARD, TAG_INSPECTOR_COLOR_PICKER_CLOSE,
    TAG_INSPECTOR_COLOR_PICKER_HUE_BAR, TAG_INSPECTOR_COLOR_PICKER_SV_BOX,
};
pub use footer::TAG_INSPECTOR_ADD_COMPONENT;
pub use header::{component_delete_action, entity_name_input_tag};
pub use panel::{TAG_INSPECTOR_CARDS_CONTAINER, TAG_INSPECTOR_PANEL_ROOT, build_inspector_panel};
pub use state::{InspectorPanelState, InspectorState};
pub use transform::{build_transform_card, draw_transform_card};
pub use types::{ComponentCategory, DEFAULT_INSPECTOR_LABEL_WIDTH};
