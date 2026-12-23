// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Zero-`unsafe` procedural derive macro crate generating [`UiWidget`] implementations and explicit
//! `UiWidgetRegistry` registration helpers for static Rust custom UI widgets.
//!
//! # Supported Attributes
//! - Struct-level `#[ui_widget(name = "...", role = "Button", schema_version = 1, label_field = "label", crate_path = "::ae_ui_core")]`
//! - Field-level `#[ui_prop(display = "...", category = "...", read_only, range(0.0, 100.0), step = 1.0, layout, text)]`

mod codegen;
mod parse;

use proc_macro::TokenStream;
use syn::{DeriveInput, parse_macro_input};

/// Derives `ae_ui_core::contract::UiWidget` and generates an explicit
/// `pub fn register_ui_widget(registry: &mut UiWidgetRegistry)` helper.
#[proc_macro_derive(UiWidget, attributes(ui_widget, ui_prop))]
pub fn derive_ui_widget(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    match parse::parse_widget_spec(&input) {
        Ok(spec) => codegen::expand_ui_widget(&spec).into(),
        Err(err) => err.to_compile_error().into(),
    }
}
