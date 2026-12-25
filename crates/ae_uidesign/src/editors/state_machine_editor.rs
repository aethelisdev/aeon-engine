// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Headless visual graph editor model compiling into [`UiStateMachine`] runtime instances.
//!
//! Stores node layout coordinates alongside authoritative [`UiVisualState`], [`UiStateSnapshot`],
//! and [`UiStateTransitionSpec`] values directly from `ae_ui_reactive::animation`.

use super::anim_editor::UiAnimCurvePreset;
use super::io::{read_text_file, write_text_file};
use ae_ui_reactive::animation::{
    UiEasing, UiStateMachine, UiStateSnapshot, UiStateTransitionSpec, UiVisualState,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

/// Default node dimensions used when rendering state boxes inside the visual graph canvas.
pub const STATE_NODE_SIZE: [f32; 2] = [110.0, 42.0];

/// Validation errors emitted while mutating or compiling a [`UiStateMachineGraph`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiStateMachineError {
    /// Two graph nodes targeted the exact same [`UiVisualState`].
    DuplicateState(String),
    /// A transition referenced a source or target state absent from the graph.
    MissingState(String),
    /// Graph lacked the mandatory [`UiVisualState::Normal`] resting node.
    MissingNormalState,
    /// Transition duration was non-finite or negative.
    InvalidDuration,
    /// Snapshot transform/alpha/color channel contained `NaN` or infinity.
    NonFiniteSnapshot,
}

impl fmt::Display for UiStateMachineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateState(s) => write!(f, "duplicate state node '{s}'"),
            Self::MissingState(s) => write!(f, "transition references missing state '{s}'"),
            Self::MissingNormalState => f.write_str("state machine graph requires a Normal state"),
            Self::InvalidDuration => f.write_str("transition duration must be finite >= 0"),
            Self::NonFiniteSnapshot => f.write_str("state snapshot contains non-finite values"),
        }
    }
}

impl std::error::Error for UiStateMachineError {}

/// Single positioned state node inside a [`UiStateMachineGraph`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiStateNode {
    /// Visual interaction state represented by this node.
    pub state: UiVisualState,
    /// Target transform/opacity/tint snapshot blended into when active.
    pub snapshot: UiStateSnapshot,
    /// Virtual graph canvas position `[x, y]` of the node's top-left corner.
    pub position: [f32; 2],
}

/// Returns a concise display label for a [`UiVisualState`].
#[must_use]
pub fn visual_state_label(state: &UiVisualState) -> &str {
    match state {
        UiVisualState::Normal => "Normal",
        UiVisualState::Hover => "Hover",
        UiVisualState::Pressed => "Pressed",
        UiVisualState::Focused => "Focused",
        UiVisualState::Disabled => "Disabled",
        UiVisualState::Selected => "Selected",
        UiVisualState::Custom(name) => name.as_str(),
    }
}

/// Returns the next standard [`UiVisualState`] preset for quick node insertion.
#[must_use]
pub fn next_standard_state(state: &UiVisualState) -> UiVisualState {
    match state {
        UiVisualState::Normal => UiVisualState::Hover,
        UiVisualState::Hover => UiVisualState::Pressed,
        UiVisualState::Pressed => UiVisualState::Focused,
        UiVisualState::Focused => UiVisualState::Disabled,
        UiVisualState::Disabled => UiVisualState::Selected,
        UiVisualState::Selected | UiVisualState::Custom(_) => UiVisualState::Normal,
    }
}

fn is_snapshot_finite(snap: &UiStateSnapshot) -> bool {
    snap.translation.iter().all(|v| v.is_finite())
        && snap.scale.iter().all(|v| v.is_finite())
        && snap.rotation_deg.is_finite()
        && snap.alpha.is_finite()
        && snap.color.iter().all(|v| v.is_finite())
}

/// Editable visual graph backing a widget's [`UiStateMachine`] transition rules.
#[derive(Debug, Clone)]
pub struct UiStateMachineGraph {
    /// Positioned state nodes.
    pub nodes: Vec<UiStateNode>,
    /// Directed transition specs (`from: None` matches any prior state).
    pub transitions: Vec<UiStateTransitionSpec>,
    /// Currently selected node index, if any.
    pub selected_node_idx: Option<usize>,
    /// Currently selected transition index, if any.
    pub selected_transition_idx: Option<usize>,
    /// Optional source state node index used when creating a new transition edge (`None` = `AnyState`).
    pub edge_from_node_idx: Option<usize>,
    /// Next state candidate cycled when adding nodes quickly.
    pub next_state_kind: UiVisualState,
    /// Graph viewport zoom factor.
    pub zoom: f32,
    /// Graph viewport pan offset.
    pub pan: [f32; 2],
    /// Captured `(node_idx, origin_pos)` during interactive node dragging.
    pub node_drag_origin: Option<(usize, [f32; 2])>,
    /// Snapshot Undo/Redo stack over `(nodes, transitions)`.
    pub history: super::SnapshotHistory<(Vec<UiStateNode>, Vec<UiStateTransitionSpec>)>,
}

#[derive(Debug, Serialize, Deserialize)]
struct UiStateMachineDocument {
    #[serde(default = "default_sm_header")]
    header: ae_plugin_api::UiAssetHeader,
    nodes: Vec<UiStateNode>,
    transitions: Vec<UiStateTransitionSpec>,
}

fn default_sm_header() -> ae_plugin_api::UiAssetHeader {
    ae_plugin_api::UiAssetHeader::new(ae_plugin_api::UiAssetKind::StateMachine)
}

/// Returns the virtual canvas center coordinates `[cx, cy]` of a state-machine node.
#[inline]
#[must_use]
pub fn state_node_center(node: &UiStateNode) -> [f32; 2] {
    [
        node.position[0] + STATE_NODE_SIZE[0] * 0.5,
        node.position[1] + STATE_NODE_SIZE[1] * 0.5,
    ]
}

fn point_to_segment_dist(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let len_sq = ab[0] * ab[0] + ab[1] * ab[1];
    if len_sq <= 1e-6 {
        return ((p[0] - a[0]).powi(2) + (p[1] - a[1]).powi(2)).sqrt();
    }
    let t = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / len_sq).clamp(0.0, 1.0);
    let proj = [a[0] + ab[0] * t, a[1] + ab[1] * t];
    ((p[0] - proj[0]).powi(2) + (p[1] - proj[1]).powi(2)).sqrt()
}

/// Returns the index of the transition edge closest to `point` within `max_dist_px`.
#[must_use]
pub fn pick_transition_at(
    nodes: &[UiStateNode],
    transitions: &[UiStateTransitionSpec],
    point: [f32; 2],
    max_dist_px: f32,
) -> Option<usize> {
    if !point[0].is_finite()
        || !point[1].is_finite()
        || !max_dist_px.is_finite()
        || max_dist_px <= 0.0
    {
        return None;
    }
    let mut best: Option<(usize, f32)> = None;
    for (idx, tr) in transitions.iter().enumerate() {
        let Some(dst) = nodes.iter().find(|n| n.state == tr.to) else {
            continue;
        };
        let src_pos = tr
            .from
            .as_ref()
            .and_then(|s| nodes.iter().find(|n| &n.state == s))
            .map_or([12.0, 80.0], state_node_center);
        let dist = point_to_segment_dist(point, src_pos, state_node_center(dst));
        if dist <= max_dist_px && best.is_none_or(|(_, best_d)| dist < best_d) {
            best = Some((idx, dist));
        }
    }
    best.map(|(idx, _)| idx)
}

/// Disjoint mutable view of graph nodes, transitions, selection, and drag anchor used by the
/// interactive state-machine viewport.
pub struct UiStateGraphBody<'a> {
    /// Positioned state nodes.
    pub nodes: &'a mut [UiStateNode],
    /// Directed transition specifications.
    pub transitions: &'a [UiStateTransitionSpec],
    /// Currently selected node index.
    pub selected_node_idx: &'a mut Option<usize>,
    /// Currently selected transition index.
    pub selected_transition_idx: &'a mut Option<usize>,
    /// Captured `(node_idx, origin_pos)` during interactive node dragging.
    pub node_drag_origin: &'a mut Option<(usize, [f32; 2])>,
}

impl UiStateGraphBody<'_> {
    /// Moves node `idx` by `total_delta` relative to its captured drag-start origin.
    pub fn drag_node(&mut self, idx: usize, total_delta: [f32; 2]) -> bool {
        if !total_delta[0].is_finite() || !total_delta[1].is_finite() {
            return false;
        }
        let origin = match *self.node_drag_origin {
            Some((drag_idx, pos)) if drag_idx == idx => pos,
            _ => {
                let Some(node) = self.nodes.get(idx) else {
                    return false;
                };
                *self.node_drag_origin = Some((idx, node.position));
                *self.selected_node_idx = Some(idx);
                node.position
            }
        };
        if let Some(node) = self.nodes.get_mut(idx) {
            node.position = [origin[0] + total_delta[0], origin[1] + total_delta[1]];
            return true;
        }
        false
    }

    /// Clears the active node drag anchor when the pointer releases.
    pub fn end_drag(&mut self) {
        *self.node_drag_origin = None;
    }
}

impl Default for UiStateMachineGraph {
    fn default() -> Self {
        Self {
            nodes: vec![
                UiStateNode {
                    state: UiVisualState::Normal,
                    snapshot: UiStateSnapshot::default(),
                    position: [40.0, 60.0],
                },
                UiStateNode {
                    state: UiVisualState::Hover,
                    snapshot: UiStateSnapshot {
                        scale: [1.04, 1.04],
                        ..UiStateSnapshot::default()
                    },
                    position: [200.0, 20.0],
                },
                UiStateNode {
                    state: UiVisualState::Pressed,
                    snapshot: UiStateSnapshot {
                        scale: [0.96, 0.96],
                        ..UiStateSnapshot::default()
                    },
                    position: [200.0, 100.0],
                },
                UiStateNode {
                    state: UiVisualState::Disabled,
                    snapshot: UiStateSnapshot {
                        alpha: 0.45,
                        ..UiStateSnapshot::default()
                    },
                    position: [360.0, 60.0],
                },
            ],
            transitions: vec![
                UiStateTransitionSpec {
                    from: None,
                    to: UiVisualState::Hover,
                    duration_sec: 0.12,
                    easing: UiEasing::CubicOut,
                },
                UiStateTransitionSpec {
                    from: None,
                    to: UiVisualState::Pressed,
                    duration_sec: 0.08,
                    easing: UiEasing::QuadOut,
                },
                UiStateTransitionSpec {
                    from: None,
                    to: UiVisualState::Normal,
                    duration_sec: 0.16,
                    easing: UiEasing::CubicOut,
                },
            ],
            selected_node_idx: Some(0),
            selected_transition_idx: Some(0),
            edge_from_node_idx: None,
            next_state_kind: UiVisualState::Focused,
            zoom: 1.0,
            pan: [0.0, 0.0],
            node_drag_origin: None,
            history: super::SnapshotHistory::default(),
        }
    }
}

impl UiStateMachineGraph {
    /// Captures the current `(nodes, transitions)` pair onto the Undo stack.
    pub fn record_undo(&mut self) {
        self.history
            .record((self.nodes.clone(), self.transitions.clone()));
    }

    /// Reverts the most recent state machine graph mutation.
    pub fn undo(&mut self) -> bool {
        let Some((nodes, transitions)) = self
            .history
            .undo((self.nodes.clone(), self.transitions.clone()))
        else {
            return false;
        };
        self.nodes = nodes;
        self.transitions = transitions;
        self.selected_node_idx = self.selected_node_idx.filter(|&i| i < self.nodes.len());
        self.selected_transition_idx = self
            .selected_transition_idx
            .filter(|&i| i < self.transitions.len());
        true
    }

    /// Reapplies the most recently undone state machine graph mutation.
    pub fn redo(&mut self) -> bool {
        let Some((nodes, transitions)) = self
            .history
            .redo((self.nodes.clone(), self.transitions.clone()))
        else {
            return false;
        };
        self.nodes = nodes;
        self.transitions = transitions;
        self.selected_node_idx = self.selected_node_idx.filter(|&i| i < self.nodes.len());
        self.selected_transition_idx = self
            .selected_transition_idx
            .filter(|&i| i < self.transitions.len());
        true
    }
    /// Adds a new state node, rejecting duplicate states or non-finite snapshot values.
    pub fn add_node(
        &mut self,
        state: UiVisualState,
        snapshot: UiStateSnapshot,
        position: [f32; 2],
    ) -> Result<usize, UiStateMachineError> {
        if !is_snapshot_finite(&snapshot) {
            return Err(UiStateMachineError::NonFiniteSnapshot);
        }
        if self.nodes.iter().any(|n| n.state == state) {
            return Err(UiStateMachineError::DuplicateState(
                visual_state_label(&state).to_string(),
            ));
        }
        let clean_pos = [
            if position[0].is_finite() {
                position[0]
            } else {
                0.0
            },
            if position[1].is_finite() {
                position[1]
            } else {
                0.0
            },
        ];
        self.record_undo();
        self.nodes.push(UiStateNode {
            state,
            snapshot,
            position: clean_pos,
        });
        let idx = self.nodes.len() - 1;
        self.selected_node_idx = Some(idx);
        Ok(idx)
    }

    /// Cycles [`Self::edge_from_node_idx`] through `None (AnyState) -> 0 -> 1 -> ... -> None`.
    pub fn cycle_edge_from_node(&mut self) -> Option<usize> {
        self.edge_from_node_idx = match self.edge_from_node_idx {
            None => (!self.nodes.is_empty()).then_some(0),
            Some(idx) if idx + 1 < self.nodes.len() => Some(idx + 1),
            Some(_) => None,
        };
        self.edge_from_node_idx
    }

    /// Returns the label for the currently selected edge source state (`"Any"` when `None`).
    #[must_use]
    pub fn edge_from_label(&self) -> &str {
        self.edge_from_node_idx
            .and_then(|idx| self.nodes.get(idx))
            .map_or("Any", |n| visual_state_label(&n.state))
    }

    /// Removes the node at `idx` and prunes any transitions referencing that state.
    pub fn remove_node(&mut self, idx: usize) -> bool {
        if idx >= self.nodes.len() {
            return false;
        }
        let removed_state = self.nodes.remove(idx).state;
        self.transitions
            .retain(|tr| tr.to != removed_state && tr.from.as_ref() != Some(&removed_state));
        self.selected_node_idx = (!self.nodes.is_empty()).then(|| idx.min(self.nodes.len() - 1));
        self.selected_transition_idx = (!self.transitions.is_empty()).then_some(0);
        self.edge_from_node_idx = self.edge_from_node_idx.filter(|&i| i < self.nodes.len());
        true
    }

    /// Moves node `idx` to a finite canvas position `[x, y]`.
    pub fn move_node(&mut self, idx: usize, position: [f32; 2]) -> bool {
        if !position[0].is_finite() || !position[1].is_finite() {
            return false;
        }
        let Some(node) = self.nodes.get_mut(idx) else {
            return false;
        };
        node.position = position;
        true
    }

    /// Updates node `idx`'s target snapshot, rejecting non-finite fields.
    pub fn set_node_snapshot(
        &mut self,
        idx: usize,
        snapshot: UiStateSnapshot,
    ) -> Result<(), UiStateMachineError> {
        if !is_snapshot_finite(&snapshot) {
            return Err(UiStateMachineError::NonFiniteSnapshot);
        }
        let Some(node) = self.nodes.get_mut(idx) else {
            return Err(UiStateMachineError::MissingState(idx.to_string()));
        };
        node.snapshot = snapshot;
        Ok(())
    }

    /// Appends a transition edge after verifying endpoint presence and finite duration.
    pub fn add_transition(
        &mut self,
        from: Option<UiVisualState>,
        to: UiVisualState,
        duration_sec: f32,
        easing: UiEasing,
    ) -> Result<usize, UiStateMachineError> {
        if !duration_sec.is_finite() || duration_sec < 0.0 {
            return Err(UiStateMachineError::InvalidDuration);
        }
        if let Some(src) = &from
            && !self.nodes.iter().any(|n| &n.state == src)
        {
            return Err(UiStateMachineError::MissingState(
                visual_state_label(src).to_string(),
            ));
        }
        if !self.nodes.iter().any(|n| n.state == to) {
            return Err(UiStateMachineError::MissingState(
                visual_state_label(&to).to_string(),
            ));
        }
        self.transitions.push(UiStateTransitionSpec {
            from,
            to,
            duration_sec,
            easing,
        });
        let idx = self.transitions.len() - 1;
        self.selected_transition_idx = Some(idx);
        Ok(idx)
    }

    /// Removes the transition edge at `idx`.
    pub fn remove_transition(&mut self, idx: usize) -> bool {
        if idx >= self.transitions.len() {
            return false;
        }
        self.transitions.remove(idx);
        self.selected_transition_idx =
            (!self.transitions.is_empty()).then(|| idx.min(self.transitions.len() - 1));
        true
    }

    /// Updates transition duration after rejecting non-finite or negative values.
    pub fn set_transition_duration(
        &mut self,
        idx: usize,
        duration_sec: f32,
    ) -> Result<(), UiStateMachineError> {
        if !duration_sec.is_finite() || duration_sec < 0.0 {
            return Err(UiStateMachineError::InvalidDuration);
        }
        let Some(tr) = self.transitions.get_mut(idx) else {
            return Err(UiStateMachineError::MissingState(idx.to_string()));
        };
        tr.duration_sec = duration_sec;
        Ok(())
    }

    /// Updates the easing curve of transition `idx`.
    pub fn set_transition_easing(&mut self, idx: usize, easing: UiEasing) -> bool {
        let Some(tr) = self.transitions.get_mut(idx) else {
            return false;
        };
        tr.easing = easing;
        true
    }

    /// Cycles the currently selected transition's easing curve through [`UiAnimCurvePreset::ALL`].
    pub fn cycle_selected_transition_easing(&mut self) -> Option<UiEasing> {
        let idx = self.selected_transition_idx?;
        let current = self.transitions.get(idx)?.easing;
        let next = UiAnimCurvePreset::from_easing(current).next().to_easing();
        self.set_transition_easing(idx, next).then_some(next)
    }

    /// Updates a single axis (`0` = X, `1` = Y) of the selected node's snapshot scale safely.
    pub fn set_selected_node_scale(&mut self, scale: [f32; 2]) -> Result<(), UiStateMachineError> {
        let idx = self
            .selected_node_idx
            .ok_or_else(|| UiStateMachineError::MissingState("none".to_string()))?;
        let mut snap = self
            .nodes
            .get(idx)
            .ok_or_else(|| UiStateMachineError::MissingState(idx.to_string()))?
            .snapshot;
        snap.scale = [scale[0].clamp(0.05, 8.0), scale[1].clamp(0.05, 8.0)];
        self.set_node_snapshot(idx, snap)
    }

    /// Updates the selected node's snapshot opacity safely within `[0.0, 1.0]`.
    pub fn set_selected_node_alpha(&mut self, alpha: f32) -> Result<(), UiStateMachineError> {
        let idx = self
            .selected_node_idx
            .ok_or_else(|| UiStateMachineError::MissingState("none".to_string()))?;
        let mut snap = self
            .nodes
            .get(idx)
            .ok_or_else(|| UiStateMachineError::MissingState(idx.to_string()))?
            .snapshot;
        snap.alpha = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            return Err(UiStateMachineError::NonFiniteSnapshot);
        };
        self.set_node_snapshot(idx, snap)
    }

    /// Updates the selected node's snapshot translation `[tx, ty]` when finite.
    pub fn set_selected_node_translation(
        &mut self,
        translation: [f32; 2],
    ) -> Result<(), UiStateMachineError> {
        let idx = self
            .selected_node_idx
            .ok_or_else(|| UiStateMachineError::MissingState("none".to_string()))?;
        let mut snap = self
            .nodes
            .get(idx)
            .ok_or_else(|| UiStateMachineError::MissingState(idx.to_string()))?
            .snapshot;
        if !translation[0].is_finite() || !translation[1].is_finite() {
            return Err(UiStateMachineError::NonFiniteSnapshot);
        }
        snap.translation = translation;
        self.set_node_snapshot(idx, snap)
    }

    /// Updates the selected node's snapshot rotation in degrees when finite.
    pub fn set_selected_node_rotation_deg(
        &mut self,
        rotation_deg: f32,
    ) -> Result<(), UiStateMachineError> {
        let idx = self
            .selected_node_idx
            .ok_or_else(|| UiStateMachineError::MissingState("none".to_string()))?;
        let mut snap = self
            .nodes
            .get(idx)
            .ok_or_else(|| UiStateMachineError::MissingState(idx.to_string()))?
            .snapshot;
        if !rotation_deg.is_finite() {
            return Err(UiStateMachineError::NonFiniteSnapshot);
        }
        snap.rotation_deg = rotation_deg;
        self.set_node_snapshot(idx, snap)
    }

    /// Updates the selected node's snapshot RGBA tint color clamped to `[0.0, 1.0]`.
    pub fn set_selected_node_color(&mut self, color: [f32; 4]) -> Result<(), UiStateMachineError> {
        let idx = self
            .selected_node_idx
            .ok_or_else(|| UiStateMachineError::MissingState("none".to_string()))?;
        let mut snap = self
            .nodes
            .get(idx)
            .ok_or_else(|| UiStateMachineError::MissingState(idx.to_string()))?
            .snapshot;
        if color.iter().any(|c| !c.is_finite()) {
            return Err(UiStateMachineError::NonFiniteSnapshot);
        }
        snap.color = [
            color[0].clamp(0.0, 1.0),
            color[1].clamp(0.0, 1.0),
            color[2].clamp(0.0, 1.0),
            color[3].clamp(0.0, 1.0),
        ];
        self.set_node_snapshot(idx, snap)
    }

    /// Validates graph invariants and compiles nodes/transitions into a runtime [`UiStateMachine`].
    pub fn compile(&self) -> Result<UiStateMachine, UiStateMachineError> {
        let mut seen = BTreeSet::new();
        let mut normal_snapshot = None;
        for node in &self.nodes {
            if !is_snapshot_finite(&node.snapshot) {
                return Err(UiStateMachineError::NonFiniteSnapshot);
            }
            if !seen.insert(&node.state) {
                return Err(UiStateMachineError::DuplicateState(
                    visual_state_label(&node.state).to_string(),
                ));
            }
            if node.state == UiVisualState::Normal {
                normal_snapshot = Some(node.snapshot);
            }
        }
        let Some(normal) = normal_snapshot else {
            return Err(UiStateMachineError::MissingNormalState);
        };
        let mut machine = UiStateMachine::new(normal);
        for node in &self.nodes {
            if node.state != UiVisualState::Normal {
                machine.define_state(node.state.clone(), node.snapshot);
            }
        }
        for tr in &self.transitions {
            if !tr.duration_sec.is_finite() || tr.duration_sec < 0.0 {
                return Err(UiStateMachineError::InvalidDuration);
            }
            if let Some(src) = &tr.from
                && !seen.contains(src)
            {
                return Err(UiStateMachineError::MissingState(
                    visual_state_label(src).to_string(),
                ));
            }
            if !seen.contains(&tr.to) {
                return Err(UiStateMachineError::MissingState(
                    visual_state_label(&tr.to).to_string(),
                ));
            }
            machine.add_transition(tr.clone());
        }
        Ok(machine)
    }

    /// Serializes nodes and transitions into pretty JSON after validating graph invariants.
    pub fn to_json(&self) -> Result<String, String> {
        let _ = self.compile().map_err(|e| e.to_string())?;
        let doc = UiStateMachineDocument {
            header: default_sm_header(),
            nodes: self.nodes.clone(),
            transitions: self.transitions.clone(),
        };
        serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())
    }

    /// Parses, validates, and loads nodes and transitions from JSON without clobbering state on error.
    pub fn load_json(&mut self, json: &str) -> Result<(), String> {
        let upgraded = ae_ui_reactive::UiAssetMigrator::upgrade_json_str_if_header_present(
            json,
            Some(ae_plugin_api::UiAssetKind::StateMachine),
        )
        .map_err(|e| e.to_string())?;
        let doc: UiStateMachineDocument =
            serde_json::from_str(&upgraded).map_err(|e| e.to_string())?;
        let candidate = Self {
            nodes: doc.nodes,
            transitions: doc.transitions,
            selected_node_idx: None,
            selected_transition_idx: None,
            edge_from_node_idx: None,
            next_state_kind: self.next_state_kind.clone(),
            zoom: self.zoom,
            pan: self.pan,
            node_drag_origin: None,
            history: super::SnapshotHistory::default(),
        };
        let _ = candidate.compile().map_err(|e| e.to_string())?;
        self.nodes = candidate.nodes;
        self.transitions = candidate.transitions;
        self.selected_node_idx = (!self.nodes.is_empty()).then_some(0);
        self.selected_transition_idx = (!self.transitions.is_empty()).then_some(0);
        self.edge_from_node_idx = None;
        self.node_drag_origin = None;
        Ok(())
    }

    /// Validates and writes the active state machine graph to `path`.
    pub fn save_to_path(&self, path: &Path) -> Result<(), String> {
        let json = self.to_json()?;
        write_text_file(path, &json)
    }

    /// Reads, validates, and loads a state machine graph from `path` without clobbering state on error.
    pub fn load_from_path(&mut self, path: &Path) -> Result<(), String> {
        let raw = read_text_file(path)?;
        self.load_json(&raw)
    }

    /// Borrows viewport camera fields disjointly alongside graph nodes and transitions for
    /// declarative canvas rendering.
    pub fn with_graph_viewport<R>(
        &mut self,
        f: impl FnOnce(
            &mut f32,
            &mut [f32; 2],
            &[UiStateNode],
            &[UiStateTransitionSpec],
            Option<usize>,
        ) -> R,
    ) -> R {
        f(
            &mut self.zoom,
            &mut self.pan,
            &self.nodes,
            &self.transitions,
            self.selected_node_idx,
        )
    }

    /// Borrows viewport camera fields disjointly alongside mutable node/selection/drag state for
    /// interactive pan-zoom node selection and dragging.
    pub fn with_graph_viewport_mut<R>(
        &mut self,
        f: impl FnOnce(&mut f32, &mut [f32; 2], UiStateGraphBody<'_>) -> R,
    ) -> R {
        f(
            &mut self.zoom,
            &mut self.pan,
            UiStateGraphBody {
                nodes: &mut self.nodes,
                transitions: &self.transitions,
                selected_node_idx: &mut self.selected_node_idx,
                selected_transition_idx: &mut self.selected_transition_idx,
                node_drag_origin: &mut self.node_drag_origin,
            },
        )
    }
}
