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
        }
    }

    /// Converts this preset into its runtime [`UiActionTrigger`].
    #[must_use]
    pub const fn to_trigger(self) -> UiActionTrigger {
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
            Self::DragDropped => Self::Click,
        }
    }

    /// Maps an existing [`UiActionTrigger`] onto its matching preset when parameterless.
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
            UiActionTrigger::ValueChanged { .. }
            | UiActionTrigger::ScreenEntered { .. }
            | UiActionTrigger::Custom { .. } => Self::Click,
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

/// Persistent editor session state authoring a validated `.aeuiaction` [`UiActionGraphAsset`].
#[derive(Debug, Clone)]
pub struct UiActionGraphEditorState {
    /// Underlying `.aeuiaction` asset compiled and serialized directly via `ae_ui_flow`.
    pub asset: UiActionGraphAsset,
    /// Currently selected rule index inside [`Self::asset`].
    pub selected_rule_idx: Option<usize>,
    /// Active action preset appended when clicking `+ Action` or `+ Rule`.
    pub next_action_preset: UiNoCodeActionPreset,
    /// Monotonic counter generating deterministic unique rule identifiers.
    next_rule_seq: u64,
}

impl Default for UiActionGraphEditorState {
    fn default() -> Self {
        Self {
            asset: UiActionGraphAsset::new("NewUiActions"),
            selected_rule_idx: None,
            next_action_preset: UiNoCodeActionPreset::ToggleVisible,
            next_rule_seq: 1,
        }
    }
}

impl UiActionGraphEditorState {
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

    /// Appends a [`UiNoCodeAction`] node to rule `idx`.
    pub fn add_action_to_rule(&mut self, idx: usize, action: UiNoCodeAction) -> bool {
        let Some(rule) = self.asset.rules.get_mut(idx) else {
            return false;
        };
        rule.actions.push(action);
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
        let loaded = UiActionGraphAsset::from_json(json)?;
        self.selected_rule_idx = (!loaded.rules.is_empty()).then_some(0);
        self.asset = loaded;
        Ok(())
    }
}
