// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Thin ECS state components for menu & overlay composite widgets (`UiDropdown`, `UiTabs`,
//! `UiTooltip`, `UiContextMenu`, `UiRadialMenu`).

use serde::{Deserialize, Serialize};

/// Thin ECS state component driving a composite `Dropdown` / `ComboBox` hierarchy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiDropdown {
    /// Accessible control name announcing the selector's purpose.
    pub label: String,
    /// Ordered selectable choice strings.
    pub options: Vec<String>,
    /// Active selected option index (`None` displays [`Self::placeholder`]).
    pub selected_index: Option<usize>,
    /// Prompt text shown when [`Self::selected_index`] is `None`.
    pub placeholder: String,
    /// Popup dropdown list expansion state.
    pub is_open: bool,
    /// Enables live search/filter input inside the expanded popup when `true`.
    pub filterable: bool,
    /// Active search query filter when [`Self::filterable`] is enabled.
    #[serde(default)]
    pub filter_text: String,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiDropdown {
    fn default() -> Self {
        Self::new(
            "Select",
            vec!["Option A".to_string(), "Option B".to_string()],
        )
    }
}

impl UiDropdown {
    /// Creates a closed dropdown populated with `options`.
    #[must_use]
    pub fn new(label: impl Into<String>, options: Vec<String>) -> Self {
        let selected_index = (!options.is_empty()).then_some(0);
        Self {
            label: label.into(),
            options,
            selected_index,
            placeholder: "Choose...".to_string(),
            is_open: false,
            filterable: false,
            filter_text: String::new(),
            is_enabled: true,
        }
    }

    /// Returns the active selected option text or `placeholder` if unselected/out of range.
    #[must_use]
    pub fn display_text(&self) -> &str {
        self.selected_index
            .and_then(|idx| self.options.get(idx))
            .map_or(self.placeholder.as_str(), String::as_str)
    }

    /// Selects `index` when valid and enabled, returning `true` when selection changed.
    pub fn select_index(&mut self, index: usize) -> bool {
        if !self.is_enabled || index >= self.options.len() || self.selected_index == Some(index) {
            return false;
        }
        self.selected_index = Some(index);
        true
    }
}

/// Thin ECS state component coordinating a tab strip and associated content pages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTabs {
    /// Accessible tablist landmark label.
    pub label: String,
    /// Ordered tab page header titles.
    pub tab_titles: Vec<String>,
    /// Zero-based active tab index clamped within `tab_titles.len()`.
    pub active_tab: usize,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiTabs {
    fn default() -> Self {
        Self::new("Tabs", vec!["General".to_string(), "Advanced".to_string()])
    }
}

impl UiTabs {
    /// Creates a tab container with `tab_titles` and initial `active_tab = 0`.
    #[must_use]
    pub fn new(label: impl Into<String>, tab_titles: Vec<String>) -> Self {
        Self {
            label: label.into(),
            tab_titles,
            active_tab: 0,
            is_enabled: true,
        }
    }

    /// Returns the currently active tab title, or `""` when empty.
    #[must_use]
    pub fn active_title(&self) -> &str {
        self.tab_titles
            .get(self.active_tab)
            .map_or("", String::as_str)
    }

    /// Selects tab `index` when valid and enabled, returning `true` when changed.
    pub fn select_tab(&mut self, index: usize) -> bool {
        if !self.is_enabled || index >= self.tab_titles.len() || self.active_tab == index {
            return false;
        }
        self.active_tab = index;
        true
    }
}

/// Delayed hover/focus tooltip bubble state attached to a host element or tooltip root.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiTooltip {
    /// Descriptive helper text shown inside the floating bubble.
    pub text: String,
    /// Delay in seconds before showing after hover begins (clamped `>= 0.0`).
    pub delay_sec: f32,
    /// Accumulated hover duration in seconds.
    #[serde(default)]
    pub elapsed_sec: f32,
    /// Current popup visibility flag.
    #[serde(default)]
    pub is_visible: bool,
    /// Tracks active pointer offset while hovered when `true`.
    #[serde(default = "default_true")]
    pub follow_pointer: bool,
    /// Maximum bubble text wrap width in logical pixels.
    #[serde(default = "default_tooltip_width")]
    pub max_width: f32,
    /// Enables or suppresses tooltip popup display.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiTooltip {
    fn default() -> Self {
        Self::new("Tooltip")
    }
}

impl UiTooltip {
    /// Constructs a tooltip with standard `0.45s` hover delay.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            delay_sec: 0.45,
            elapsed_sec: 0.0,
            is_visible: false,
            follow_pointer: true,
            max_width: default_tooltip_width(),
            is_enabled: true,
        }
    }

    /// Advances hover timer when `is_hovered` is `true`, returning `true` on visibility transition.
    pub fn step_hover(&mut self, is_hovered: bool, dt_sec: f32) -> bool {
        if !self.is_enabled || !is_hovered {
            let was = self.is_visible;
            self.elapsed_sec = 0.0;
            self.is_visible = false;
            return was;
        }
        if !dt_sec.is_finite() || dt_sec < 0.0 {
            return false;
        }
        let threshold = if self.delay_sec.is_finite() && self.delay_sec >= 0.0 {
            self.delay_sec
        } else {
            0.0
        };
        self.elapsed_sec += dt_sec;
        let next = self.elapsed_sec >= threshold;
        let changed = next != self.is_visible;
        self.is_visible = next;
        changed
    }
}

/// Action entry descriptor inside [`UiContextMenu`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiContextMenuItem {
    /// Action callback identifier emitted upon selection.
    pub id: String,
    /// Human-readable menu item label.
    pub label: String,
    /// Optional shortcut hint text (e.g. `"Ctrl+C"`).
    #[serde(default)]
    pub shortcut: String,
    /// Enables click and keyboard invocation when `true`.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
    /// Renders as non-interactive horizontal separator when `true`.
    #[serde(default)]
    pub is_separator: bool,
}

impl UiContextMenuItem {
    /// Creates an enabled actionable menu entry.
    #[must_use]
    pub fn action(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            shortcut: String::new(),
            is_enabled: true,
            is_separator: false,
        }
    }

    /// Creates a visual horizontal divider entry.
    #[must_use]
    pub fn separator() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            shortcut: String::new(),
            is_enabled: false,
            is_separator: true,
        }
    }
}

/// Thin ECS state component describing a popup right-click / anchor-relative context menu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiContextMenu {
    /// Accessible menu name.
    pub label: String,
    /// Ordered entries displayed when open.
    pub items: Vec<UiContextMenuItem>,
    /// Current popup open state.
    pub is_open: bool,
    /// Screen-space popup anchor coordinates `[x, y]` in logical pixels.
    pub anchor_position: [f32; 2],
    /// Currently hovered or keyboard-highlighted item index.
    #[serde(default)]
    pub hovered_index: Option<usize>,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiContextMenu {
    fn default() -> Self {
        Self::new(
            "Context Menu",
            vec![
                UiContextMenuItem::action("copy", "Copy"),
                UiContextMenuItem::action("paste", "Paste"),
            ],
        )
    }
}

impl UiContextMenu {
    /// Creates a closed context menu containing `items`.
    #[must_use]
    pub fn new(label: impl Into<String>, items: Vec<UiContextMenuItem>) -> Self {
        Self {
            label: label.into(),
            items,
            is_open: false,
            anchor_position: [0.0, 0.0],
            hovered_index: None,
            is_enabled: true,
        }
    }

    /// Opens the menu anchored at sanitized `[x, y]`, returning `true` when state changed.
    pub fn open_at(&mut self, pos: [f32; 2]) -> bool {
        if !self.is_enabled || !pos[0].is_finite() || !pos[1].is_finite() {
            return false;
        }
        let changed = !self.is_open || self.anchor_position != pos;
        self.anchor_position = pos;
        self.is_open = true;
        self.hovered_index = self
            .items
            .iter()
            .position(|i| !i.is_separator && i.is_enabled);
        changed
    }
}

/// Slice descriptor inside a [`UiRadialMenu`] pie ring.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiRadialMenuItem {
    /// Action callback identifier emitted upon confirmation.
    pub id: String,
    /// Visible and accessible label describing the pie sector.
    pub label: String,
    /// Optional icon registry key.
    #[serde(default)]
    pub icon_key: String,
    /// Enables sector selection when `true`.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl UiRadialMenuItem {
    /// Creates an enabled radial menu slice entry.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon_key: String::new(),
            is_enabled: true,
        }
    }
}

/// Thin ECS state component representing an angular pointer/stick-driven radial pie menu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiRadialMenu {
    /// Accessible menu name.
    pub label: String,
    /// Radial pie slices ordered clockwise starting at `+X` (`0` rad) or top (`-Y` offset).
    pub items: Vec<UiRadialMenuItem>,
    /// Current open state.
    pub is_open: bool,
    /// Center deadzone radius inside which no sector is selected (in logical pixels).
    pub deadzone_radius: f32,
    /// Outer visual pie ring radius in logical pixels.
    pub outer_radius: f32,
    /// Currently highlighted sector index (`None` inside deadzone).
    #[serde(default)]
    pub selected_sector: Option<usize>,
    /// Interactive enable flag.
    #[serde(default = "default_true")]
    pub is_enabled: bool,
}

impl Default for UiRadialMenu {
    fn default() -> Self {
        Self::new(
            "Radial Menu",
            vec![
                UiRadialMenuItem::new("north", "North"),
                UiRadialMenuItem::new("east", "East"),
                UiRadialMenuItem::new("south", "South"),
                UiRadialMenuItem::new("west", "West"),
            ],
        )
    }
}

impl UiRadialMenu {
    /// Creates a closed radial menu with standard `24 px` deadzone and `140 px` outer radius.
    #[must_use]
    pub fn new(label: impl Into<String>, items: Vec<UiRadialMenuItem>) -> Self {
        Self {
            label: label.into(),
            items,
            is_open: false,
            deadzone_radius: 24.0,
            outer_radius: 140.0,
            selected_sector: None,
            is_enabled: true,
        }
    }

    /// Resolves and selects the active pie sector from pointer/stick delta `[dx, dy]` relative
    /// to menu center, respecting [`Self::deadzone_radius`] and enabled flags.
    pub fn select_from_delta(&mut self, delta: [f32; 2]) -> Option<usize> {
        if !self.is_enabled
            || self.items.is_empty()
            || !delta[0].is_finite()
            || !delta[1].is_finite()
        {
            self.selected_sector = None;
            return None;
        }
        let dist = delta[0].hypot(delta[1]);
        let dz = if self.deadzone_radius.is_finite() && self.deadzone_radius >= 0.0 {
            self.deadzone_radius
        } else {
            0.0
        };
        if dist < dz {
            self.selected_sector = None;
            return None;
        }
        // Angle mapped clockwise starting at 12-o'clock (-Y = 0 rad).
        let angle = delta[0].atan2(-delta[1]).rem_euclid(std::f32::consts::TAU);
        let sector_span = std::f32::consts::TAU / (self.items.len() as f32);
        let idx = ((angle / sector_span).floor() as usize).min(self.items.len() - 1);
        if self.items[idx].is_enabled {
            self.selected_sector = Some(idx);
            Some(idx)
        } else {
            self.selected_sector = None;
            None
        }
    }
}

const fn default_true() -> bool {
    true
}

const fn default_tooltip_width() -> f32 {
    280.0
}
