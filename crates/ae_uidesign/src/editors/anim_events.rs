// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Timeline event marker (`UiAnimEventMarker`) and custom `WidgetProperty` track authoring
//! helpers for [`super::anim_editor::UiAnimEditorState`].

use super::anim_editor::{UiAnimEditorState, UiAnimTargetPreset};
use ae_plugin_api::EntityGuid;
use ae_ui_reactive::animation::{UiAnimEventMarker, UiAnimPropertyTarget, UiAnimValue};

impl UiAnimEditorState {
    /// Adds a [`UiAnimPropertyTarget::WidgetProperty`] track bound to `entity_guid`.
    ///
    /// Returns `None` if `widget_type` or `property_name` is empty or whitespace-only.
    pub fn add_widget_property_track(
        &mut self,
        entity_guid: EntityGuid,
        widget_type: &str,
        property_name: &str,
        initial_value: UiAnimValue,
    ) -> Option<usize> {
        let wt = widget_type.trim();
        let prop = property_name.trim();
        if wt.is_empty() || prop.is_empty() {
            return None;
        }
        let target = UiAnimTargetPreset::WidgetProperty.to_target_with(wt, prop);
        if !matches!(target, UiAnimPropertyTarget::WidgetProperty { .. }) {
            return None;
        }
        let idx = self.add_track_for_entity(entity_guid, UiAnimTargetPreset::WidgetProperty);
        if let Some(track) = self.clip.tracks.get_mut(idx) {
            track.property = target;
            if let Some(kf) = track.keyframes.first_mut() {
                kf.value = initial_value;
            }
        }
        Some(idx)
    }

    /// Inserts a sorted [`UiAnimEventMarker`] at [`Self::scrub_time_sec`].
    ///
    /// Returns `None` when `event_name` is empty or whitespace-only.
    pub fn add_event_marker_at_scrub(&mut self, event_name: &str, payload: &str) -> Option<usize> {
        let name = event_name.trim();
        if name.is_empty() {
            return None;
        }
        let t = if self.scrub_time_sec.is_finite() {
            self.scrub_time_sec
                .clamp(0.0, self.clip.duration_sec.max(0.0))
        } else {
            0.0
        };
        let marker = UiAnimEventMarker {
            time_sec: t,
            event_name: name.to_string(),
            payload: payload.trim().to_string(),
        };
        self.clip.events.push(marker);
        self.clip
            .events
            .sort_by(|a, b| a.time_sec.total_cmp(&b.time_sec));
        let idx = self
            .clip
            .events
            .iter()
            .position(|e| (e.time_sec - t).abs() <= 1e-4 && e.event_name == name);
        self.selected_event_idx = idx;
        idx
    }

    /// Updates the selected [`UiAnimEventMarker`] name and payload, rejecting empty names.
    pub fn update_selected_event_marker(&mut self, event_name: &str, payload: &str) -> bool {
        let name = event_name.trim();
        if name.is_empty() {
            return false;
        }
        let Some(marker) = self
            .selected_event_idx
            .and_then(|idx| self.clip.events.get_mut(idx))
        else {
            return false;
        };
        marker.event_name = name.to_string();
        marker.payload = payload.trim().to_string();
        true
    }

    /// Removes the currently selected [`UiAnimEventMarker`] and clamps selection safely.
    pub fn remove_selected_event_marker(&mut self) -> bool {
        let Some(idx) = self.selected_event_idx else {
            return false;
        };
        if idx >= self.clip.events.len() {
            self.selected_event_idx = None;
            return false;
        }
        self.clip.events.remove(idx);
        self.selected_event_idx =
            (!self.clip.events.is_empty()).then(|| idx.min(self.clip.events.len() - 1));
        true
    }

    /// Selects the event marker at `idx` if valid and moves the scrub cursor to its timestamp.
    pub fn select_event_marker(&mut self, idx: usize) -> bool {
        let Some(time_sec) = self.clip.events.get(idx).map(|m| m.time_sec) else {
            return false;
        };
        self.selected_event_idx = Some(idx);
        self.set_scrub_time(time_sec);
        true
    }
}
