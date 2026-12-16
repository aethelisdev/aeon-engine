// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deferred FIFO runtime UI extension commands ([`UiScriptCommand`]) pushed cleanly through
//! [`ExtensionCommandQueue`] without modifying [`crate::ScriptCommand`] (`Rule 17.1`).

use super::types::{UiScriptLayerKind, UiScriptValue};
use crate::extensions::{ExtensionCommand, ExtensionCommandQueue};
use crate::symbols::{SymbolId, SymbolInterner};

/// Deferred UI mutation command executed by `ae_app` at script phase end in strict FIFO order.
#[derive(Debug, Clone, PartialEq)]
pub enum UiScriptCommand {
    /// Updates a ViewModel property (`vm_name`, `prop_path`) inside `UiViewModel`.
    SetViewModelProp {
        /// ViewModel namespace identifier (e.g., `"hud"`).
        vm_name: String,
        /// Property key inside ViewModel (e.g., `"hp"`).
        prop_path: String,
        /// New property value.
        value: UiScriptValue,
    },
    /// Clears all items from a ViewModel observable collection.
    ClearCollection {
        /// ViewModel namespace identifier.
        vm_name: String,
        /// Collection key inside ViewModel.
        collection: String,
    },
    /// Appends a keyed item with `"label"` and `"value"` fields into an observable collection.
    PushCollectionItem {
        /// ViewModel namespace identifier.
        vm_name: String,
        /// Collection key inside ViewModel.
        collection: String,
        /// Stable unique item key.
        item_key: String,
        /// Display label field (`"label"`).
        label: String,
        /// Numeric scalar value field (`"value"`).
        value: f32,
    },
    /// Removes a keyed item from an observable collection.
    RemoveCollectionItem {
        /// ViewModel namespace identifier.
        vm_name: String,
        /// Collection key inside ViewModel.
        collection: String,
        /// Item key to remove.
        item_key: String,
    },
    /// Truncates or pads a placeholder-keyed collection count.
    SetCollectionCount {
        /// ViewModel namespace identifier.
        vm_name: String,
        /// Collection key inside ViewModel.
        collection: String,
        /// Target item count.
        count: usize,
    },
    /// Pushes a screen route onto `UiScreenFlowController`.
    PushScreen {
        /// Target route name.
        route: String,
    },
    /// Pops the topmost screen route from `UiScreenFlowController`.
    PopScreen,
    /// Replaces the topmost screen route atomically in `UiScreenFlowController`.
    ReplaceTopScreen {
        /// Replacement route name.
        route: String,
    },
    /// Pushes an overlay/menu/modal root entity onto `UiLayerStack`.
    PushLayer {
        /// Root UI entity packed bits.
        entity_bits: u64,
        /// Layer tier (`Game`..`Toast`).
        layer: UiScriptLayerKind,
        /// Whether clicking outside the layer auto-dismisses it.
        dismiss_outside: bool,
    },
    /// Removes an active entity layer from `UiLayerStack`.
    PopLayer {
        /// Root UI entity packed bits.
        entity_bits: u64,
    },
    /// Assigns (or clears when `entity_bits == 0`) active keyboard/gamepad focus for `player_index`.
    SetFocus {
        /// Local player index (`0..4`).
        player_index: u8,
        /// Target focusable entity bits (`0` clears focus).
        entity_bits: u64,
    },
    /// Sets a reflected widget property via `UiWidgetRegistry::set_prop`.
    SetWidgetProp {
        /// Target widget entity packed bits.
        entity_bits: u64,
        /// Registered widget type name (e.g., `"UiSlider"`, `"UiText"`).
        widget_type: String,
        /// Reflected property descriptor name.
        prop_name: String,
        /// Value assigned onto widget property.
        value: UiScriptValue,
    },
    /// Toggles `UiElement::visible` cleanly and tags layout/paint dirty.
    SetVisible {
        /// Target `UiElement` entity packed bits.
        entity_bits: u64,
        /// New visibility state.
        visible: bool,
    },
    /// Starts or replays a named UI animation clip targeting `entity_bits`.
    PlayAnim {
        /// Target UI entity packed bits.
        entity_bits: u64,
        /// Animation clip name identifier.
        clip_name: String,
    },
    /// Stops a playing UI animation clip targeting `entity_bits`.
    StopAnim {
        /// Target UI entity packed bits.
        entity_bits: u64,
        /// Animation clip name identifier.
        clip_name: String,
    },
    /// Switches active UI theme preset (`UiStyleEngine`) within one frame.
    SetTheme {
        /// Registered theme identifier.
        theme_name: String,
    },
    /// Switches active localization locale (`UiLocalizationManager`) within one frame.
    SetLocale {
        /// Registered locale code (e.g., `"tr-TR"`).
        locale_code: String,
    },
    /// Updates total item count on a `UiVirtualList` entity.
    SetVirtualListCount {
        /// `UiVirtualList` entity packed bits.
        entity_bits: u64,
        /// New item count.
        count: usize,
    },
    /// Scrolls a `UiVirtualList` so logical row `index` is visible.
    ScrollVirtualListTo {
        /// `UiVirtualList` entity packed bits.
        entity_bits: u64,
        /// Zero-based item index to bring into viewport.
        index: usize,
    },
    /// Emits a declarative `TriggerAction` event into the UI action graph executor.
    TriggerAction {
        /// Source/target UI entity packed bits.
        entity_bits: u64,
        /// Logical action name.
        action_name: String,
    },
}

impl ExtensionCommand for UiScriptCommand {
    fn remap_symbols(&mut self, _resolve: &mut dyn FnMut(SymbolId) -> SymbolId) {}

    fn push_resolved(
        self: Box<Self>,
        _symbols: &SymbolInterner,
        queue: &mut ExtensionCommandQueue,
    ) {
        queue.push(*self);
    }
}
