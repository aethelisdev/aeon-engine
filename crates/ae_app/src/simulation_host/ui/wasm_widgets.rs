// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Named registry host for sandboxed WASM UI widgets with ECS patch application and
//! mtime-polled atomic hot-reload.

mod manifest;
mod patch_apply;
mod registry;

pub use manifest::{
    WASM_WIDGETS_MANIFEST_PATH, WasmWidgetManifestEntry, WasmWidgetManifestReport,
    load_wasm_widgets_from_vfs,
};
pub use patch_apply::{WasmPatchContext, WasmWidgetInstanceNodes, apply_template_patch_to_world};
pub use registry::{
    DEFAULT_WASM_POLL_INTERVAL_SEC, DEFAULT_WASM_WIDGET_PRIMITIVES, WasmWidgetRegistryHost,
    WasmWidgetReloadReport,
};
