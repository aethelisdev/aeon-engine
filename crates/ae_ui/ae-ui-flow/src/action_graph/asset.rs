// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned `.aeuiaction` asset schema defining declarative UI triggers, 7 built-in no-code
//! actions, and strict validation invariants.

use crate::screen_flow::UiFlowTransitionSpec;
use ae_plugin_api::{AssetGuid, EntityGuid, UiAssetHeader, UiAssetHeaderError, UiAssetKind};
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_reactive::binding::UiPropertyPath;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

/// Validation and serialization errors returned by `.aeuiaction` loading and verification.
#[derive(Debug)]
pub enum UiActionGraphError {
    /// Invalid header version or mismatched [`UiAssetKind::ActionGraph`].
    Header(UiAssetHeaderError),
    /// Rule identifier cannot be empty or whitespace-only.
    EmptyRuleId,
    /// Two rules within the same `.aeuiaction` asset share an identifier.
    DuplicateRuleId(String),
    /// Required target field (screen ID, ViewModel, clip name, property, or cue) is empty.
    EmptyField {
        /// Identifier of the offending rule.
        rule_id: String,
        /// Name of the invalid empty field.
        field: &'static str,
    },
    /// Numeric field (`speed`, `volume`, or scalar payload) is `NaN`, infinite, or negative.
    InvalidScalar {
        /// Identifier of the offending rule.
        rule_id: String,
        /// Name of the invalid numeric parameter.
        field: &'static str,
    },
    /// JSON serialization or deserialization failed.
    Json(serde_json::Error),
}

impl fmt::Display for UiActionGraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Header(err) => err.fmt(f),
            Self::EmptyRuleId => f.write_str("action rule ID must not be empty"),
            Self::DuplicateRuleId(id) => write!(f, "duplicate action rule ID '{id}'"),
            Self::EmptyField { rule_id, field } => {
                write!(f, "action rule '{rule_id}' contains an empty {field}")
            }
            Self::InvalidScalar { rule_id, field } => {
                write!(
                    f,
                    "action rule '{rule_id}' contains invalid numeric parameter '{field}'"
                )
            }
            Self::Json(err) => write!(f, "JSON serialization error: {err}"),
        }
    }
}

impl std::error::Error for UiActionGraphError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Header(err) => Some(err),
            Self::Json(err) => Some(err),
            _ => None,
        }
    }
}

impl From<UiAssetHeaderError> for UiActionGraphError {
    fn from(err: UiAssetHeaderError) -> Self {
        Self::Header(err)
    }
}

impl From<serde_json::Error> for UiActionGraphError {
    fn from(err: serde_json::Error) -> Self {
        Self::Json(err)
    }
}

/// Event conditions capable of triggering a declarative `.aeuiaction` rule.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiActionTrigger {
    /// Primary pointer click, tap activation, or gamepad/keyboard Submit release.
    Click,
    /// Pointer cursor entered widget bounds or virtual cursor focused element.
    HoverEnter,
    /// Pointer cursor exited widget bounds.
    HoverExit,
    /// Navigation focus shifted onto the widget.
    FocusEnter,
    /// Navigation focus moved away from the widget.
    FocusExit,
    /// Explicit Confirm / Submit action input occurred.
    Submit,
    /// Explicit Back / Cancel action input occurred.
    Cancel,
    /// Hold-to-confirm gesture reached 100% completion.
    HoldCompleted,
    /// Watched reflected property changed on the widget.
    ValueChanged {
        /// Reflected widget type identifier (e.g. `"Slider"`, `"CheckBox"`).
        widget_type: String,
        /// Reflected property name on that widget (e.g. `"value"`, `"checked"`).
        property: String,
    },
    /// Drag-and-drop payload was dropped onto the target element.
    DragDropped,
    /// Screen flow stack entered or surfaced `screen_id`.
    ScreenEntered {
        /// Route / screen identifier entered.
        screen_id: String,
    },
    /// Named script or designer custom UI action trigger (`ui_action_trigger`).
    Custom {
        /// Action identifier string (must be non-empty).
        name: String,
    },
}

/// Source value written by [`UiNoCodeAction::SetViewModelProp`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiActionValueSource {
    /// Writes a constant declarative property value.
    Literal(UiPropertyValue),
    /// Copies the live reflected property from the triggering `source_guid` entity.
    FromWidgetProperty {
        /// Reflected widget type identifier to sample from `source_guid`.
        widget_type: String,
        /// Reflected property name to read from `source_guid`.
        property: String,
    },
}

/// Explicit or toggle mode for [`UiNoCodeAction::ToggleVisible`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UiVisibilityActionMode {
    /// Sets `UiElement::visible` to an explicit boolean flag.
    Set(bool),
    /// Flips `UiElement::visible` (`!visible`).
    #[default]
    Toggle,
}

/// Built-in zero-code actions executable by [`super::UiActionGraphExecutor`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum UiNoCodeAction {
    /// Pushes `screen_id` onto the active [`crate::UiScreenFlowController`] stack.
    PushScreen {
        /// Target route / screen identifier.
        screen_id: String,
        /// Optional override transition specification.
        #[serde(default)]
        transition: Option<UiFlowTransitionSpec>,
    },
    /// Pops the topmost screen from the active [`crate::UiScreenFlowController`] stack.
    PopScreen {
        /// Optional override transition specification.
        #[serde(default)]
        transition: Option<UiFlowTransitionSpec>,
    },
    /// Requests playback of a named or GUID-addressed `.aeuianim` clip.
    PlayUiAnim {
        /// Human-readable clip identifier.
        clip_name: String,
        /// Optional `.aeuianim` asset GUID.
        #[serde(default)]
        clip_guid: Option<AssetGuid>,
        /// Finite non-negative playback speed multiplier.
        #[serde(default = "default_one_f32")]
        speed: f32,
        /// Restarts clip cursor at `0.0s` when already active.
        #[serde(default = "default_true")]
        restart_if_playing: bool,
    },
    /// Writes a property into a registered [`crate::UiViewModel`] using strict equality guarding.
    SetViewModelProp {
        /// Registered ViewModel identifier.
        view_model: String,
        /// Target dot/indexed property path within the ViewModel.
        property_path: UiPropertyPath,
        /// Value source (`Literal` or copied from triggering widget property).
        value: UiActionValueSource,
    },
    /// Moves player navigation focus onto `target_guid` (or source element if `None`).
    SetFocus {
        /// Persistent entity GUID to focus (`None` clears focus unless fallback applies).
        #[serde(default)]
        target_guid: Option<EntityGuid>,
        /// Target local player slot index.
        #[serde(default)]
        player_index: u8,
    },
    /// Emits a [`crate::UiFeedbackEvent::PlaySound`] into the audio host queue.
    PlayAudio {
        /// Optional sound asset GUID override.
        #[serde(default)]
        asset_guid: Option<AssetGuid>,
        /// Semantic cue key (e.g. `"ui.click"`).
        cue: String,
        /// Normalized linear gain in `[0.0, 1.0]`.
        #[serde(default = "default_one_f32")]
        volume: f32,
    },
    /// Shows, hides, or toggles `UiElement::visible` on `target_guid` (or triggering widget).
    ToggleVisible {
        /// Target entity GUID (`None` falls back to triggering rule's `source_guid`).
        #[serde(default)]
        target_guid: Option<EntityGuid>,
        /// Explicit visibility flag or `Toggle`.
        #[serde(default)]
        mode: UiVisibilityActionMode,
    },
}

const fn default_true() -> bool {
    true
}

const fn default_one_f32() -> f32 {
    1.0
}

/// One declarative `Trigger -> Vec<UiNoCodeAction>` rule entry inside a `.aeuiaction` asset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiActionRule {
    /// Unique stable identifier for editor diffing, debugging, and loop diagnostics.
    pub id: String,
    /// Enables or disables rule evaluation without removing it from the asset.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Optional widget `EntityGuid` filter (`None` matches global/screen triggers or any widget).
    #[serde(default)]
    pub source_guid: Option<EntityGuid>,
    /// Event trigger matching condition.
    pub trigger: UiActionTrigger,
    /// Ordered list of no-code actions fired synchronously when `trigger` matches.
    pub actions: Vec<UiNoCodeAction>,
}

/// Versioned `.aeuiaction` interaction rule asset bound to [`UiAssetKind::ActionGraph`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiActionGraphAsset {
    /// Canonical asset version envelope (`UiAssetKind::ActionGraph`).
    pub header: UiAssetHeader,
    /// Logical name for editor debugging and Outliner grouping.
    pub name: String,
    /// Ordered interaction rules evaluated by [`super::UiActionGraphExecutor`].
    pub rules: Vec<UiActionRule>,
}

impl UiActionGraphAsset {
    /// Creates an empty `.aeuiaction` asset stamped with [`UiAssetKind::ActionGraph`].
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            header: UiAssetHeader::new(UiAssetKind::ActionGraph),
            name: name.into(),
            rules: Vec::new(),
        }
    }

    /// Appends an interaction rule to the asset.
    pub fn add_rule(&mut self, rule: UiActionRule) {
        self.rules.push(rule);
    }

    /// Validates header envelope, unique rule IDs, non-empty target keys, and finite scalars.
    pub fn validate(&self) -> Result<(), UiActionGraphError> {
        self.header.validate(Some(UiAssetKind::ActionGraph))?;
        let mut seen_ids = BTreeSet::new();
        for rule in &self.rules {
            let trimmed_id = rule.id.trim();
            if trimmed_id.is_empty() {
                return Err(UiActionGraphError::EmptyRuleId);
            }
            if !seen_ids.insert(trimmed_id) {
                return Err(UiActionGraphError::DuplicateRuleId(rule.id.clone()));
            }
            validate_trigger(rule)?;
            for action in &rule.actions {
                validate_action(&rule.id, action)?;
            }
        }
        Ok(())
    }

    /// Serializes this `.aeuiaction` graph to formatted JSON after validating invariants.
    pub fn to_json(&self) -> Result<String, UiActionGraphError> {
        self.validate()?;
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Parses and validates a `.aeuiaction` JSON string.
    pub fn from_json(json: &str) -> Result<Self, UiActionGraphError> {
        let parsed: Self = serde_json::from_str(json)?;
        parsed.validate()?;
        Ok(parsed)
    }
}

fn validate_trigger(rule: &UiActionRule) -> Result<(), UiActionGraphError> {
    match &rule.trigger {
        UiActionTrigger::ValueChanged {
            widget_type,
            property,
        } => {
            require_non_empty(&rule.id, "trigger.widget_type", widget_type)?;
            require_non_empty(&rule.id, "trigger.property", property)?;
        }
        UiActionTrigger::ScreenEntered { screen_id } => {
            require_non_empty(&rule.id, "trigger.screen_id", screen_id)?;
        }
        UiActionTrigger::Custom { name } => {
            require_non_empty(&rule.id, "trigger.name", name)?;
        }
        _ => {}
    }
    Ok(())
}

fn validate_action(rule_id: &str, action: &UiNoCodeAction) -> Result<(), UiActionGraphError> {
    match action {
        UiNoCodeAction::PushScreen { screen_id, .. } => {
            require_non_empty(rule_id, "PushScreen.screen_id", screen_id)?;
        }
        UiNoCodeAction::PopScreen { .. } | UiNoCodeAction::SetFocus { .. } => {}
        UiNoCodeAction::ToggleVisible { .. } => {}
        UiNoCodeAction::PlayUiAnim {
            clip_name, speed, ..
        } => {
            if clip_name.trim().is_empty() {
                return Err(UiActionGraphError::EmptyField {
                    rule_id: rule_id.to_string(),
                    field: "PlayUiAnim.clip_name",
                });
            }
            if !speed.is_finite() || *speed < 0.0 {
                return Err(UiActionGraphError::InvalidScalar {
                    rule_id: rule_id.to_string(),
                    field: "PlayUiAnim.speed",
                });
            }
        }
        UiNoCodeAction::SetViewModelProp {
            view_model,
            property_path,
            value,
        } => {
            require_non_empty(rule_id, "SetViewModelProp.view_model", view_model)?;
            require_non_empty(
                rule_id,
                "SetViewModelProp.property_path",
                property_path.as_str(),
            )?;
            validate_value_source(rule_id, value)?;
        }
        UiNoCodeAction::PlayAudio { cue, volume, .. } => {
            require_non_empty(rule_id, "PlayAudio.cue", cue)?;
            if !volume.is_finite() || !(0.0..=1.0).contains(volume) {
                return Err(UiActionGraphError::InvalidScalar {
                    rule_id: rule_id.to_string(),
                    field: "PlayAudio.volume",
                });
            }
        }
    }
    Ok(())
}

fn validate_value_source(
    rule_id: &str,
    source: &UiActionValueSource,
) -> Result<(), UiActionGraphError> {
    match source {
        UiActionValueSource::Literal(val) => {
            if !val.is_finite_valid() {
                return Err(UiActionGraphError::InvalidScalar {
                    rule_id: rule_id.to_string(),
                    field: "SetViewModelProp.value",
                });
            }
        }
        UiActionValueSource::FromWidgetProperty {
            widget_type,
            property,
        } => {
            require_non_empty(rule_id, "FromWidgetProperty.widget_type", widget_type)?;
            require_non_empty(rule_id, "FromWidgetProperty.property", property)?;
        }
    }
    Ok(())
}

fn require_non_empty(
    rule_id: &str,
    field: &'static str,
    text: &str,
) -> Result<(), UiActionGraphError> {
    if text.trim().is_empty() {
        return Err(UiActionGraphError::EmptyField {
            rule_id: rule_id.to_string(),
            field,
        });
    }
    Ok(())
}
