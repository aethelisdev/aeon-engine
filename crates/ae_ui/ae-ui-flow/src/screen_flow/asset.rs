// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Versioned text `.aeuiflow` schema (`UiFlowAsset`), transition input policies, screen
//! descriptors, and route declarations validated against [`UiAssetKind::Flow`].

use crate::layers::UiLayerKind;
use ae_plugin_api::{AssetGuid, UiAssetHeader, UiAssetHeaderError, UiAssetKind};
use ae_ui_reactive::animation::UiEasing;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt;

/// Policy controlling how new navigation requests behave while a screen transition is animating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TransitionInputPolicy {
    /// Rejects incoming navigation commands until the active transition finishes (anti-spam lock).
    #[default]
    BlockDuringTransition,
    /// Reverses an in-flight push/pop transition cleanly from its current interpolated progress.
    AllowCancelAndReverse,
    /// Buffers incoming navigation commands into a bounded queue executed when the active transition ends.
    QueueNext,
}

/// Duration, curve, and input-gating configuration for a screen transition animation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct UiFlowTransitionSpec {
    /// Transition duration in seconds (`0.0` = instant cut; snapped immediately under `ReduceMotion`).
    pub duration_sec: f32,
    /// Easing curve evaluating normalized `[0.0..1.0]` transition progress.
    pub easing: UiEasing,
    /// Policy governing navigation inputs received mid-transition.
    pub input_policy: TransitionInputPolicy,
}

impl Default for UiFlowTransitionSpec {
    fn default() -> Self {
        Self {
            duration_sec: 0.25,
            easing: UiEasing::CubicOut,
            input_policy: TransitionInputPolicy::BlockDuringTransition,
        }
    }
}

/// Edge transition mode declared on a [`UiFlowRoute`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum UiFlowNavMode {
    /// Pushes `to_screen` onto the navigation stack above the current top screen.
    #[default]
    Push,
    /// Swaps the current top screen with `to_screen` after transitioning out.
    Replace,
    /// Pops the current top screen back toward the preceding stack entry.
    Pop,
}

/// Declarative screen node definition persisted inside a `.aeuiflow` asset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiScreenDescriptor {
    /// Unique logical identifier (e.g., `"main_menu"`, `"settings_modal"`).
    pub screen_id: String,
    /// Optional `.aeuitree` or `.aeuitemplate` UI hierarchy asset GUID instantiated for this screen.
    pub template_asset: Option<AssetGuid>,
    /// Presentation tier assigned when pushed onto `UiLayerStack`.
    pub layer: UiLayerKind,
    /// Asset GUIDs emitted via `PreloadRequested` prior to entering this screen.
    #[serde(default)]
    pub preload_assets: Vec<AssetGuid>,
    /// Emits `UnloadRequested` for [`Self::preload_assets`] once this screen exits completely.
    #[serde(default)]
    pub unload_assets_on_exit: bool,
    /// Permits hardware/UI `Back` action to pop this screen from the navigation stack.
    #[serde(default = "default_true")]
    pub allow_back: bool,
    /// Traps keyboard/gamepad focus inside this screen while active atop the stack.
    #[serde(default)]
    pub traps_focus: bool,
    /// Automatically pops when clicking outside this screen's layer subtree.
    #[serde(default)]
    pub dismiss_on_outside_click: bool,
}

const fn default_true() -> bool {
    true
}

impl UiScreenDescriptor {
    /// Creates a minimal screen descriptor with `Menu` defaults (`allow_back = true`).
    #[must_use]
    pub fn new(screen_id: impl Into<String>, layer: UiLayerKind) -> Self {
        Self {
            screen_id: screen_id.into(),
            template_asset: None,
            layer,
            preload_assets: Vec::new(),
            unload_assets_on_exit: false,
            allow_back: true,
            traps_focus: matches!(layer, UiLayerKind::Modal | UiLayerKind::Menu),
            dismiss_on_outside_click: false,
        }
    }
}

/// Trigger-named transition edge connecting two screen nodes inside [`UiFlowAsset`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiFlowRoute {
    /// Source screen identifier required to match this route.
    pub from_screen: String,
    /// Named navigation trigger (e.g., `"open_settings"`, `"confirm"`).
    pub trigger: String,
    /// Destination screen identifier for `Push` and `Replace` modes.
    pub to_screen: String,
    /// Navigation stack operation executed when matched.
    pub mode: UiFlowNavMode,
    /// Optional route-specific transition override falling back to [`UiFlowAsset::default_transition`].
    pub transition: Option<UiFlowTransitionSpec>,
}

/// Validation or decoding error returned when loading a `.aeuiflow` [`UiFlowAsset`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UiFlowError {
    /// JSON parsing or serialization error.
    Serde(String),
    /// Invalid header version or mismatched [`UiAssetKind::Flow`].
    Header(UiAssetHeaderError),
    /// Two screen descriptors shared the same `screen_id` or used an empty ID.
    DuplicateOrEmptyScreenId(String),
    /// [`UiFlowAsset::initial_screen`] did not match any registered [`UiScreenDescriptor`].
    MissingInitialScreen(String),
    /// A route referenced an undefined `from_screen` or `to_screen`.
    InvalidRouteTarget(String),
    /// A transition duration was `NaN`, infinite, or negative.
    InvalidTransitionDuration,
}

impl fmt::Display for UiFlowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Serde(msg) => write!(f, ".aeuiflow serialization error: {msg}"),
            Self::Header(err) => write!(f, ".aeuiflow header error: {err}"),
            Self::DuplicateOrEmptyScreenId(id) => {
                write!(f, ".aeuiflow has empty or duplicate screen_id '{id}'")
            }
            Self::MissingInitialScreen(id) => {
                write!(f, ".aeuiflow initial_screen '{id}' is not defined")
            }
            Self::InvalidRouteTarget(msg) => {
                write!(f, ".aeuiflow route references undefined screen '{msg}'")
            }
            Self::InvalidTransitionDuration => {
                write!(f, ".aeuiflow transition duration must be finite and >= 0.0")
            }
        }
    }
}

impl std::error::Error for UiFlowError {}

/// Versioned `.aeuiflow` screen navigation graph persisted as canonical text JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiFlowAsset {
    /// Canonical asset version header (`UiAssetKind::Flow`).
    pub header: UiAssetHeader,
    /// Screen automatically pushed when initializing a controller from this graph.
    pub initial_screen: String,
    /// Default transition duration, curve, and anti-spam input policy.
    pub default_transition: UiFlowTransitionSpec,
    /// All screens registered inside this flow graph.
    pub screens: Vec<UiScreenDescriptor>,
    /// Trigger-based routes connecting registered screens.
    pub routes: Vec<UiFlowRoute>,
}

impl UiFlowAsset {
    /// Creates an empty valid flow graph targeting `initial_screen`.
    #[must_use]
    pub fn new(
        initial_screen: impl Into<String>,
        screens: Vec<UiScreenDescriptor>,
        routes: Vec<UiFlowRoute>,
    ) -> Self {
        Self {
            header: UiAssetHeader::new(UiAssetKind::Flow),
            initial_screen: initial_screen.into(),
            default_transition: UiFlowTransitionSpec::default(),
            screens,
            routes,
        }
    }

    /// Validates header integrity, transition durations, unique screen IDs, initial screen
    /// membership, and route targets.
    ///
    /// # Errors
    /// Returns [`UiFlowError`] on any schema or referential integrity violation.
    pub fn validate(&self) -> Result<(), UiFlowError> {
        self.header
            .validate(Some(UiAssetKind::Flow))
            .map_err(UiFlowError::Header)?;
        validate_transition_spec(self.default_transition)?;

        let mut ids = BTreeSet::new();
        for screen in &self.screens {
            if screen.screen_id.is_empty() || !ids.insert(screen.screen_id.as_str()) {
                return Err(UiFlowError::DuplicateOrEmptyScreenId(
                    screen.screen_id.clone(),
                ));
            }
        }
        if !ids.contains(self.initial_screen.as_str()) {
            return Err(UiFlowError::MissingInitialScreen(
                self.initial_screen.clone(),
            ));
        }

        for route in &self.routes {
            if !ids.contains(route.from_screen.as_str()) {
                return Err(UiFlowError::InvalidRouteTarget(route.from_screen.clone()));
            }
            if !matches!(route.mode, UiFlowNavMode::Pop) && !ids.contains(route.to_screen.as_str())
            {
                return Err(UiFlowError::InvalidRouteTarget(route.to_screen.clone()));
            }
            if let Some(spec) = route.transition {
                validate_transition_spec(spec)?;
            }
        }
        Ok(())
    }

    /// Looks up a screen descriptor by `screen_id`.
    #[must_use]
    pub fn screen(&self, screen_id: &str) -> Option<&UiScreenDescriptor> {
        self.screens.iter().find(|s| s.screen_id == screen_id)
    }

    /// Serializes this `.aeuiflow` graph to canonical indented JSON.
    ///
    /// # Errors
    /// Returns [`UiFlowError::Serde`] if encoding fails.
    pub fn to_json(&self) -> Result<String, UiFlowError> {
        serde_json::to_string_pretty(self).map_err(|e| UiFlowError::Serde(e.to_string()))
    }

    /// Parses and validates a `.aeuiflow` JSON document.
    ///
    /// # Errors
    /// Returns [`UiFlowError`] on syntax failure, bad header version/kind, or broken route references.
    pub fn from_json(json: &str) -> Result<Self, UiFlowError> {
        let parsed: Self =
            serde_json::from_str(json).map_err(|e| UiFlowError::Serde(e.to_string()))?;
        parsed.validate()?;
        Ok(parsed)
    }
}

#[inline]
fn validate_transition_spec(spec: UiFlowTransitionSpec) -> Result<(), UiFlowError> {
    if !spec.duration_sec.is_finite() || spec.duration_sec < 0.0 {
        return Err(UiFlowError::InvalidTransitionDuration);
    }
    Ok(())
}
