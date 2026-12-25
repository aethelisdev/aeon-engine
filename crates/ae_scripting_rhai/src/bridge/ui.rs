// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Rhai UI read queries routed cleanly onto [`ae_scripting::UiReadCache`] layered with
//! per-lane [`ae_scripting::UiWriteShadow`].

use super::ops::RhaiHostQueryResult;
use ae_scripting::{
    ScriptHostContext, UiReadCache, UiScriptValue, UiWriteShadow, resolve_ui_collection_len,
    resolve_ui_focus, resolve_ui_is_screen_open, resolve_ui_locale, resolve_ui_screen_depth,
    resolve_ui_theme, resolve_ui_top_screen, resolve_ui_vm_prop_ref, resolve_ui_widget_prop_ref,
};

/// Synchronous UI read queries executed cleanly over `UiReadCache` + `UiWriteShadow`.
#[derive(Debug, Clone)]
pub enum RhaiUiQuery {
    /// Reads boolean ViewModel property `(vm, prop)`.
    VmGetBool {
        /// ViewModel container name.
        vm: String,
        /// Property key/path inside ViewModel.
        prop: String,
    },
    /// Reads signed 64-bit integer ViewModel property `(vm, prop)`.
    VmGetInt {
        /// ViewModel container name.
        vm: String,
        /// Property key/path inside ViewModel.
        prop: String,
    },
    /// Reads 32-bit float ViewModel property `(vm, prop)`.
    VmGetFloat {
        /// ViewModel container name.
        vm: String,
        /// Property key/path inside ViewModel.
        prop: String,
    },
    /// Reads string ViewModel property `(vm, prop)`.
    VmGetString {
        /// ViewModel container name.
        vm: String,
        /// Property key/path inside ViewModel.
        prop: String,
    },
    /// Reads RGBA color `[f32; 4]` ViewModel property `(vm, prop)`.
    VmGetColor {
        /// ViewModel container name.
        vm: String,
        /// Property key/path inside ViewModel.
        prop: String,
    },
    /// Reads observable collection item count `(vm, collection)`.
    VmCollectionLen {
        /// ViewModel container name.
        vm: String,
        /// Collection key inside ViewModel.
        collection: String,
    },
    /// Reads active top ScreenFlow route string (`None` when empty).
    FlowTop,
    /// Reads ScreenFlow stack depth.
    FlowDepth,
    /// Checks whether `route` is open inside ScreenFlow stack.
    FlowIsOpen {
        /// Target ScreenFlow route identifier.
        route: String,
    },
    /// Reads active focused entity bits (`0` if unfocused) for local player `player`.
    FocusGet {
        /// Zero-based local player index.
        player: usize,
    },
    /// Reads widget boolean reflected property `(entity_bits, prop)`.
    WidgetGetBool {
        /// Target widget entity bits.
        entity_bits: u64,
        /// Widget property name.
        prop: String,
    },
    /// Reads widget float reflected property `(entity_bits, prop)`.
    WidgetGetFloat {
        /// Target widget entity bits.
        entity_bits: u64,
        /// Widget property name.
        prop: String,
    },
    /// Reads widget string reflected property `(entity_bits, prop)`.
    WidgetGetString {
        /// Target widget entity bits.
        entity_bits: u64,
        /// Widget property name.
        prop: String,
    },
    /// Reads widget RGBA color `[f32; 4]` reflected property `(entity_bits, prop)`.
    WidgetGetColor {
        /// Target widget entity bits.
        entity_bits: u64,
        /// Widget property name.
        prop: String,
    },
    /// Reads active UI theme preset identifier.
    ThemeGet,
    /// Reads active UI locale string.
    LocaleGet,
}

/// Evaluates [`RhaiUiQuery`] against `ctx` and optional per-lane `shadow`.
pub(super) fn resolve_ui_query(
    q: RhaiUiQuery,
    ctx: &ScriptHostContext<'_>,
    shadow: Option<&UiWriteShadow>,
) -> RhaiHostQueryResult {
    let cache = ctx.read.extensions.and_then(|e| e.get::<UiReadCache>());
    match q {
        RhaiUiQuery::VmGetBool { vm, prop } => RhaiHostQueryResult::OptBool(
            resolve_ui_vm_prop_ref(&vm, &prop, cache, shadow).and_then(UiScriptValue::as_bool),
        ),
        RhaiUiQuery::VmGetInt { vm, prop } => RhaiHostQueryResult::OptInt64(
            resolve_ui_vm_prop_ref(&vm, &prop, cache, shadow).and_then(UiScriptValue::as_int),
        ),
        RhaiUiQuery::VmGetFloat { vm, prop } => RhaiHostQueryResult::OptFloat(
            resolve_ui_vm_prop_ref(&vm, &prop, cache, shadow).and_then(UiScriptValue::as_float),
        ),
        RhaiUiQuery::VmGetString { vm, prop } => {
            let val = resolve_ui_vm_prop_ref(&vm, &prop, cache, shadow).and_then(|v| match v {
                UiScriptValue::Text(s) => Some(s.clone()),
                _ => None,
            });
            RhaiHostQueryResult::OptText(val)
        }
        RhaiUiQuery::VmGetColor { vm, prop } => RhaiHostQueryResult::OptVec4(
            resolve_ui_vm_prop_ref(&vm, &prop, cache, shadow).and_then(UiScriptValue::as_color),
        ),
        RhaiUiQuery::VmCollectionLen { vm, collection } => {
            let len = resolve_ui_collection_len(&vm, &collection, cache, shadow);
            RhaiHostQueryResult::Int(i64::try_from(len).unwrap_or(i64::MAX))
        }
        RhaiUiQuery::FlowTop => RhaiHostQueryResult::OptText(resolve_ui_top_screen(cache, shadow)),
        RhaiUiQuery::FlowDepth => {
            let depth = resolve_ui_screen_depth(cache, shadow);
            RhaiHostQueryResult::Int(i64::try_from(depth).unwrap_or(i64::MAX))
        }
        RhaiUiQuery::FlowIsOpen { route } => {
            RhaiHostQueryResult::Bool(resolve_ui_is_screen_open(&route, cache, shadow))
        }
        RhaiUiQuery::FocusGet { player } => {
            RhaiHostQueryResult::EntityBits(resolve_ui_focus(player, cache, shadow))
        }
        RhaiUiQuery::WidgetGetBool { entity_bits, prop } => RhaiHostQueryResult::OptBool(
            resolve_ui_widget_prop_ref(entity_bits, &prop, cache, shadow)
                .and_then(UiScriptValue::as_bool),
        ),
        RhaiUiQuery::WidgetGetFloat { entity_bits, prop } => RhaiHostQueryResult::OptFloat(
            resolve_ui_widget_prop_ref(entity_bits, &prop, cache, shadow)
                .and_then(UiScriptValue::as_float),
        ),
        RhaiUiQuery::WidgetGetString { entity_bits, prop } => {
            let val =
                resolve_ui_widget_prop_ref(entity_bits, &prop, cache, shadow).and_then(
                    |v| match v {
                        UiScriptValue::Text(s) => Some(s.clone()),
                        _ => None,
                    },
                );
            RhaiHostQueryResult::OptText(val)
        }
        RhaiUiQuery::WidgetGetColor { entity_bits, prop } => RhaiHostQueryResult::OptVec4(
            resolve_ui_widget_prop_ref(entity_bits, &prop, cache, shadow)
                .and_then(UiScriptValue::as_color),
        ),
        RhaiUiQuery::ThemeGet => RhaiHostQueryResult::Text(resolve_ui_theme(cache, shadow)),
        RhaiUiQuery::LocaleGet => RhaiHostQueryResult::Text(resolve_ui_locale(cache, shadow)),
    }
}
