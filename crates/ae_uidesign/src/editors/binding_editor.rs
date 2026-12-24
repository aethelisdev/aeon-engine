// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless visual MVVM binding and converter-chain editor state backed directly by
//! `ae_ui_reactive::binding`.

use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::binding::{
    UiBinding, UiBindingError, UiBindingMode, UiBindingTarget, UiConverterChain, UiPropertyPath,
    UiValueConverter,
};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Common target `(widget_type, property)` presets selectable in the Data Binding editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiBindingTargetPreset {
    #[default]
    UiTextText,
    UiSliderValue,
    UiProgressBarValue,
    UiCheckBoxChecked,
    UiPanelOpacity,
}

impl UiBindingTargetPreset {
    /// Short display label for the UI toolbar cycler.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::UiTextText => "UiText.text",
            Self::UiSliderValue => "UiSlider.value",
            Self::UiProgressBarValue => "UiProgress.value",
            Self::UiCheckBoxChecked => "UiCheckBox.checked",
            Self::UiPanelOpacity => "UiPanel.alpha",
        }
    }

    /// Advances cleanly to the next binding target preset.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::UiTextText => Self::UiSliderValue,
            Self::UiSliderValue => Self::UiProgressBarValue,
            Self::UiProgressBarValue => Self::UiCheckBoxChecked,
            Self::UiCheckBoxChecked => Self::UiPanelOpacity,
            Self::UiPanelOpacity => Self::UiTextText,
        }
    }

    /// Builds a [`UiBindingTarget`] targeting `entity`.
    #[must_use]
    pub fn build_target(self, entity: ae_ecs::Entity) -> UiBindingTarget {
        let (widget_type, property) = match self {
            Self::UiTextText => ("UiText", "text"),
            Self::UiSliderValue => ("UiSlider", "value"),
            Self::UiProgressBarValue => ("UiProgressBar", "value"),
            Self::UiCheckBoxChecked => ("UiCheckBox", "is_checked"),
            Self::UiPanelOpacity => ("UiPanel", "background_color"),
        };
        UiBindingTarget::WidgetProperty {
            entity,
            widget_type: widget_type.to_owned(),
            property: property.to_owned(),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedBindingDoc {
    #[serde(default = "default_binding_header")]
    header: ae_plugin_api::UiAssetHeader,
    bindings: Vec<PersistedBindingRow>,
}

fn default_binding_header() -> ae_plugin_api::UiAssetHeader {
    ae_plugin_api::UiAssetHeader::new(ae_plugin_api::UiAssetKind::Binding)
}

#[derive(Debug, Serialize, Deserialize)]
struct PersistedBindingRow {
    view_model: String,
    source_path: String,
    mode: String,
    converter: UiConverterPreset,
    target_entity_bits: u64,
    widget_type: String,
    property: String,
    enabled: bool,
}

/// Authoring presets mapped cleanly onto [`UiConverterChain`] stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum UiConverterPreset {
    /// Pass-through identity chain (zero conversion stages).
    #[default]
    None,
    /// Inverts boolean values (`true <-> false`). Reversible for `TwoWay`.
    NegateBool,
    /// Maps booleans to opacity (`true -> 1.0`, `false -> 0.0`). Reversible.
    BoolToVisibilityAlpha,
    /// Formats numeric scalars into percentage strings (`"75%"`). Forward-only.
    FloatToPercentText,
    /// Clamps floating-point values into `[0.0, 1.0]`.
    ClampZeroOne,
    /// Scales values by `100.0` (e.g. `0.42 <-> 42.0`). Reversible.
    Scale100,
}

impl UiConverterPreset {
    /// Display caption for editor buttons and binding rows.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::NegateBool => "NegateBool",
            Self::BoolToVisibilityAlpha => "Bool→Alpha",
            Self::FloatToPercentText => "Float→%",
            Self::ClampZeroOne => "Clamp[0..1]",
            Self::Scale100 => "×100",
        }
    }

    /// Returns `true` when the converter preset supports `TwoWay` reverse conversion.
    #[must_use]
    pub const fn is_reversible(self) -> bool {
        matches!(
            self,
            Self::None | Self::NegateBool | Self::BoolToVisibilityAlpha | Self::Scale100
        )
    }

    /// Advances to the next converter preset wrapping cleanly back to `None`.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::None => Self::NegateBool,
            Self::NegateBool => Self::BoolToVisibilityAlpha,
            Self::BoolToVisibilityAlpha => Self::FloatToPercentText,
            Self::FloatToPercentText => Self::ClampZeroOne,
            Self::ClampZeroOne => Self::Scale100,
            Self::Scale100 => Self::None,
        }
    }

    /// Builds the corresponding runtime [`UiConverterChain`].
    #[must_use]
    pub fn to_chain(self) -> UiConverterChain {
        match self {
            Self::None => UiConverterChain::empty(),
            Self::NegateBool => UiConverterChain::from_stages(vec![UiValueConverter::NegateBool]),
            Self::BoolToVisibilityAlpha => {
                UiConverterChain::from_stages(vec![UiValueConverter::BoolToVisibilityAlpha])
            }
            Self::FloatToPercentText => {
                UiConverterChain::from_stages(vec![UiValueConverter::FloatToPercentText {
                    decimals: 0,
                }])
            }
            Self::ClampZeroOne => {
                UiConverterChain::from_stages(vec![UiValueConverter::ClampFloat {
                    min: 0.0,
                    max: 1.0,
                }])
            }
            Self::Scale100 => UiConverterChain::from_stages(vec![UiValueConverter::ScaleBias {
                scale: 100.0,
                bias: 0.0,
            }]),
        }
    }

    /// Infers the closest authoring preset from an existing [`UiConverterChain`].
    #[must_use]
    pub fn from_chain(chain: &UiConverterChain) -> Self {
        match chain.stages.as_slice() {
            [] => Self::None,
            [UiValueConverter::NegateBool] => Self::NegateBool,
            [UiValueConverter::BoolToVisibilityAlpha] => Self::BoolToVisibilityAlpha,
            [UiValueConverter::FloatToPercentText { .. }] => Self::FloatToPercentText,
            [UiValueConverter::ClampFloat { .. }] => Self::ClampZeroOne,
            [UiValueConverter::ScaleBias { .. }] => Self::Scale100,
            _ => Self::None,
        }
    }
}

/// Concise label for a [`UiBindingMode`].
#[must_use]
pub const fn binding_mode_label(mode: UiBindingMode) -> &'static str {
    match mode {
        UiBindingMode::OneTime => "OneTime",
        UiBindingMode::OneWay => "OneWay",
        UiBindingMode::TwoWay => "TwoWay",
        UiBindingMode::OneWayToSource => "ToSource",
    }
}

/// Cycles a [`UiBindingMode`] (`OneWay -> TwoWay -> OneWayToSource -> OneTime -> OneWay`).
#[must_use]
pub const fn next_binding_mode(mode: UiBindingMode) -> UiBindingMode {
    match mode {
        UiBindingMode::OneWay => UiBindingMode::TwoWay,
        UiBindingMode::TwoWay => UiBindingMode::OneWayToSource,
        UiBindingMode::OneWayToSource => UiBindingMode::OneTime,
        UiBindingMode::OneTime => UiBindingMode::OneWay,
    }
}

/// Persistent editor state holding draft MVVM [`UiBinding`] entries for the UI Designer.
#[derive(Debug, Clone)]
pub struct UiBindingEditorState {
    /// Active list of authored bindings.
    pub bindings: Vec<UiBinding>,
    /// Selected row index inside [`Self::bindings`].
    pub selected_idx: Option<usize>,
    /// Selected target widget/property preset used when inserting new bindings.
    pub target_preset: UiBindingTargetPreset,
    /// Monotonic unique binding identifier counter.
    next_id: u64,
}

impl Default for UiBindingEditorState {
    fn default() -> Self {
        Self {
            bindings: Vec::new(),
            selected_idx: None,
            target_preset: UiBindingTargetPreset::default(),
            next_id: 1,
        }
    }
}

impl UiBindingEditorState {
    /// Cycles [`Self::target_preset`] through common UI widget/property binding targets.
    pub fn cycle_target_preset(&mut self) -> UiBindingTargetPreset {
        self.target_preset = self.target_preset.next();
        self.target_preset
    }
    /// Validates `source_path_str`, appends a new [`UiBinding`], selects it, and returns its index.
    pub fn add_binding(
        &mut self,
        view_model: impl Into<String>,
        source_path_str: &str,
        mode: UiBindingMode,
        target: UiBindingTarget,
        converter: UiConverterPreset,
    ) -> Result<usize, UiBindingError> {
        let source_path = UiPropertyPath::parse(source_path_str)?;
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let mut binding = UiBinding::new(id, view_model, source_path, mode, target);
        binding.converters = converter.to_chain();
        self.bindings.push(binding);
        let idx = self.bindings.len() - 1;
        self.selected_idx = Some(idx);
        Ok(idx)
    }

    /// Removes binding `idx` and keeps selection within bounds.
    pub fn remove_binding(&mut self, idx: usize) -> bool {
        if idx >= self.bindings.len() {
            return false;
        }
        self.bindings.remove(idx);
        self.selected_idx = (!self.bindings.is_empty()).then(|| idx.min(self.bindings.len() - 1));
        true
    }

    /// Cycles [`UiBinding::mode`] on binding `idx`.
    pub fn cycle_mode(&mut self, idx: usize) -> Option<UiBindingMode> {
        let b = self.bindings.get_mut(idx)?;
        b.mode = next_binding_mode(b.mode);
        Some(b.mode)
    }

    /// Cycles [`UiBinding::converters`] on binding `idx` through [`UiConverterPreset`].
    pub fn cycle_converter(&mut self, idx: usize) -> Option<UiConverterPreset> {
        let b = self.bindings.get_mut(idx)?;
        let next = UiConverterPreset::from_chain(&b.converters).next();
        b.converters = next.to_chain();
        Some(next)
    }

    /// Toggles [`UiBinding::enabled`] on binding `idx`, returning the new state.
    pub fn toggle_enabled(&mut self, idx: usize) -> Option<bool> {
        let b = self.bindings.get_mut(idx)?;
        b.enabled = !b.enabled;
        Some(b.enabled)
    }

    /// Evaluates binding `idx`'s converter chain forward against a sample input value.
    pub fn preview_forward(
        &self,
        idx: usize,
        sample: &UiPropertyValue,
    ) -> Result<UiPropertyValue, UiBindingError> {
        let Some(b) = self.bindings.get(idx) else {
            return Err(UiBindingError::ConversionError {
                detail: format!("binding index {idx} out of bounds"),
            });
        };
        b.converters.convert_forward(sample)
    }

    /// Serializes [`Self::bindings`] as pretty JSON `.aeuibind` document onto disk at `path`.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let rows: Vec<PersistedBindingRow> = self
            .bindings
            .iter()
            .map(|b| {
                let (entity, widget_type, property) = match &b.target {
                    UiBindingTarget::WidgetProperty {
                        entity,
                        widget_type,
                        property,
                    } => (*entity, widget_type.clone(), property.clone()),
                    UiBindingTarget::VirtualListCollection { entity } => {
                        (*entity, "VirtualListCollection".to_owned(), String::new())
                    }
                };
                PersistedBindingRow {
                    view_model: b.view_model.clone(),
                    source_path: b.source_path.to_string(),
                    mode: binding_mode_label(b.mode).to_owned(),
                    converter: UiConverterPreset::from_chain(&b.converters),
                    target_entity_bits: entity.to_bits().get(),
                    widget_type,
                    property,
                    enabled: b.enabled,
                }
            })
            .collect();
        let json = serde_json::to_string_pretty(&PersistedBindingDoc {
            header: default_binding_header(),
            bindings: rows,
        })
        .map_err(|e| e.to_string())?;
        super::io::write_text_file(path, &json)
    }

    /// Loads and validates a `.aeuibind` JSON file from `path`, keeping existing state on error.
    pub fn load_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = super::io::read_text_file(path)?;
        let upgraded =
            ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(&raw, None)
                .map_err(|e| e.to_string())?;
        let doc: PersistedBindingDoc =
            serde_json::from_str(&upgraded).map_err(|e| e.to_string())?;
        let mut parsed = Self {
            target_preset: self.target_preset,
            ..Self::default()
        };
        for row in doc.bindings {
            let Some(entity) = ae_ecs::Entity::from_bits(row.target_entity_bits) else {
                continue;
            };
            let mode = match row.mode.as_str() {
                "OneTime" => UiBindingMode::OneTime,
                "TwoWay" => UiBindingMode::TwoWay,
                "ToSource" => UiBindingMode::OneWayToSource,
                _ => UiBindingMode::OneWay,
            };
            let target = if row.widget_type == "VirtualListCollection" {
                UiBindingTarget::VirtualListCollection { entity }
            } else {
                UiBindingTarget::WidgetProperty {
                    entity,
                    widget_type: row.widget_type,
                    property: row.property,
                }
            };
            let idx = parsed
                .add_binding(
                    row.view_model,
                    &row.source_path,
                    mode,
                    target,
                    row.converter,
                )
                .map_err(|e| e.to_string())?;
            if !row.enabled {
                parsed.toggle_enabled(idx);
            }
        }
        *self = parsed;
        Ok(())
    }
}
