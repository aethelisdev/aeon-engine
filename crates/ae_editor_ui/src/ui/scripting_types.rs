// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Scripting editor UI status snapshots, schema/budget frames, `.aedata` inspection containers,
//! and declarative scripting actions routed between `ae_editor_ui` and `ae_editor_app`.

use std::path::PathBuf;

static EMPTY_SCRIPT_BUDGET: ae_scripting::ScriptBudgetSnapshot =
    ae_scripting::ScriptBudgetSnapshot {
        total_exec_us: 0,
        total_instances: 0,
        total_faulted: 0,
        per_file: Vec::new(),
    };

/// Supported guest script languages created via the editor Asset Browser menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CreateScriptLanguage {
    /// Compiled `#![no_std]` Rust WebAssembly component crate under `Scripts/crates/`.
    Rust,
    /// Dynamic interpreted Rhai behavior script (`.rhai`).
    Rhai,
}

/// Live scripting toolchain & Play-pause state forwarded per frame to the top menu bar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EditorScriptingStatus {
    /// `true` when editor Play simulation is locked paused via the top-bar Pause button.
    pub is_play_paused: bool,
    /// `true` while a background `Scripts/` Rust-to-WASM compilation pass is running.
    pub is_script_compiling: bool,
}

/// Loaded `.aedata` shared data asset document prepared by the host for Inspector editing.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptDataInspectorEntry {
    /// Workspace or filesystem path pointing to the `.aedata` file.
    pub path: PathBuf,
    /// Validated decoded [`ae_plugin_api::ScriptDataAsset`] or decode error message.
    pub asset: Result<ae_plugin_api::ScriptDataAsset, String>,
}

/// Read-only per-frame scripting context supplied by `ae_editor_app` to `ae_editor_ui`.
///
/// Unifies top-bar compilation state, entity script attachment schemas/snapshots, per-file CPU
/// budget telemetry, active `.aedata` inspection document, and WASM runtime preference.
#[derive(Debug, Clone, Copy)]
pub struct EditorScriptingContext<'a> {
    /// Live compilation and Play-pause status flags.
    pub status: EditorScriptingStatus,
    /// Configured WASM virtual machine backend preference.
    pub wasm_vm_preference: ae_scripting::WasmVmPreference,
    /// Whether desktop `Wasmtime` Cranelift JIT support is compiled into the active binary.
    pub wasmtime_available: bool,
    /// Schema/health/snapshot state for scripts attached to the currently selected entity.
    pub entity_scripts: &'a [ae_scripting::EntityScriptAttachmentSnapshot],
    /// Latest per-file scripting CPU budget snapshot for the `Stats` panel.
    pub budget: &'a ae_scripting::ScriptBudgetSnapshot,
    /// Active `.aedata` file open for editing inside the Inspector panel, if any.
    pub inspected_script_data: Option<&'a ScriptDataInspectorEntry>,
}

impl Default for EditorScriptingContext<'static> {
    fn default() -> Self {
        Self {
            status: EditorScriptingStatus::default(),
            wasm_vm_preference: ae_scripting::WasmVmPreference::Auto,
            wasmtime_available: false,
            entity_scripts: &[],
            budget: &EMPTY_SCRIPT_BUDGET,
            inspected_script_data: None,
        }
    }
}

/// Declarative scripting, snapshot, `.aedata`, and runtime preference actions emitted by editor UI.
#[derive(Debug, Clone)]
pub enum ScriptInspectorAction {
    /// Appends a script attachment (`script_path`, `language`) onto `entity`'s [`ae_plugin_api::ScriptStack`].
    AttachScript {
        /// Target entity receiving the new script attachment.
        entity: ae_ecs::Entity,
        /// Workspace-relative `.wasm` or `.rhai` path.
        script_path: String,
        /// Explicit guest runtime language.
        language: ae_plugin_api::ScriptLanguageKind,
    },
    /// Opens an OS file picker to select and attach a `.wasm` or `.rhai` script onto `entity`.
    PickAndAttachScript {
        /// Target entity receiving the chosen script attachment.
        entity: ae_ecs::Entity,
    },
    /// Triggers edit-time `on_validate` execution for `(entity, attachment_id)`.
    ValidateAttachment {
        /// Entity owning the edited [`ae_plugin_api::ScriptStack`].
        entity: ae_ecs::Entity,
        /// Identifier of the modified attachment.
        attachment_id: u64,
    },
    /// Clears a `Faulted` runtime status on `(entity, attachment_id)` so execution can resume.
    ResetFault {
        /// Entity owning the faulted script instance.
        entity: ae_ecs::Entity,
        /// Identifier of the faulted attachment.
        attachment_id: u64,
    },
    /// Forces a fresh disk/VFS byte reload and module swap for `(entity, attachment_id)`.
    ReloadAttachment {
        /// Entity owning the attachment to reload.
        entity: ae_ecs::Entity,
        /// Identifier of the attachment to reload.
        attachment_id: u64,
    },
    /// Mutates a live runtime field on a paused script instance during Play mode.
    UpdatePausedField {
        /// Entity owning the paused script instance.
        entity: ae_ecs::Entity,
        /// Target script attachment identifier.
        attachment_id: u64,
        /// Exported field name inside the script snapshot.
        field_name: String,
        /// Replacement runtime property value.
        value: ae_plugin_api::ScriptPropertyValue,
    },
    /// Opens an OS file picker to assign an `AssetPath` exported script property override.
    PickAssetPathProperty {
        /// Entity owning the script attachment.
        entity: ae_ecs::Entity,
        /// Target script attachment identifier.
        attachment_id: u64,
        /// Property key inside [`ae_plugin_api::ScriptAttachment::overrides`].
        prop_name: String,
    },
    /// Loads and focuses a shared `.aedata` data asset inside the Inspector panel.
    InspectScriptDataAsset(PathBuf),
    /// Dismisses the `.aedata` editor target to return Inspector focus to ECS selection.
    CloseScriptDataInspector,
    /// Validates and saves an edited `.aedata` document back to disk, invalidating runtime cache.
    SaveScriptDataAsset {
        /// Destination filesystem path for the `.aedata` file.
        path: PathBuf,
        /// Updated shared script data table.
        asset: ae_plugin_api::ScriptDataAsset,
    },
    /// Updates the preferred WASM virtual machine backend in `Preferences -> Scripting`.
    SetWasmVmPreference(ae_scripting::WasmVmPreference),
}
