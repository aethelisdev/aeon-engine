// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure UI scripting value types, layer/drag enums, color sanitization, and extension hook events
//! decoupled from concrete `ae-ui-*` crates (`Rule 17.1`).

/// ABI value kind discriminant shared across C-ABI WASM bindings (`0..=6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum UiScriptPropKind {
    /// Boolean scalar (`0` / `1`).
    Bool = 0,
    /// Signed 64-bit integer scalar.
    Int = 1,
    /// 32-bit floating-point scalar.
    Float = 2,
    /// 2D vector `[x, y]`.
    Vec2 = 3,
    /// 3D vector `[x, y, z]`.
    Vec3 = 4,
    /// Linear/sRGB RGBA color `[r, g, b, a]`.
    Color = 5,
    /// UTF-8 string value.
    Text = 6,
}

/// Canonical script-facing value mapped cleanly onto runtime UI ViewModel / Widget properties.
#[derive(Debug, Clone, PartialEq)]
pub enum UiScriptValue {
    /// Boolean property value.
    Bool(bool),
    /// Signed 64-bit integer value.
    Int(i64),
    /// Finite 32-bit float value.
    Float(f32),
    /// Finite 2D vector `[x, y]`.
    Vec2([f32; 2]),
    /// Finite 3D vector `[x, y, z]`.
    Vec3([f32; 3]),
    /// Clamped RGBA color `[r, g, b, a]` in `[0.0, 1.0]`.
    Color([f32; 4]),
    /// UTF-8 string payload.
    Text(String),
}

impl UiScriptValue {
    /// Returns the canonical [`UiScriptPropKind`] tag for this variant.
    #[must_use]
    pub const fn kind(&self) -> UiScriptPropKind {
        match self {
            Self::Bool(_) => UiScriptPropKind::Bool,
            Self::Int(_) => UiScriptPropKind::Int,
            Self::Float(_) => UiScriptPropKind::Float,
            Self::Vec2(_) => UiScriptPropKind::Vec2,
            Self::Vec3(_) => UiScriptPropKind::Vec3,
            Self::Color(_) => UiScriptPropKind::Color,
            Self::Text(_) => UiScriptPropKind::Text,
        }
    }

    /// Extracts boolean value (`None` if mismatched).
    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Extracts signed integer value (`None` if mismatched).
    #[must_use]
    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            _ => None,
        }
    }

    /// Extracts numeric `f32` (`Float` or lossless-range `Int` cast).
    #[must_use]
    pub const fn as_float(&self) -> Option<f32> {
        match self {
            Self::Float(v) => Some(*v),
            Self::Int(v) => Some(*v as f32),
            _ => None,
        }
    }

    /// Extracts RGBA color `[f32; 4]`.
    #[must_use]
    pub const fn as_color(&self) -> Option<[f32; 4]> {
        match self {
            Self::Color(c) => Some(*c),
            _ => None,
        }
    }

    /// Extracts string slice (`None` if not [`Self::Text`]).
    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Text(s) => Some(s.as_str()),
            _ => None,
        }
    }
}

/// UI presentation layer tier passed from scripts (`0..=6`, matching `UiLayerKind` `0..=5` + `Tooltip`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum UiScriptLayerKind {
    /// Persistent HUD / gameplay layer (`0`, maps to `UiLayerKind::Game`).
    Game = 0,
    /// Full-screen or pause menu stack layer (`1`, maps to `UiLayerKind::Menu`).
    Menu = 1,
    /// Persistent non-blocking overlay bars / HUD telemetry (`2`, maps to `UiLayerKind::Overlay`).
    Overlay = 2,
    /// Context menu / dropdown flyout (`3`, maps to `UiLayerKind::Popup`).
    Popup = 3,
    /// Focus-trapping blocking modal dialog (`4`, maps to `UiLayerKind::Modal`).
    Modal = 4,
    /// Non-blocking transient notification toast (`5`, maps to `UiLayerKind::Toast`).
    Toast = 5,
    /// Hover/focus tooltip overlay (`6`, maps to `UiLayerKind::Popup` tier).
    Tooltip = 6,
}

impl UiScriptLayerKind {
    /// Decodes a canonical `u32` ABI layer tag (`0..=6`).
    #[must_use]
    pub const fn from_abi(raw: u32) -> Option<Self> {
        match raw {
            0 => Some(Self::Game),
            1 => Some(Self::Menu),
            2 => Some(Self::Overlay),
            3 => Some(Self::Popup),
            4 => Some(Self::Modal),
            5 => Some(Self::Toast),
            6 => Some(Self::Tooltip),
            _ => None,
        }
    }
}

/// Drag-and-drop lifecycle phase delivered through [`UiScriptEvent::DragEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum UiScriptDragKind {
    /// Drag operation initiated from source node (`0`).
    Start = 0,
    /// Drag payload moved onto a drop candidate (`1`).
    Over = 1,
    /// Drag payload accepted and dropped onto target (`2`).
    Drop = 2,
    /// Drag cancelled (`3`).
    Cancel = 3,
}

/// UI interaction and lifecycle events routed to entity scripts via
/// [`crate::ScriptInstance::invoke_extension_hook`].
#[derive(Debug, Clone, PartialEq)]
pub enum UiScriptEvent {
    /// Button/interactive node activated (`on_ui_click`).
    Click {
        /// Entity owning the clicked UI widget (`target` and default script receiver).
        entity_bits: u64,
    },
    /// Pointer or touch contact pressed down on an interactive UI node (`on_ui_pointer_down`).
    PointerDown {
        /// Entity owning the pressed UI widget (`target` and default script receiver).
        entity_bits: u64,
        /// Zero-based pointer button (`0` for primary mouse button and touch contacts).
        button: u8,
    },
    /// Pointer or touch contact released from a previously pressed UI node (`on_ui_pointer_up`).
    PointerUp {
        /// Entity owning the released UI widget (`target` and default script receiver).
        entity_bits: u64,
        /// Zero-based pointer button (`0` for primary mouse button and touch contacts).
        button: u8,
    },
    /// Widget value mutated (`on_ui_value_changed`).
    ValueChanged {
        /// Entity owning the widget.
        entity_bits: u64,
        /// Canonical widget type identifier (e.g., `"UiSlider"`).
        widget_type: String,
        /// Changed reflected property name (e.g., `"value"`, `"checked"`).
        property: String,
        /// New reflected value payload.
        value: UiScriptValue,
    },
    /// Text input submitted (`on_ui_submit`).
    Submit {
        /// Entity owning `UiTextInput`.
        entity_bits: u64,
        /// Submitted text content.
        text: String,
    },
    /// Focus gained or lost (`on_ui_focus`).
    FocusChanged {
        /// Entity gaining or losing focus.
        entity_bits: u64,
        /// `true` on focus enter, `false` on focus exit.
        focused: bool,
        /// Local player index (`0..4`).
        player_index: u8,
    },
    /// ScreenFlow route entered or exited (`on_ui_screen_transition`).
    ScreenTransition {
        /// Script entity receiving this notification (or target screen root entity).
        listener_entity_bits: u64,
        /// Screen route identifier.
        route: String,
        /// `true` on enter, `false` on exit.
        entered: bool,
    },
    /// Drag-drop interaction callback (`on_ui_drag`).
    DragEvent {
        /// Drag source entity bits.
        source_bits: u64,
        /// Target candidate/drop entity bits (`0` if none).
        target_bits: u64,
        /// Drag lifecycle phase.
        kind: UiScriptDragKind,
        /// Logical drag payload key/type string.
        payload_key: String,
    },
    /// Triggered named UI action (`on_ui_action`).
    ActionTriggered {
        /// Entity emitting or targeted by the action.
        entity_bits: u64,
        /// Action identifier string.
        action_name: String,
    },
    /// VirtualList item slot bound to a logical data index (`on_ui_list_bind`).
    VirtualListBindItem {
        /// `UiVirtualList` container entity bits.
        list_entity_bits: u64,
        /// Pooled slot row entity bits.
        item_entity_bits: u64,
        /// Logical zero-based data row index.
        data_index: usize,
        /// Bound observable item key.
        data_key: String,
    },
}

impl UiScriptEvent {
    /// Returns the primary target entity bits used to route this hook via
    /// [`crate::ScriptManager::dispatch_extension_hooks`].
    #[must_use]
    pub const fn target_entity_bits(&self) -> u64 {
        match self {
            Self::Click { entity_bits }
            | Self::PointerDown { entity_bits, .. }
            | Self::PointerUp { entity_bits, .. }
            | Self::ValueChanged { entity_bits, .. }
            | Self::Submit { entity_bits, .. }
            | Self::FocusChanged { entity_bits, .. }
            | Self::ActionTriggered { entity_bits, .. } => *entity_bits,
            Self::ScreenTransition {
                listener_entity_bits,
                ..
            } => *listener_entity_bits,
            Self::DragEvent {
                source_bits,
                target_bits,
                kind,
                ..
            } => match kind {
                UiScriptDragKind::Over | UiScriptDragKind::Drop if *target_bits != 0 => {
                    *target_bits
                }
                _ => *source_bits,
            },
            Self::VirtualListBindItem {
                list_entity_bits, ..
            } => *list_entity_bits,
        }
    }
}

/// Clamps finite RGBA channels to `[0.0, 1.0]`, returning `None` on non-finite input.
#[must_use]
pub const fn sanitize_ui_color(rgba: [f32; 4]) -> Option<[f32; 4]> {
    if !(rgba[0].is_finite() && rgba[1].is_finite() && rgba[2].is_finite() && rgba[3].is_finite()) {
        return None;
    }
    Some([
        rgba[0].clamp(0.0, 1.0),
        rgba[1].clamp(0.0, 1.0),
        rgba[2].clamp(0.0, 1.0),
        rgba[3].clamp(0.0, 1.0),
    ])
}
