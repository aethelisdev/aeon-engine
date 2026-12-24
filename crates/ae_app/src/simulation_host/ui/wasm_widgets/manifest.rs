// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! VFS manifest loader booting declarative sandboxed WASM UI widgets listed in
//! `Config/wasm_widgets.json` directly into [`WasmWidgetRegistryHost`].

use super::patch_apply::WasmPatchContext;
use super::registry::WasmWidgetRegistryHost;
use ae_ecs::Entity;
use ae_plugin_api::{EntityGuid, Name, UiCanvas, UiElement};
use ae_scripting_wasm::WasmSandboxLimits;
use ae_world::VfsProvider;
use serde::{Deserialize, Serialize};

/// Default VFS path storing declarative WASM UI widget boot entries.
pub const WASM_WIDGETS_MANIFEST_PATH: &str = "Config/wasm_widgets.json";

/// Single widget boot record decoded from `Config/wasm_widgets.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WasmWidgetManifestEntry {
    /// Logical widget identifier registered inside [`WasmWidgetRegistryHost`].
    pub widget_id: String,
    /// Virtual path to the compiled `.wasm` module inside the active [`VfsProvider`].
    pub wasm_path: String,
    /// Optional target [`EntityGuid`] raw value; spawns a new root entity when absent or missing.
    pub target_entity_guid: Option<u128>,
    /// Optional fuel budget overriding [`WasmSandboxLimits::default`].
    pub fuel_limit: Option<u64>,
}

/// Summary emitted by [`load_wasm_widgets_from_vfs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WasmWidgetManifestReport {
    /// Number of WASM widgets compiled and applied onto `ctx.world`.
    pub loaded: usize,
    /// Number of manifest entries skipped due to I/O, validation, or sandbox errors.
    pub failed: usize,
}

fn find_entity_by_guid(world: &ae_ecs::World, guid: u128) -> Option<Entity> {
    world
        .query::<(Entity, &EntityGuid)>()
        .iter()
        .find(|(_, g)| g.0 == guid)
        .map(|(e, _)| e)
}

fn resolve_or_spawn_root(world: &mut ae_ecs::World, entry: &WasmWidgetManifestEntry) -> Entity {
    if let Some(guid) = entry.target_entity_guid
        && let Some(existing) = find_entity_by_guid(world, guid)
    {
        return existing;
    }
    let has_canvas = world.query::<&UiCanvas>().iter().next().is_some();
    let entity = world.spawn((UiElement::default(), Name(entry.widget_id.clone())));
    if !has_canvas {
        let _ = world.insert_one(entity, UiCanvas::default());
    }
    if let Some(guid) = entry.target_entity_guid {
        let _ = world.insert_one(entity, EntityGuid(guid));
    }
    entity
}

/// Reads optional `Config/wasm_widgets.json` from `vfs`, compiling and applying every valid
/// `.wasm` widget entry onto `host` and `ctx`.
pub fn load_wasm_widgets_from_vfs(
    vfs: &dyn VfsProvider,
    host: &mut WasmWidgetRegistryHost,
    ctx: &mut WasmPatchContext<'_>,
) -> WasmWidgetManifestReport {
    let Ok(raw) = vfs.read_bytes(WASM_WIDGETS_MANIFEST_PATH) else {
        return WasmWidgetManifestReport::default();
    };
    let Ok(text) = std::str::from_utf8(&raw) else {
        log::warn!("Ignoring non-UTF8 {WASM_WIDGETS_MANIFEST_PATH}");
        return WasmWidgetManifestReport::default();
    };
    let entries: Vec<WasmWidgetManifestEntry> = match serde_json::from_str(text) {
        Ok(parsed) => parsed,
        Err(err) => {
            log::warn!("Ignoring invalid {WASM_WIDGETS_MANIFEST_PATH}: {err}");
            return WasmWidgetManifestReport::default();
        }
    };
    let mut report = WasmWidgetManifestReport::default();
    for entry in entries {
        if entry.widget_id.trim().is_empty() || entry.wasm_path.trim().is_empty() {
            report.failed += 1;
            continue;
        }
        let Ok(bytes) = vfs.read_bytes(&entry.wasm_path) else {
            log::warn!(
                "Failed to read WASM widget '{}' from '{}'",
                entry.widget_id,
                entry.wasm_path
            );
            report.failed += 1;
            continue;
        };
        let mut limits = WasmSandboxLimits::default();
        if let Some(fuel) = entry.fuel_limit {
            limits.max_fuel_per_call = fuel;
        }
        let root_entity = resolve_or_spawn_root(ctx.world, &entry);
        match host.load_widget_and_apply(ctx, &entry.widget_id, &bytes, root_entity, limits) {
            Ok(_) => report.loaded += 1,
            Err(err) => {
                log::warn!("Failed to boot WASM widget '{}': {err}", entry.widget_id);
                report.failed += 1;
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_world::{AssetKind, PakBuilder, PakCodec, PakMemoryVfsProvider};

    fn pak_with(path: &str, bytes: &[u8]) -> PakMemoryVfsProvider {
        let mut builder = PakBuilder::new();
        builder.add_asset(path, AssetKind::Unknown, PakCodec::Raw, bytes.to_vec());
        let bytes = builder.build_to_vec().expect("build pak");
        PakMemoryVfsProvider::from_bytes(bytes).expect("open pak")
    }

    #[test]
    fn wasm_manifest_handles_missing_invalid_and_empty_entries() {
        let mut world = ae_ecs::World::new();
        let registry = ae_ui::core::reflection::UiWidgetRegistry::new();
        let mut host = WasmWidgetRegistryHost::new();
        let mut ctx = WasmPatchContext {
            world: &mut world,
            widget_registry: &registry,
            dirty_tracker: None,
        };

        let empty_vfs = pak_with("Config/other.json", b"{}");
        assert_eq!(
            load_wasm_widgets_from_vfs(&empty_vfs, &mut host, &mut ctx),
            WasmWidgetManifestReport::default()
        );

        let corrupt_vfs = pak_with(WASM_WIDGETS_MANIFEST_PATH, b"{not-json");
        assert_eq!(
            load_wasm_widgets_from_vfs(&corrupt_vfs, &mut host, &mut ctx),
            WasmWidgetManifestReport::default()
        );

        let bad_entry_json = br#"[
            {"widget_id": "", "wasm_path": "UI/a.wasm", "target_entity_guid": null, "fuel_limit": null},
            {"widget_id": "missing", "wasm_path": "UI/nope.wasm", "target_entity_guid": 42, "fuel_limit": 1000}
        ]"#;
        let bad_entry_vfs = pak_with(WASM_WIDGETS_MANIFEST_PATH, bad_entry_json);
        let report = load_wasm_widgets_from_vfs(&bad_entry_vfs, &mut host, &mut ctx);
        assert_eq!(report.loaded, 0);
        assert_eq!(report.failed, 2);
    }
}
