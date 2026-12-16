// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Accessibility and screen-reader semantic projection types produced by [`UiWidget::semantics`](super::UiWidget::semantics).
//!
//! Designed as a backend-neutral contract mapped directly to OS accessibility bridges (`U4.3`)
//! without introducing platform dependencies into `ae_ui_core`.

use ae_ecs::{Component, Entity, World};
use serde::{Deserialize, Serialize};

/// Canonical accessibility role classifying the interactive or structural function of a UI widget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash, Serialize, Deserialize)]
pub enum UiSemanticRole {
    /// Unclassified element or custom container without interactive role.
    #[default]
    Unknown,
    /// Generic layout or panel container.
    Container,
    /// Logical group of related controls (e.g. radio group).
    Group,
    /// Named landmark region.
    Region,
    /// Static or dynamic display text label.
    Label,
    /// Decorative or informative image surface.
    Image,
    /// Push action button.
    Button,
    /// Binary or tri-state check box.
    CheckBox,
    /// Mutually exclusive radio option.
    RadioButton,
    /// Binary on/off toggle switch.
    ToggleSwitch,
    /// Continuous numeric range slider.
    Slider,
    /// Discrete numeric stepper input.
    SpinBox,
    /// Read-only completion gauge or meter.
    ProgressBar,
    /// Single-line or multi-line editable text box.
    TextInput,
    /// Drop-down selection control.
    ComboBox,
    /// Container managing tab headers.
    TabList,
    /// Individual selectable tab page header.
    Tab,
    /// Popup or bar menu container.
    Menu,
    /// Actionable menu item.
    MenuItem,
    /// Floating hover/focus tooltip bubble.
    Tooltip,
    /// Modal or overlay dialog box.
    Dialog,
    /// Scrollable viewport region.
    ScrollView,
    /// Linear item list container.
    List,
    /// Individual item inside a list.
    ListItem,
    /// Hierarchical expandable tree container.
    Tree,
    /// Individual node inside a tree container.
    TreeItem,
    /// Multi-column data grid container.
    Table,
    /// Individual cell inside a table row.
    Cell,
    /// Navigable hyperlink span.
    Link,
    /// Section heading (`heading_level` `1..=6`).
    Heading,
    /// Interactive color selection widget.
    ColorPicker,
    /// Input action key-rebinding widget.
    Keybind,
}

/// Checked state projected for toggleable, checkbox, radio, or tri-state tree/table controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiSemanticChecked {
    /// Control is unchecked (`false`).
    False,
    /// Control is checked (`true`).
    True,
    /// Control represents a mixed/indeterminate group state.
    Mixed,
}

impl From<bool> for UiSemanticChecked {
    fn from(value: bool) -> Self {
        if value { Self::True } else { Self::False }
    }
}

/// Read-only evaluation context passed to [`UiWidget::semantics`](super::UiWidget::semantics).
pub struct UiWidgetContext<'a> {
    /// Entity owning the queried widget component.
    pub entity: Entity,
    /// Read-only ECS world containing ancestor groups, labels, or linked nodes.
    pub world: &'a World,
    /// Combined ancestor + local interactability (`false` forces `disabled = true`).
    pub interactable: bool,
    /// Effective visibility resolved down the canvas hierarchy.
    pub visible: bool,
}

impl<'a> UiWidgetContext<'a> {
    /// Constructs an interactable, visible semantic evaluation context for `entity`.
    #[must_use]
    pub const fn new(entity: Entity, world: &'a World) -> Self {
        Self {
            entity,
            world,
            interactable: true,
            visible: true,
        }
    }

    /// Sets effective interactability inherited from parent [`UiCanvasGroup`](ae_plugin_api::UiCanvasGroup)s.
    #[must_use]
    pub const fn with_interactable(mut self, interactable: bool) -> Self {
        self.interactable = interactable;
        self
    }

    /// Sets effective visibility inherited down the hierarchy.
    #[must_use]
    pub const fn with_visible(mut self, visible: bool) -> Self {
        self.visible = visible;
        self
    }

    /// Safely inspects another component `T` on [`Self::entity`] without `RefCell` wrappers.
    #[must_use]
    pub fn inspect_self<T: Component, R>(&self, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.world.inspect::<T, _>(self.entity, f).ok()
    }
}

/// Backend-agnostic accessibility semantics projected by every widget implementing [`UiWidget`](super::UiWidget).
///
/// Matches the canonical fields consumed by `AccessKit` projection (`U4.3`) and Inspector/Debugger tools (`U7.1`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiSemantics {
    /// Semantic control classification.
    pub role: UiSemanticRole,
    /// Accessible name spoken by screen readers or shown in accessibility trees.
    pub label: String,
    /// Optional human-readable current value string (e.g. `"75%"` or input text).
    pub value: Option<String>,
    /// Optional checked state for checkboxes, switches, and radio options.
    pub checked: Option<UiSemanticChecked>,
    /// Optional expansion state for dropdowns, accordions, and tree items.
    pub expanded: Option<bool>,
    /// `true` when interaction is disabled locally or by an ancestor `UiCanvasGroup`.
    pub disabled: bool,
    /// Heading hierarchy rank in `1..=6` when `role == UiSemanticRole::Heading`.
    pub heading_level: Option<u8>,
    /// Optional numeric gauge tuple `[min, max, current]` for sliders, spinboxes, and progress bars.
    pub value_range: Option<[f32; 3]>,
}

impl UiSemantics {
    /// Constructs baseline semantics with `role` and all optional fields unset.
    #[must_use]
    pub fn new(role: UiSemanticRole) -> Self {
        Self {
            role,
            ..Self::default()
        }
    }

    /// Assigns the accessible label text.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Assigns the accessible value string.
    #[must_use]
    pub fn with_value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Assigns a boolean checked state.
    #[must_use]
    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = Some(UiSemanticChecked::from(checked));
        self
    }

    /// Assigns a tri-state checked status (`False`, `True`, or `Mixed`).
    #[must_use]
    pub fn with_checked_state(mut self, state: UiSemanticChecked) -> Self {
        self.checked = Some(state);
        self
    }

    /// Assigns the collapsible expansion state.
    #[must_use]
    pub fn with_expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    /// Marks the control disabled (`disabled || !ctx.interactable`).
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Assigns a heading rank clamped strictly to the standard `1..=6` range.
    #[must_use]
    pub fn with_heading_level(mut self, level: u8) -> Self {
        self.heading_level = Some(level.clamp(1, 6));
        self
    }

    /// Attaches numeric gauge `[min, max, current]` bounds if all three components are finite.
    #[must_use]
    pub fn with_value_range(mut self, min: f32, max: f32, current: f32) -> Self {
        if min.is_finite() && max.is_finite() && current.is_finite() {
            let lo = min.min(max);
            let hi = min.max(max);
            self.value_range = Some([lo, hi, current.clamp(lo, hi)]);
        }
        self
    }
}
