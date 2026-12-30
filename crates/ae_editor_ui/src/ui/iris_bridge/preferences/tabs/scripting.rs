// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Scripting Preferences Tab
//!
//! Configures the active WebAssembly runtime backend ([`WasmVmPreference`]), toggles
//! [`EngineModule::Scripting`], and displays active scripting sandbox telemetry declaratively.

use super::PREF_COMBO_LAYOUT;
use crate::ui::scripting_types::ScriptInspectorAction;
use crate::ui::types::EngineUiAction;
use ae_core::modules::EngineModule;
use ae_scripting::WasmVmPreference;
use irisui::prelude::*;
use irisui::widgets::declarative::scope::WrappedLabelDescriptor;
use irisui::workbench::ActionBus;
use std::collections::HashSet;

const WASM_PREF_LABELS: [&str; 3] = [
    "Auto (Wasmtime Desktop / Wasmi Mobile)",
    "Wasmi (Portable Bytecode)",
    "Wasmtime (Cranelift JIT)",
];

#[inline]
const fn wasm_pref_to_index(pref: WasmVmPreference) -> usize {
    match pref {
        WasmVmPreference::Auto => 0,
        WasmVmPreference::Wasmi => 1,
        WasmVmPreference::Wasmtime => 2,
    }
}

#[inline]
const fn index_to_wasm_pref(idx: usize) -> WasmVmPreference {
    match idx {
        1 => WasmVmPreference::Wasmi,
        2 => WasmVmPreference::Wasmtime,
        _ => WasmVmPreference::Auto,
    }
}

/// Builds the Scripting preferences tab content declaratively via [`UiScope`].
pub fn build_scripting_tab(
    scope: &mut UiScope<'_>,
    wasm_pref: WasmVmPreference,
    wasmtime_available: bool,
    enabled_modules: &HashSet<EngineModule>,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    scope.section_heading(
        Some(UiIcon::Atlas(crate::ui::iris_bridge::icons::ICON_SCRIPT)),
        "Scripting Runtime & Sandboxes",
        "Configure the polyglot Rust WASM + Rhai runtime backends, execution safety toggle, and JIT availability.",
    );

    scope.collapsing_section(
        "pref.scripting.runtime",
        None,
        "WebAssembly & Scripting Engine",
        true,
        |sec| {
            sec.prop_toggle(
                "Enable Scripting Execution (EngineModule::Scripting)",
                enabled_modules.contains(&EngineModule::Scripting),
                || action_bus.emit(EngineUiAction::ToggleModule(EngineModule::Scripting)),
            );

            sec.enum_combobox(
                ComboBoxMapConfig::new(
                    "WASM VM Backend:",
                    wasm_pref_to_index(wasm_pref),
                    &WASM_PREF_LABELS,
                )
                .with_layout(PREF_COMBO_LAYOUT),
                index_to_wasm_pref,
                |next| {
                    action_bus.emit(EngineUiAction::ScriptInspector(
                        ScriptInspectorAction::SetWasmVmPreference(next),
                    ));
                },
            );

            sec.labeled_status(
                "Wasmtime JIT Support:",
                if wasmtime_available {
                    "Compiled In (64 MiB Reserve / 64 KiB Guard)"
                } else {
                    "Not Compiled (Wasmi Fallback Active)"
                },
                if wasmtime_available {
                    sec.theme().success
                } else {
                    sec.theme().warning
                },
            );
        },
    );

    scope.collapsing_section(
        "pref.scripting.toolchain",
        None,
        "Hot-Reload & Developer Tooling",
        true,
        |sec| {
            sec.label_styled_passive_wrapped(
                "ScriptingToolchainInfo",
                "Rust crates under Scripts/crates/ compile automatically via cargo (--target wasm32-unknown-unknown) preserving host timers, signals, and schema-matched field snapshots across reloads.",
                WrappedLabelDescriptor::new(
                    11.0,
                    sec.theme().text_muted,
                    Style::new().margin_insets(Insets::new(2.0, 0.0, 4.0, 0.0)),
                ),
            );
            sec.label_styled_passive_wrapped(
                "ScriptingRhaiInfo",
                "Rhai (.rhai) scripts hot-reload ASTs in 0 ms and support interactive Watch/REPL evaluation on paused entities as well as click-to-open line jumps via $VISUAL / $EDITOR.",
                WrappedLabelDescriptor::new(
                    11.0,
                    sec.theme().text_muted,
                    Style::new(),
                ),
            );
        },
    );
}
