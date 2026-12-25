// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Interruptible tweens ([`UiTween`]), visual state machine transitions ([`UiStateMachine`]),
//! staggered entrance timers ([`UiStaggerConfig`]), and shared-element rectangle morphing
//! ([`UiSharedElementMorph`]) with strict `ReduceMotion` instant-snap support.

use super::easing::{UiEasing, eval_easing};
use ae_plugin_api::UiRect;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Interruptible scalar tween smoothly retargeting mid-flight without teleport pops.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiTween {
    /// Start value captured when transition began or was retargeted.
    pub from: f32,
    /// Destination target scalar.
    pub to: f32,
    /// Current interpolated output scalar.
    pub current: f32,
    /// Transition duration in seconds (`>= 0.0`).
    pub duration_sec: f32,
    /// Elapsed transition time in seconds.
    pub elapsed_sec: f32,
    /// Curve shaping normalized progress.
    pub easing: UiEasing,
    /// `true` while transition is actively advancing toward [`Self::to`].
    pub active: bool,
}

impl UiTween {
    /// Creates a settled tween holding `initial_value`.
    #[must_use]
    pub fn settled(initial_value: f32) -> Self {
        let clean = if initial_value.is_finite() {
            initial_value
        } else {
            0.0
        };
        Self {
            from: clean,
            to: clean,
            current: clean,
            duration_sec: 0.0,
            elapsed_sec: 0.0,
            easing: UiEasing::CubicOut,
            active: false,
        }
    }

    /// Starts or interrupts transition toward `new_target` from the live [`Self::current`] value.
    pub fn retarget(
        &mut self,
        new_target: f32,
        duration_sec: f32,
        easing: UiEasing,
        reduce_motion: bool,
    ) {
        if !new_target.is_finite() {
            return;
        }
        if reduce_motion || !duration_sec.is_finite() || duration_sec <= 1e-6 {
            self.from = new_target;
            self.to = new_target;
            self.current = new_target;
            self.duration_sec = 0.0;
            self.elapsed_sec = 0.0;
            self.easing = easing;
            self.active = false;
            return;
        }
        if (self.to - new_target).abs() <= 1e-5 && !self.active {
            return;
        }
        self.from = if self.current.is_finite() {
            self.current
        } else {
            new_target
        };
        self.to = new_target;
        self.duration_sec = duration_sec;
        self.elapsed_sec = 0.0;
        self.easing = easing;
        self.active = (self.to - self.from).abs() > 1e-5;
        if !self.active {
            self.current = new_target;
        }
    }

    /// Advances the tween by `dt_sec`, snapping directly to [`Self::to`] when `reduce_motion` is `true`.
    pub fn step(&mut self, dt_sec: f32, reduce_motion: bool) -> bool {
        if !self.active {
            return false;
        }
        if reduce_motion {
            self.current = self.to;
            self.elapsed_sec = self.duration_sec;
            self.active = false;
            return true;
        }
        let safe_dt = if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            0.0
        };
        self.elapsed_sec = (self.elapsed_sec + safe_dt).min(self.duration_sec.max(0.0));
        let denom = self.duration_sec.max(1e-6);
        let raw_t = (self.elapsed_sec / denom).clamp(0.0, 1.0);
        let eased = eval_easing(self.easing, raw_t);
        self.current = self.from + (self.to - self.from) * eased;
        if self.elapsed_sec >= self.duration_sec {
            self.current = self.to;
            self.active = false;
        }
        true
    }
}

/// Interactive visual widget state key inside a [`UiStateMachine`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
pub enum UiVisualState {
    /// Resting baseline state.
    #[default]
    Normal,
    /// Pointer hover highlight state.
    Hover,
    /// Active press state.
    Pressed,
    /// Keyboard/gamepad focus highlight state.
    Focused,
    /// Non-interactive disabled state.
    Disabled,
    /// Selected tab/toggle/list item state.
    Selected,
    /// User-defined named state.
    Custom(String),
}

/// Visual transform and tint snapshot associated with one [`UiVisualState`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiStateSnapshot {
    /// Local render offset `[x, y]`.
    pub translation: [f32; 2],
    /// Local render scale `[x, y]`.
    pub scale: [f32; 2],
    /// Local rotation angle in degrees.
    pub rotation_deg: f32,
    /// Opacity multiplier `[0.0..1.0]`.
    pub alpha: f32,
    /// Linear RGBA color tint.
    pub color: [f32; 4],
}

impl Default for UiStateSnapshot {
    fn default() -> Self {
        Self {
            translation: [0.0, 0.0],
            scale: [1.0, 1.0],
            rotation_deg: 0.0,
            alpha: 1.0,
            color: [1.0, 1.0, 1.0, 1.0],
        }
    }
}

/// Transition duration and curve rule between visual states (`from == None` matches any state).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiStateTransitionSpec {
    /// Source state (`None` acts as wildcard match from any prior state).
    pub from: Option<UiVisualState>,
    /// Target state entered when triggered.
    pub to: UiVisualState,
    /// Transition duration in seconds.
    pub duration_sec: f32,
    /// Curve applied across the state blend.
    pub easing: UiEasing,
}

/// Interruptible visual state machine interpolating [`UiStateSnapshot`] channels smoothly across
/// hover/press/focus/disabled transitions without snapping back to `from` on rapid re-entry.
#[derive(Debug, Clone)]
pub struct UiStateMachine {
    states: BTreeMap<UiVisualState, UiStateSnapshot>,
    transitions: Vec<UiStateTransitionSpec>,
    active_state: UiVisualState,
    default_duration_sec: f32,
    default_easing: UiEasing,
    tx: UiTween,
    ty: UiTween,
    sx: UiTween,
    sy: UiTween,
    rot: UiTween,
    alpha: UiTween,
    color_rgba: [UiTween; 4],
}

impl Default for UiStateMachine {
    fn default() -> Self {
        Self::new(UiStateSnapshot::default())
    }
}

impl UiStateMachine {
    /// Creates a state machine initialized cleanly in [`UiVisualState::Normal`].
    #[must_use]
    pub fn new(normal: UiStateSnapshot) -> Self {
        let mut states = BTreeMap::new();
        states.insert(UiVisualState::Normal, normal);
        Self {
            states,
            transitions: Vec::new(),
            active_state: UiVisualState::Normal,
            default_duration_sec: 0.14,
            default_easing: UiEasing::CubicOut,
            tx: UiTween::settled(normal.translation[0]),
            ty: UiTween::settled(normal.translation[1]),
            sx: UiTween::settled(normal.scale[0]),
            sy: UiTween::settled(normal.scale[1]),
            rot: UiTween::settled(normal.rotation_deg),
            alpha: UiTween::settled(normal.alpha),
            color_rgba: [
                UiTween::settled(normal.color[0]),
                UiTween::settled(normal.color[1]),
                UiTween::settled(normal.color[2]),
                UiTween::settled(normal.color[3]),
            ],
        }
    }

    /// Defines or replaces the target snapshot for `state`.
    pub fn define_state(&mut self, state: UiVisualState, snapshot: UiStateSnapshot) {
        self.states.insert(state, snapshot);
    }

    /// Serializes this machine into a versioned `.aeuism` JSON document accepted by
    /// [`Self::from_json_str`].
    ///
    /// # Errors
    /// Returns an error string when JSON serialization fails.
    pub fn to_json_str(&self) -> Result<String, String> {
        #[derive(Serialize)]
        struct NodeEntry<'a> {
            state: &'a UiVisualState,
            snapshot: &'a UiStateSnapshot,
        }
        #[derive(Serialize)]
        struct SmDoc<'a> {
            header: ae_plugin_api::UiAssetHeader,
            nodes: Vec<NodeEntry<'a>>,
            transitions: &'a [UiStateTransitionSpec],
        }
        let doc = SmDoc {
            header: ae_plugin_api::UiAssetHeader::new(ae_plugin_api::UiAssetKind::StateMachine),
            nodes: self
                .states
                .iter()
                .map(|(state, snapshot)| NodeEntry { state, snapshot })
                .collect(),
            transitions: &self.transitions,
        };
        serde_json::to_string_pretty(&doc).map_err(|e| format!("Failed to serialize .aeuism: {e}"))
    }

    /// Compiles a `.aeuism` JSON document (`{ header?, nodes: [{ state, snapshot }], transitions }`)
    /// into a live [`UiStateMachine`].
    ///
    /// # Errors
    /// Returns an error string when JSON is malformed, header validation fails, or `nodes` is empty.
    pub fn from_json_str(raw: &str) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct NodeEntry {
            state: UiVisualState,
            snapshot: UiStateSnapshot,
        }
        #[derive(Deserialize)]
        struct SmDoc {
            header: Option<ae_plugin_api::UiAssetHeader>,
            nodes: Vec<NodeEntry>,
            #[serde(default)]
            transitions: Vec<UiStateTransitionSpec>,
        }
        let doc: SmDoc = serde_json::from_str(raw).map_err(|e| format!("Invalid .aeuism: {e}"))?;
        if let Some(header) = doc.header {
            header
                .validate(Some(ae_plugin_api::UiAssetKind::StateMachine))
                .map_err(|e| format!("Invalid .aeuism header: {e}"))?;
        }
        if doc.nodes.is_empty() {
            return Err(".aeuism contains no state nodes".to_owned());
        }
        let normal = doc
            .nodes
            .iter()
            .find(|n| n.state == UiVisualState::Normal)
            .map_or(doc.nodes[0].snapshot, |n| n.snapshot);
        let mut sm = Self::new(normal);
        for node in doc.nodes {
            sm.define_state(node.state, node.snapshot);
        }
        for tr in doc.transitions {
            sm.add_transition(tr);
        }
        Ok(sm)
    }

    /// Registers a transition duration/curve override for `(from, to)`.
    pub fn add_transition(&mut self, spec: UiStateTransitionSpec) {
        self.transitions.push(spec);
    }

    /// Returns currently targeted [`UiVisualState`].
    #[must_use]
    pub fn active_state(&self) -> &UiVisualState {
        &self.active_state
    }

    /// Returns current interpolated [`UiStateSnapshot`].
    #[must_use]
    pub const fn current_snapshot(&self) -> UiStateSnapshot {
        UiStateSnapshot {
            translation: [self.tx.current, self.ty.current],
            scale: [self.sx.current, self.sy.current],
            rotation_deg: self.rot.current,
            alpha: self.alpha.current,
            color: [
                self.color_rgba[0].current,
                self.color_rgba[1].current,
                self.color_rgba[2].current,
                self.color_rgba[3].current,
            ],
        }
    }

    /// Interrupts any active transition and blends smoothly from the live interpolated state toward
    /// `next_state` (or snaps instantaneously when `reduce_motion` is `true`).
    pub fn transition_to(&mut self, next_state: UiVisualState, reduce_motion: bool) -> bool {
        let Some(&target) = self.states.get(&next_state) else {
            return false;
        };
        let (dur, easing) = self.resolve_transition_rule(&next_state);
        self.active_state = next_state;

        self.tx
            .retarget(target.translation[0], dur, easing, reduce_motion);
        self.ty
            .retarget(target.translation[1], dur, easing, reduce_motion);
        self.sx
            .retarget(target.scale[0], dur, easing, reduce_motion);
        self.sy
            .retarget(target.scale[1], dur, easing, reduce_motion);
        self.rot
            .retarget(target.rotation_deg, dur, easing, reduce_motion);
        self.alpha
            .retarget(target.alpha, dur, easing, reduce_motion);
        for idx in 0..4 {
            self.color_rgba[idx].retarget(target.color[idx], dur, easing, reduce_motion);
        }
        true
    }

    /// Advances all channel tweens by `dt_sec` (snapping cleanly when `reduce_motion` is `true`).
    pub fn step(&mut self, dt_sec: f32, reduce_motion: bool) -> UiStateSnapshot {
        let _ = self.tx.step(dt_sec, reduce_motion);
        let _ = self.ty.step(dt_sec, reduce_motion);
        let _ = self.sx.step(dt_sec, reduce_motion);
        let _ = self.sy.step(dt_sec, reduce_motion);
        let _ = self.rot.step(dt_sec, reduce_motion);
        let _ = self.alpha.step(dt_sec, reduce_motion);
        for ch in &mut self.color_rgba {
            let _ = ch.step(dt_sec, reduce_motion);
        }
        self.current_snapshot()
    }

    fn resolve_transition_rule(&self, next_state: &UiVisualState) -> (f32, UiEasing) {
        if let Some(exact) = self
            .transitions
            .iter()
            .find(|r| r.from.as_ref() == Some(&self.active_state) && &r.to == next_state)
        {
            return (exact.duration_sec, exact.easing);
        }
        if let Some(wildcard) = self
            .transitions
            .iter()
            .find(|r| r.from.is_none() && &r.to == next_state)
        {
            return (wildcard.duration_sec, wildcard.easing);
        }
        (self.default_duration_sec, self.default_easing)
    }
}

/// Deterministic stagger schedule computing per-child entrance progress for ordered lists/grids.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiStaggerConfig {
    /// Delay added between consecutive sibling indices (`>= 0.0`).
    pub step_delay_sec: f32,
    /// Animation duration of each individual child item (`>= 0.0`).
    pub item_duration_sec: f32,
    /// Easing curve applied to each child's `[0.0..1.0]` span.
    pub easing: UiEasing,
}

impl Default for UiStaggerConfig {
    fn default() -> Self {
        Self {
            step_delay_sec: 0.04,
            item_duration_sec: 0.22,
            easing: UiEasing::CubicOut,
        }
    }
}

impl UiStaggerConfig {
    /// Evaluates eased progress `[0.0..1.0]` for child `index` at `elapsed_sec` (snaps to `1.0`
    /// immediately when `reduce_motion` is `true`).
    #[must_use]
    pub fn item_progress(&self, index: usize, elapsed_sec: f32, reduce_motion: bool) -> f32 {
        if reduce_motion {
            return 1.0;
        }
        let safe_elapsed = if elapsed_sec.is_finite() && elapsed_sec > 0.0 {
            elapsed_sec
        } else {
            0.0
        };
        let delay = if self.step_delay_sec.is_finite() && self.step_delay_sec >= 0.0 {
            self.step_delay_sec * (index as f32)
        } else {
            0.0
        };
        let dur = if self.item_duration_sec.is_finite() && self.item_duration_sec > 1e-6 {
            self.item_duration_sec
        } else {
            return if safe_elapsed >= delay { 1.0 } else { 0.0 };
        };
        let local_t = ((safe_elapsed - delay) / dur).clamp(0.0, 1.0);
        eval_easing(self.easing, local_t)
    }
}

/// Smooth shared-element layout rectangle morph between source and target UI frames across
/// screen/tab transitions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiSharedElementMorph {
    /// Origin rectangle captured before screen/tab switch.
    pub source_rect: UiRect,
    /// Destination rectangle on the incoming screen/tab.
    pub target_rect: UiRect,
    /// Morph duration in seconds.
    pub duration_sec: f32,
    /// Current elapsed morph time in seconds.
    pub elapsed_sec: f32,
    /// Curve shaping the rectangle interpolation.
    pub easing: UiEasing,
}

impl UiSharedElementMorph {
    /// Starts a shared-element morph between `source_rect` and `target_rect`.
    #[must_use]
    pub fn new(
        source_rect: UiRect,
        target_rect: UiRect,
        duration_sec: f32,
        easing: UiEasing,
    ) -> Self {
        Self {
            source_rect,
            target_rect,
            duration_sec: if duration_sec.is_finite() {
                duration_sec.max(0.0)
            } else {
                0.0
            },
            elapsed_sec: 0.0,
            easing,
        }
    }

    /// Advances the morph clock and returns the current interpolated [`UiRect`] (snapping directly
    /// to [`Self::target_rect`] when `reduce_motion` is `true`).
    pub fn step_rect(&mut self, dt_sec: f32, reduce_motion: bool) -> UiRect {
        if reduce_motion || self.duration_sec <= 1e-6 {
            self.elapsed_sec = self.duration_sec;
            return self.target_rect;
        }
        let safe_dt = if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            0.0
        };
        self.elapsed_sec = (self.elapsed_sec + safe_dt).min(self.duration_sec);
        let raw_t = (self.elapsed_sec / self.duration_sec).clamp(0.0, 1.0);
        let u = eval_easing(self.easing, raw_t);
        UiRect::new(
            self.source_rect.min_x + (self.target_rect.min_x - self.source_rect.min_x) * u,
            self.source_rect.min_y + (self.target_rect.min_y - self.source_rect.min_y) * u,
            self.source_rect.max_x + (self.target_rect.max_x - self.source_rect.max_x) * u,
            self.source_rect.max_y + (self.target_rect.max_y - self.source_rect.max_y) * u,
        )
    }
}
