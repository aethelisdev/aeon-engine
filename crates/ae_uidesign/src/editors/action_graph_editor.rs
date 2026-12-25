// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless no-code `Trigger -> Action` rule graph editor state backed directly by
//! [`UiActionGraphAsset`] from `ae_ui_flow::action_graph`.

use super::io::{read_text_file, write_text_file};
use ae_plugin_api::EntityGuid;
use ae_ui_core::reflection::UiPropertyValue;
use ae_ui_flow::action_graph::{
    UiActionGraphAsset, UiActionGraphError, UiActionRule, UiActionTrigger, UiActionValueSource,
    UiNoCodeAction, UiVisibilityActionMode,
};
use ae_ui_reactive::binding::UiPropertyPath;
use std::path::Path;

/// Compact preset cycle for standard parameterless [`UiActionTrigger`] events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiActionTriggerPreset {
    /// Pointer click, tap activation, or Submit release.
    #[default]
    Click,
    /// Pointer entered widget bounds.
    HoverEnter,
    /// Pointer exited widget bounds.
    HoverExit,
    /// Navigation focus arrived.
    FocusEnter,
    /// Navigation focus left.
    FocusExit,
    /// Explicit Submit/Confirm input.
    Submit,
    /// Explicit Back/Cancel input.
    Cancel,
    /// Hold-to-confirm gesture completed.
    HoldCompleted,
    /// Drag payload dropped onto element.
    DragDropped,
    /// Control value changed on matching `source_guid`.
    ValueChanged,
    /// Screen flow pushed/entered matching `screen_id`.
    ScreenEntered,
    /// Custom named event channel.
    Custom,
}

impl UiActionTriggerPreset {
    /// Display label for rule rows and trigger cycle buttons.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Click => "Click",
            Self::HoverEnter => "HoverEnter",
            Self::HoverExit => "HoverExit",
            Self::FocusEnter => "FocusEnter",
            Self::FocusExit => "FocusExit",
            Self::Submit => "Submit",
            Self::Cancel => "Cancel",
            Self::HoldCompleted => "HoldCompleted",
            Self::DragDropped => "DragDropped",
            Self::ValueChanged => "ValueChanged",
            Self::ScreenEntered => "ScreenEntered",
            Self::Custom => "Custom",
        }
    }

    /// Converts this preset into its runtime [`UiActionTrigger`].
    #[must_use]
    pub fn to_trigger(self) -> UiActionTrigger {
        match self {
            Self::Click => UiActionTrigger::Click,
            Self::HoverEnter => UiActionTrigger::HoverEnter,
            Self::HoverExit => UiActionTrigger::HoverExit,
            Self::FocusEnter => UiActionTrigger::FocusEnter,
            Self::FocusExit => UiActionTrigger::FocusExit,
            Self::Submit => UiActionTrigger::Submit,
            Self::Cancel => UiActionTrigger::Cancel,
            Self::HoldCompleted => UiActionTrigger::HoldCompleted,
            Self::DragDropped => UiActionTrigger::DragDropped,
            Self::ValueChanged => UiActionTrigger::ValueChanged {
                widget_type: String::new(),
                property: String::new(),
            },
            Self::ScreenEntered => UiActionTrigger::ScreenEntered {
                screen_id: "menu".to_string(),
            },
            Self::Custom => UiActionTrigger::Custom {
                name: "custom".to_string(),
            },
        }
    }

    /// Returns the next trigger preset wrapping cleanly back to `Click`.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Click => Self::HoverEnter,
            Self::HoverEnter => Self::HoverExit,
            Self::HoverExit => Self::FocusEnter,
            Self::FocusEnter => Self::FocusExit,
            Self::FocusExit => Self::Submit,
            Self::Submit => Self::Cancel,
            Self::Cancel => Self::HoldCompleted,
            Self::HoldCompleted => Self::DragDropped,
            Self::DragDropped => Self::ValueChanged,
            Self::ValueChanged => Self::ScreenEntered,
            Self::ScreenEntered => Self::Custom,
            Self::Custom => Self::Click,
        }
    }

    /// Maps an existing [`UiActionTrigger`] onto its matching preset.
    #[must_use]
    pub const fn from_trigger(trigger: &UiActionTrigger) -> Self {
        match trigger {
            UiActionTrigger::Click => Self::Click,
            UiActionTrigger::HoverEnter => Self::HoverEnter,
            UiActionTrigger::HoverExit => Self::HoverExit,
            UiActionTrigger::FocusEnter => Self::FocusEnter,
            UiActionTrigger::FocusExit => Self::FocusExit,
            UiActionTrigger::Submit => Self::Submit,
            UiActionTrigger::Cancel => Self::Cancel,
            UiActionTrigger::HoldCompleted => Self::HoldCompleted,
            UiActionTrigger::DragDropped => Self::DragDropped,
            UiActionTrigger::ValueChanged { .. } => Self::ValueChanged,
            UiActionTrigger::ScreenEntered { .. } => Self::ScreenEntered,
            UiActionTrigger::Custom { .. } => Self::Custom,
        }
    }
}

/// Concise label for any [`UiActionTrigger`].
#[must_use]
pub fn trigger_label(trigger: &UiActionTrigger) -> &'static str {
    match trigger {
        UiActionTrigger::Click => "Click",
        UiActionTrigger::HoverEnter => "HoverEnter",
        UiActionTrigger::HoverExit => "HoverExit",
        UiActionTrigger::FocusEnter => "FocusEnter",
        UiActionTrigger::FocusExit => "FocusExit",
        UiActionTrigger::Submit => "Submit",
        UiActionTrigger::Cancel => "Cancel",
        UiActionTrigger::HoldCompleted => "HoldCompleted",
        UiActionTrigger::DragDropped => "DragDropped",
        UiActionTrigger::ValueChanged { .. } => "ValueChanged",
        UiActionTrigger::ScreenEntered { .. } => "ScreenEntered",
        UiActionTrigger::Custom { .. } => "Custom",
    }
}

/// Concise summary label for any [`UiNoCodeAction`].
#[must_use]
pub fn action_summary(action: &UiNoCodeAction) -> &'static str {
    match action {
        UiNoCodeAction::PushScreen { .. } => "PushScreen",
        UiNoCodeAction::PopScreen { .. } => "PopScreen",
        UiNoCodeAction::PlayUiAnim { .. } => "PlayUiAnim",
        UiNoCodeAction::SetViewModelProp { .. } => "SetViewModelProp",
        UiNoCodeAction::SetFocus { .. } => "SetFocus",
        UiNoCodeAction::PlayAudio { .. } => "PlayAudio",
        UiNoCodeAction::ToggleVisible { .. } => "ToggleVisible",
    }
}

/// Returns a safe default [`UiNoCodeAction`] toggling visibility on `target_guid`.
#[must_use]
pub const fn default_toggle_visible_action(target_guid: Option<EntityGuid>) -> UiNoCodeAction {
    UiNoCodeAction::ToggleVisible {
        target_guid,
        mode: UiVisibilityActionMode::Toggle,
    }
}

/// Preset cycle exposing all 7 [`UiNoCodeAction`] kinds inside the no-code Action Graph editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiNoCodeActionPreset {
    /// Toggles `UiElement::visible` on the target or triggering entity.
    #[default]
    ToggleVisible,
    /// Pushes a screen onto the active screen-flow stack.
    PushScreen,
    /// Pops the topmost screen from the active screen-flow stack.
    PopScreen,
    /// Starts playback of a named `.aeuianim` clip.
    PlayUiAnim,
    /// Writes a literal boolean value to a ViewModel property path.
    SetViewModelProp,
    /// Moves navigation focus onto the target entity.
    SetFocus,
    /// Emits a sound cue feedback event.
    PlayAudio,
}

impl UiNoCodeActionPreset {
    /// Short display caption for action-kind selector buttons.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ToggleVisible => "ToggleVisible",
            Self::PushScreen => "PushScreen",
            Self::PopScreen => "PopScreen",
            Self::PlayUiAnim => "PlayUiAnim",
            Self::SetViewModelProp => "SetViewModelProp",
            Self::SetFocus => "SetFocus",
            Self::PlayAudio => "PlayAudio",
        }
    }

    /// Advances to the next action kind wrapping cleanly back to `ToggleVisible`.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::ToggleVisible => Self::PushScreen,
            Self::PushScreen => Self::PopScreen,
            Self::PopScreen => Self::PlayUiAnim,
            Self::PlayUiAnim => Self::SetViewModelProp,
            Self::SetViewModelProp => Self::SetFocus,
            Self::SetFocus => Self::PlayAudio,
            Self::PlayAudio => Self::ToggleVisible,
        }
    }

    /// Builds a valid starter [`UiNoCodeAction`] matching this preset and optional target GUID.
    #[must_use]
    pub fn build_default(self, target_guid: Option<EntityGuid>) -> UiNoCodeAction {
        match self {
            Self::ToggleVisible => default_toggle_visible_action(target_guid),
            Self::PushScreen => UiNoCodeAction::PushScreen {
                screen_id: "menu".to_string(),
                transition: None,
            },
            Self::PopScreen => UiNoCodeAction::PopScreen { transition: None },
            Self::PlayUiAnim => UiNoCodeAction::PlayUiAnim {
                clip_name: "intro".to_string(),
                clip_guid: None,
                speed: 1.0,
                restart_if_playing: true,
            },
            Self::SetViewModelProp => match UiPropertyPath::parse("state.flag") {
                Ok(property_path) => UiNoCodeAction::SetViewModelProp {
                    view_model: "HudVM".to_string(),
                    property_path,
                    value: UiActionValueSource::Literal(UiPropertyValue::Bool(true)),
                },
                Err(_) => default_toggle_visible_action(target_guid),
            },
            Self::SetFocus => UiNoCodeAction::SetFocus {
                target_guid,
                player_index: 0,
            },
            Self::PlayAudio => UiNoCodeAction::PlayAudio {
                asset_guid: None,
                cue: "ui.click".to_string(),
                volume: 1.0,
            },
        }
    }
}

/// Formats a concise payload summary for any [`UiNoCodeAction`].
#[must_use]
pub fn action_param_summary(action: &UiNoCodeAction) -> String {
    match action {
        UiNoCodeAction::PushScreen { screen_id, .. } => format!("screen={screen_id}"),
        UiNoCodeAction::PopScreen { .. } => "top".to_string(),
        UiNoCodeAction::PlayUiAnim {
            clip_name,
            speed,
            restart_if_playing,
            ..
        } => format!(
            "{clip_name} @{speed:.2}x{}",
            if *restart_if_playing { " !" } else { "" }
        ),
        UiNoCodeAction::SetViewModelProp {
            view_model,
            property_path,
            value,
        } => {
            let v = match value {
                UiActionValueSource::Literal(UiPropertyValue::Bool(b)) => {
                    if *b {
                        "true".to_string()
                    } else {
                        "false".to_string()
                    }
                }
                UiActionValueSource::Literal(UiPropertyValue::Int(i)) => i.to_string(),
                UiActionValueSource::Literal(UiPropertyValue::Float(f)) => format!("{f:.2}"),
                UiActionValueSource::Literal(UiPropertyValue::Text(s)) => format!("\"{s}\""),
                _ => "expr".to_string(),
            };
            format!("{view_model}.{property_path} = {v}")
        }
        UiNoCodeAction::SetFocus { player_index, .. } => format!("P{player_index}"),
        UiNoCodeAction::PlayAudio { cue, volume, .. } => format!("{cue} ({volume:.2})"),
        UiNoCodeAction::ToggleVisible { mode, .. } => format!("{mode:?}"),
    }
}

/// Returns the primary editable text target of a [`UiNoCodeAction`], if applicable.
#[must_use]
pub fn action_primary_text(action: &UiNoCodeAction) -> Option<&str> {
    match action {
        UiNoCodeAction::PushScreen { screen_id, .. } => Some(screen_id.as_str()),
        UiNoCodeAction::PlayUiAnim { clip_name, .. } => Some(clip_name.as_str()),
        UiNoCodeAction::SetViewModelProp { view_model, .. } => Some(view_model.as_str()),
        UiNoCodeAction::PlayAudio { cue, .. } => Some(cue.as_str()),
        UiNoCodeAction::PopScreen { .. }
        | UiNoCodeAction::SetFocus { .. }
        | UiNoCodeAction::ToggleVisible { .. } => None,
    }
}

/// Persistent editor session state authoring a validated `.aeuiaction` [`UiActionGraphAsset`].
#[derive(Debug, Clone)]
pub struct UiActionGraphEditorState {
    /// Underlying `.aeuiaction` asset compiled and serialized directly via `ae_ui_flow`.
    pub asset: UiActionGraphAsset,
    /// Currently selected rule index inside [`Self::asset`].
    pub selected_rule_idx: Option<usize>,
    /// Currently selected action index inside the selected rule.
    pub selected_action_idx: Option<usize>,
    /// Active action preset appended when clicking `+ Action` or `+ Rule`.
    pub next_action_preset: UiNoCodeActionPreset,
    /// Monotonic counter generating deterministic unique rule identifiers.
    next_rule_seq: u64,
    /// Snapshot Undo/Redo stack over [`Self::asset`].
    pub history: super::SnapshotHistory<UiActionGraphAsset>,
}

impl Default for UiActionGraphEditorState {
    fn default() -> Self {
        Self {
            asset: UiActionGraphAsset::new("NewUiActions"),
            selected_rule_idx: None,
            selected_action_idx: None,
            next_action_preset: UiNoCodeActionPreset::ToggleVisible,
            next_rule_seq: 1,
            history: super::SnapshotHistory::default(),
        }
    }
}

impl UiActionGraphEditorState {
    /// Captures the current `.aeuiaction` asset onto the Undo stack.
    pub fn record_undo(&mut self) {
        self.history.record(self.asset.clone());
    }

    /// Reverts the most recent action graph edit.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.history.undo(self.asset.clone()) else {
            return false;
        };
        self.asset = prev;
        true
    }

    /// Reapplies the most recently undone action graph edit.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.history.redo(self.asset.clone()) else {
            return false;
        };
        self.asset = next;
        true
    }

    /// Appends a new unique `Trigger -> Action` rule, selects it, and returns its index.
    pub fn add_rule(
        &mut self,
        source_guid: Option<EntityGuid>,
        trigger: UiActionTrigger,
        initial_action: UiNoCodeAction,
    ) -> usize {
        let mut id = format!("rule_{}", self.next_rule_seq);
        while self.asset.rules.iter().any(|r| r.id == id) {
            self.next_rule_seq = self.next_rule_seq.saturating_add(1);
            id = format!("rule_{}", self.next_rule_seq);
        }
        self.next_rule_seq = self.next_rule_seq.saturating_add(1);
        self.asset.add_rule(UiActionRule {
            id,
            enabled: true,
            source_guid,
            trigger,
            actions: vec![initial_action],
        });
        let idx = self.asset.rules.len() - 1;
        self.selected_rule_idx = Some(idx);
        self.selected_action_idx = Some(0);
        idx
    }

    /// Removes the rule at `idx` and keeps selection within bounds.
    pub fn remove_rule(&mut self, idx: usize) -> bool {
        if idx >= self.asset.rules.len() {
            return false;
        }
        self.asset.rules.remove(idx);
        self.selected_rule_idx =
            (!self.asset.rules.is_empty()).then(|| idx.min(self.asset.rules.len() - 1));
        self.selected_action_idx = self
            .selected_rule_idx
            .and_then(|ri| (!self.asset.rules[ri].actions.is_empty()).then_some(0));
        true
    }

    /// Flips [`UiActionRule::enabled`] for rule `idx`, returning the new flag when valid.
    pub fn toggle_rule_enabled(&mut self, idx: usize) -> Option<bool> {
        let rule = self.asset.rules.get_mut(idx)?;
        rule.enabled = !rule.enabled;
        Some(rule.enabled)
    }

    /// Replaces the trigger condition on rule `idx`.
    pub fn set_rule_trigger(&mut self, idx: usize, trigger: UiActionTrigger) -> bool {
        let Some(rule) = self.asset.rules.get_mut(idx) else {
            return false;
        };
        rule.trigger = trigger;
        true
    }

    /// Cycles rule `idx`'s trigger through [`UiActionTriggerPreset`].
    pub fn cycle_rule_trigger(&mut self, idx: usize) -> Option<UiActionTrigger> {
        let current = self.asset.rules.get(idx)?.trigger.clone();
        let next = UiActionTriggerPreset::from_trigger(&current)
            .next()
            .to_trigger();
        self.set_rule_trigger(idx, next.clone()).then_some(next)
    }

    /// Binds or clears rule `idx`'s optional widget [`EntityGuid`] filter.
    pub fn bind_rule_source_guid(&mut self, idx: usize, source_guid: Option<EntityGuid>) -> bool {
        let Some(rule) = self.asset.rules.get_mut(idx) else {
            return false;
        };
        rule.source_guid = source_guid;
        true
    }

    /// Appends a [`UiNoCodeAction`] node to rule `idx` and selects it.
    pub fn add_action_to_rule(&mut self, idx: usize, action: UiNoCodeAction) -> bool {
        let Some(rule) = self.asset.rules.get_mut(idx) else {
            return false;
        };
        rule.actions.push(action);
        self.selected_rule_idx = Some(idx);
        self.selected_action_idx = Some(rule.actions.len() - 1);
        true
    }

    /// Removes action `action_idx` from rule `rule_idx`.
    pub fn remove_action_from_rule(&mut self, rule_idx: usize, action_idx: usize) -> bool {
        let Some(rule) = self.asset.rules.get_mut(rule_idx) else {
            return false;
        };
        if action_idx >= rule.actions.len() {
            return false;
        }
        rule.actions.remove(action_idx);
        self.selected_action_idx =
            (!rule.actions.is_empty()).then(|| action_idx.min(rule.actions.len() - 1));
        true
    }

    /// Selects rule `idx` and clamps [`Self::selected_action_idx`] to its action list.
    pub fn select_rule(&mut self, idx: usize) {
        if idx < self.asset.rules.len() {
            self.selected_rule_idx = Some(idx);
            self.selected_action_idx = (!self.asset.rules[idx].actions.is_empty()).then_some(0);
        }
    }

    /// Returns the currently selected action inside the selected rule, if valid.
    #[must_use]
    pub fn selected_action(&self) -> Option<&UiNoCodeAction> {
        let rule = self.asset.rules.get(self.selected_rule_idx?)?;
        rule.actions.get(self.selected_action_idx?)
    }

    fn selected_action_mut(&mut self) -> Option<&mut UiNoCodeAction> {
        let ri = self.selected_rule_idx?;
        let ai = self.selected_action_idx?;
        self.asset.rules.get_mut(ri)?.actions.get_mut(ai)
    }

    /// Updates the dotted `property_path` on a selected [`UiNoCodeAction::SetViewModelProp`].
    pub fn set_selected_action_property_path(&mut self, raw_path: &str) -> bool {
        let Ok(parsed) = UiPropertyPath::parse(raw_path.trim()) else {
            return false;
        };
        let Some(UiNoCodeAction::SetViewModelProp { property_path, .. }) =
            self.selected_action_mut()
        else {
            return false;
        };
        *property_path = parsed;
        true
    }

    /// Parses `raw` as `bool`, `i64`, finite `f32`, or fallback `Text` and stores it as a literal
    /// value on a selected [`UiNoCodeAction::SetViewModelProp`].
    pub fn set_selected_action_vm_value_text(&mut self, raw: &str) -> bool {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return false;
        }
        let parsed = if trimmed.eq_ignore_ascii_case("true") {
            UiPropertyValue::Bool(true)
        } else if trimmed.eq_ignore_ascii_case("false") {
            UiPropertyValue::Bool(false)
        } else if let Ok(i) = trimmed.parse::<i64>() {
            UiPropertyValue::Int(i)
        } else if let Ok(f) = trimmed.parse::<f32>()
            && f.is_finite()
        {
            UiPropertyValue::Float(f)
        } else {
            UiPropertyValue::Text(trimmed.to_string())
        };
        let Some(UiNoCodeAction::SetViewModelProp { value, .. }) = self.selected_action_mut()
        else {
            return false;
        };
        *value = UiActionValueSource::Literal(parsed);
        true
    }

    /// Updates the primary string parameter of the selected action (`screen_id`, `clip_name`,
    /// `view_model`, or `cue`).
    pub fn set_selected_action_text(&mut self, value: impl Into<String>) -> bool {
        let next = value.into();
        let Some(action) = self.selected_action_mut() else {
            return false;
        };
        match action {
            UiNoCodeAction::PushScreen { screen_id, .. } => *screen_id = next,
            UiNoCodeAction::PlayUiAnim { clip_name, .. } => *clip_name = next,
            UiNoCodeAction::SetViewModelProp { view_model, .. } => *view_model = next,
            UiNoCodeAction::PlayAudio { cue, .. } => *cue = next,
            UiNoCodeAction::PopScreen { .. }
            | UiNoCodeAction::SetFocus { .. }
            | UiNoCodeAction::ToggleVisible { .. } => return false,
        }
        true
    }

    /// Updates the secondary scalar parameter (`speed`, `volume`, or `player_index`) on the
    /// selected action, clamping to valid finite bounds.
    pub fn set_selected_action_scalar(&mut self, val: f32) -> bool {
        if !val.is_finite() {
            return false;
        }
        let Some(action) = self.selected_action_mut() else {
            return false;
        };
        match action {
            UiNoCodeAction::PlayUiAnim { speed, .. } => *speed = val.clamp(0.05, 8.0),
            UiNoCodeAction::PlayAudio { volume, .. } => *volume = val.clamp(0.0, 2.0),
            UiNoCodeAction::SetFocus { player_index, .. } => {
                *player_index = val.round().clamp(0.0, 3.0) as u8;
            }
            UiNoCodeAction::PushScreen { .. }
            | UiNoCodeAction::PopScreen { .. }
            | UiNoCodeAction::SetViewModelProp { .. }
            | UiNoCodeAction::ToggleVisible { .. } => return false,
        }
        true
    }

    /// Returns `true` when the currently selected action exposes a discrete mode/bool flag.
    #[must_use]
    pub fn selected_action_has_flag(&self) -> bool {
        matches!(
            self.selected_action(),
            Some(
                UiNoCodeAction::ToggleVisible { .. }
                    | UiNoCodeAction::PlayUiAnim { .. }
                    | UiNoCodeAction::SetViewModelProp {
                        value: UiActionValueSource::Literal(UiPropertyValue::Bool(_)),
                        ..
                    }
            )
        )
    }

    /// Cycles/toggles the discrete flag or mode on the selected action (`ToggleVisible.mode`,
    /// `PlayUiAnim.restart_if_playing`, or literal `Bool` on `SetViewModelProp`).
    pub fn toggle_selected_action_flag(&mut self) -> bool {
        let Some(action) = self.selected_action_mut() else {
            return false;
        };
        match action {
            UiNoCodeAction::ToggleVisible { mode, .. } => {
                *mode = match mode {
                    UiVisibilityActionMode::Toggle => UiVisibilityActionMode::Set(true),
                    UiVisibilityActionMode::Set(true) => UiVisibilityActionMode::Set(false),
                    UiVisibilityActionMode::Set(false) => UiVisibilityActionMode::Toggle,
                };
            }
            UiNoCodeAction::PlayUiAnim {
                restart_if_playing, ..
            } => *restart_if_playing = !*restart_if_playing,
            UiNoCodeAction::SetViewModelProp {
                value: UiActionValueSource::Literal(UiPropertyValue::Bool(b)),
                ..
            } => *b = !*b,
            _ => return false,
        }
        true
    }

    /// Cycles [`Self::next_action_preset`] across all 7 [`UiNoCodeAction`] kinds.
    pub fn cycle_next_action_preset(&mut self) -> UiNoCodeActionPreset {
        self.next_action_preset = self.next_action_preset.next();
        self.next_action_preset
    }

    /// Validates and writes the active `.aeuiaction` graph to `path`.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.compile_json().map_err(|e| e.to_string())?;
        write_text_file(path, &json)
    }

    /// Reads, validates, and loads a `.aeuiaction` graph from `path` without clobbering state on
    /// error.
    pub fn load_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = read_text_file(path)?;
        self.load_json(&raw).map_err(|e| e.to_string())
    }

    /// Validates all rule IDs, triggers, and actions via [`UiActionGraphAsset::validate`].
    pub fn validate(&self) -> Result<(), UiActionGraphError> {
        self.asset.validate()
    }

    /// Validates and serializes the active graph directly into `.aeuiaction` JSON.
    pub fn compile_json(&self) -> Result<String, UiActionGraphError> {
        self.asset.to_json()
    }

    /// Parses and validates a `.aeuiaction` JSON document without clobbering state on error.
    pub fn load_json(&mut self, json: &str) -> Result<(), UiActionGraphError> {
        let upgraded = ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
            json,
            Some(ae_plugin_api::UiAssetKind::ActionGraph),
        )
        .map_err(|err| match err {
            ae_ui_reactive::UiAssetMigrationError::Header(hdr) => UiActionGraphError::Header(hdr),
            other => UiActionGraphError::EmptyField {
                rule_id: format!("migration:{other}"),
                field: "header",
            },
        })?;
        let loaded = UiActionGraphAsset::from_json(&upgraded)?;
        self.selected_rule_idx = (!loaded.rules.is_empty()).then_some(0);
        self.selected_action_idx = loaded
            .rules
            .first()
            .and_then(|r| (!r.actions.is_empty()).then_some(0));
        self.asset = loaded;
        Ok(())
    }
}
