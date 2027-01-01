// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Read/write inspection queries, schema discovery, and paused runtime snapshot editing
//! for [`crate::ScriptManager`].

use super::coordinator::ScriptManager;
use super::state::language_slot;
use crate::types::{ScriptPropertyDescriptor, ScriptRuntimeStatus, ScriptStateSnapshot};
use ae_ecs::{Entity, World};
use ae_plugin_api::{ScriptLanguageKind, ScriptPropertyValue, ScriptStack};

/// Read-only inspection snapshot for a single entity script attachment consumed by tooling UI.
///
/// Captures runtime health (`Idle` / `Running` / `Faulted`), hot-reload count, reflected
/// property schema descriptors (`group`, `Enum`, bounds), and optional paused runtime field state.
#[derive(Debug, Clone, PartialEq)]
pub struct EntityScriptAttachmentSnapshot {
    /// Unique identifier matching [`ae_plugin_api::ScriptAttachment::attachment_id`].
    pub attachment_id: u64,
    /// Runtime execution status for this `(entity, attachment_id)` instance.
    pub status: ScriptRuntimeStatus,
    /// Count of successful live hot-reloads completed in the current session.
    pub reload_count: u32,
    /// Exported property schema descriptors reported by WASM or Rhai module reflection.
    pub properties: Vec<ScriptPropertyDescriptor>,
    /// Live runtime field name/value pairs captured while Play simulation is paused.
    pub paused_fields: Vec<(String, ScriptPropertyValue)>,
}

impl ScriptManager {
    /// Pre-compiles unique enabled script modules referenced by [`ScriptStack`] components in
    /// `world` into their registered backend caches so entering Play mode avoids cold AST/module
    /// compilation stalls.
    ///
    /// Returns the number of unique modules successfully compiled. Missing files, empty paths,
    /// unregistered backends, and compilation failures are safely skipped without aborting
    /// remaining entries (errors are logged at `warn` level).
    pub fn prewarm_world_scripts(
        &mut self,
        world: &World,
        loader: &mut dyn FnMut(&str, ScriptLanguageKind) -> Option<Vec<u8>>,
    ) -> usize {
        let mut seen = std::collections::BTreeSet::new();
        let mut targets: Vec<(ScriptLanguageKind, String)> = Vec::new();
        for (_ent, stack) in world.query::<(Entity, &ScriptStack)>().iter() {
            for entry in &stack.entries {
                if !entry.enabled || entry.script_path.is_empty() {
                    continue;
                }
                let key = (language_slot(entry.language), entry.script_path.clone());
                if seen.insert(key) {
                    targets.push((entry.language, entry.script_path.clone()));
                }
            }
        }
        let mut warmed = 0usize;
        for (lang, path) in targets {
            let slot = language_slot(lang);
            let Some(backend) = self.backends[slot].as_deref_mut() else {
                continue;
            };
            let Some(bytes) = loader(&path, lang) else {
                continue;
            };
            match backend.load_module(&path, &bytes) {
                Ok(()) => warmed += 1,
                Err(err) => {
                    log::warn!("Skipping script prewarm for '{path}': {err}");
                }
            }
        }
        warmed
    }

    /// Queries exported [`ScriptPropertyDescriptor`]s for `(language, script_path)`, lazily
    /// loading the compiled module or Rhai source through `loader` if not yet cached.
    pub fn describe_properties(
        &mut self,
        language: ScriptLanguageKind,
        script_path: &str,
        loader: &mut dyn FnMut(&str, ScriptLanguageKind) -> Option<Vec<u8>>,
    ) -> Vec<ScriptPropertyDescriptor> {
        if script_path.is_empty() {
            return Vec::new();
        }
        let slot = language_slot(language);
        let Some(backend) = self.backends[slot].as_deref_mut() else {
            return Vec::new();
        };
        let mut props = backend.describe_properties(script_path);
        if props.is_empty()
            && let Some(bytes) = loader(script_path, language)
            && backend.load_module(script_path, &bytes).is_ok()
        {
            props = backend.describe_properties(script_path);
        }
        props
    }

    /// Exports live mutable fields `(field_name, value)` for active script `(entity_bits, attachment_id)`.
    ///
    /// Returns `None` when the instance is missing or faulted (`instance == None`).
    pub fn export_instance_snapshot(
        &mut self,
        entity_bits: u64,
        attachment_id: u64,
    ) -> Option<Vec<(String, ScriptPropertyValue)>> {
        let mut inst_handle = self
            .instances
            .get_mut(&(entity_bits, attachment_id))
            .filter(|i| !matches!(i.status, ScriptRuntimeStatus::Faulted { .. }))
            .and_then(|i| i.instance.take())?;

        let snapshot = inst_handle.export_fields(&mut self.host.symbols);
        let fields = snapshot
            .fields
            .into_iter()
            .filter_map(|(sym, val)| {
                self.host
                    .symbols
                    .resolve(sym)
                    .map(|name| (name.to_owned(), val))
            })
            .collect();

        if let Some(entry) = self.instances.get_mut(&(entity_bits, attachment_id)) {
            entry.instance = Some(inst_handle);
        }
        Some(fields)
    }

    /// Writes a single edited field `(field_name, value)` back into a live paused script instance's
    /// internal state via schema-resilient [`ScriptStateSnapshot`] import and updates live property cache.
    ///
    /// Returns `true` when the active instance exists and received the updated snapshot field.
    pub fn apply_paused_snapshot_field(
        &mut self,
        entity_bits: u64,
        attachment_id: u64,
        field_name: &str,
        value: ScriptPropertyValue,
    ) -> bool {
        if field_name.trim().is_empty() {
            return false;
        }
        let Some(mut inst_handle) = self
            .instances
            .get_mut(&(entity_bits, attachment_id))
            .filter(|i| !matches!(i.status, ScriptRuntimeStatus::Faulted { .. }))
            .and_then(|i| i.instance.take())
        else {
            return false;
        };

        let sym = self.host.symbols.intern(field_name);
        let mut snapshot = ScriptStateSnapshot::new();
        snapshot.insert(sym, value.clone());
        inst_handle.import_fields(&snapshot, &self.host.symbols);
        self.property_cache
            .set_property(entity_bits, attachment_id, field_name, value);

        if let Some(entry) = self.instances.get_mut(&(entity_bits, attachment_id)) {
            entry.instance = Some(inst_handle);
        }
        true
    }

    /// Collects complete UI inspection snapshots for every [`ae_plugin_api::ScriptAttachment`]
    /// on `entity`, resolving property schemas and optional paused runtime field snapshots.
    pub fn inspect_entity_attachments(
        &mut self,
        world: &World,
        entity: Entity,
        include_paused_fields: bool,
        loader: &mut dyn FnMut(&str, ScriptLanguageKind) -> Option<Vec<u8>>,
    ) -> Vec<EntityScriptAttachmentSnapshot> {
        let Ok(stack) = world.get_cloned::<ScriptStack>(entity) else {
            return Vec::new();
        };
        let entity_bits = entity.to_bits().get();
        let mut out = Vec::with_capacity(stack.entries.len());

        for entry in &stack.entries {
            let properties = self.describe_properties(entry.language, &entry.script_path, loader);
            let status = self
                .status_of(entity_bits, entry.attachment_id)
                .cloned()
                .unwrap_or_default();
            let reload_count = self
                .reload_count(entity_bits, entry.attachment_id)
                .unwrap_or(0);
            let paused_fields = if include_paused_fields {
                self.export_instance_snapshot(entity_bits, entry.attachment_id)
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            out.push(EntityScriptAttachmentSnapshot {
                attachment_id: entry.attachment_id,
                status,
                reload_count,
                properties,
                paused_fields,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{ScriptBackend, ScriptInstance};
    use crate::host_bridge::ScriptHostContext;
    use crate::symbols::SymbolInterner;
    use crate::types::{ScriptLifecyclePhase, ScriptPropertyKind};
    use ae_plugin_api::ScriptAttachment;
    use std::collections::HashMap;

    struct SnapshotDummyInstance {
        health: i64,
        speed: f32,
    }

    impl ScriptInstance for SnapshotDummyInstance {
        fn export_fields(&mut self, symbols: &mut SymbolInterner) -> ScriptStateSnapshot {
            let mut snap = ScriptStateSnapshot::new();
            snap.insert(
                symbols.intern("health"),
                ScriptPropertyValue::Int(self.health),
            );
            snap.insert(
                symbols.intern("speed"),
                ScriptPropertyValue::Float(self.speed),
            );
            snap
        }

        fn import_fields(&mut self, snapshot: &ScriptStateSnapshot, symbols: &SymbolInterner) {
            if let Some(sym) = symbols.get("health")
                && let Some(ScriptPropertyValue::Int(hp)) =
                    snapshot.get_matching(sym, &ScriptPropertyValue::Int(0))
            {
                self.health = *hp;
            }
            if let Some(sym) = symbols.get("speed")
                && let Some(ScriptPropertyValue::Float(spd)) =
                    snapshot.get_matching(sym, &ScriptPropertyValue::Float(0.0))
            {
                self.speed = *spd;
            }
        }

        fn invoke_lifecycle(
            &mut self,
            _phase: ScriptLifecyclePhase,
            _ctx: &mut ScriptHostContext<'_>,
        ) -> Result<(), String> {
            Ok(())
        }
    }

    struct SnapshotDummyBackend {
        loaded: HashMap<String, Vec<ScriptPropertyDescriptor>>,
    }

    impl ScriptBackend for SnapshotDummyBackend {
        fn language(&self) -> ScriptLanguageKind {
            ScriptLanguageKind::Rhai
        }

        fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String> {
            if bytes.is_empty() {
                return Err("empty module".to_owned());
            }
            self.loaded.insert(
                script_path.to_owned(),
                vec![ScriptPropertyDescriptor {
                    name: "move_speed".to_owned(),
                    group: Some("Movement".to_owned()),
                    kind: ScriptPropertyKind::Float,
                    default_value: ScriptPropertyValue::Float(5.0),
                    range: Some([0.0, 20.0]),
                    step: Some(0.5),
                    tooltip: None,
                }],
            );
            Ok(())
        }

        fn describe_properties(&mut self, script_path: &str) -> Vec<ScriptPropertyDescriptor> {
            self.loaded.get(script_path).cloned().unwrap_or_default()
        }

        fn instantiate(
            &mut self,
            script_path: &str,
            _entity_bits: u64,
            _attachment_id: u64,
        ) -> Result<Box<dyn ScriptInstance>, String> {
            if !self.loaded.contains_key(script_path) {
                return Err(format!("missing {script_path}"));
            }
            Ok(Box::new(SnapshotDummyInstance {
                health: 100,
                speed: 5.0,
            }))
        }
    }

    #[test]
    fn test_prewarm_world_scripts_deduplicates_and_skips_invalid_entries() {
        let mut world = World::new();
        let mut stack = ScriptStack::new();
        stack.push(ScriptAttachment::new(
            1,
            "Scripts/hero.rhai",
            ScriptLanguageKind::Rhai,
        ));
        stack.push(ScriptAttachment::new(
            2,
            "Scripts/hero.rhai",
            ScriptLanguageKind::Rhai,
        ));
        stack.push(ScriptAttachment::new(3, "", ScriptLanguageKind::Rhai));
        let mut disabled =
            ScriptAttachment::new(4, "Scripts/disabled.rhai", ScriptLanguageKind::Rhai);
        disabled.enabled = false;
        stack.push(disabled);
        stack.push(ScriptAttachment::new(
            5,
            "Scripts/bad.rhai",
            ScriptLanguageKind::Rhai,
        ));
        world.spawn((stack,));

        struct CountingBackend {
            loads: Vec<String>,
        }
        impl ScriptBackend for CountingBackend {
            fn language(&self) -> ScriptLanguageKind {
                ScriptLanguageKind::Rhai
            }
            fn load_module(&mut self, script_path: &str, bytes: &[u8]) -> Result<(), String> {
                if bytes == b"BAD" {
                    return Err("syntax error".to_string());
                }
                self.loads.push(script_path.to_string());
                Ok(())
            }
            fn instantiate(
                &mut self,
                _script_path: &str,
                _entity_bits: u64,
                _attachment_id: u64,
            ) -> Result<Box<dyn ScriptInstance>, String> {
                Err("unused".to_string())
            }
        }

        let mut mgr = ScriptManager::new();
        mgr.register_backend(Box::new(CountingBackend { loads: Vec::new() }));

        let mut fetch_count = 0usize;
        let mut loader = |path: &str, _lang: ScriptLanguageKind| {
            fetch_count += 1;
            match path {
                "Scripts/hero.rhai" => Some(b"OK".to_vec()),
                "Scripts/bad.rhai" => Some(b"BAD".to_vec()),
                _ => None,
            }
        };

        let warmed = mgr.prewarm_world_scripts(&world, &mut loader);
        assert_eq!(warmed, 1, "only hero.rhai should succeed once");
        assert_eq!(
            fetch_count, 2,
            "duplicate, empty, and disabled entries must be skipped before calling loader"
        );
    }

    #[test]
    fn test_inspect_and_edit_paused_snapshot_fields_and_negative_bounds() {
        let mut mgr = ScriptManager::new();
        mgr.register_backend(Box::new(SnapshotDummyBackend {
            loaded: HashMap::new(),
        }));

        let mut world = World::new();
        let mut stack = ScriptStack::new();
        stack.push(ScriptAttachment::new(
            77,
            "Scripts/hero.rhai",
            ScriptLanguageKind::Rhai,
        ));
        let ent = world.spawn((stack,));
        let ent_bits = ent.to_bits().get();

        // Lazy describe_properties works in Edit mode before Play starts.
        let mut loader = |path: &str, _lang: ScriptLanguageKind| {
            (path == "Scripts/hero.rhai").then(|| b"fn on_update() {}".to_vec())
        };
        let edit_snaps = mgr.inspect_entity_attachments(&world, ent, false, &mut loader);
        assert_eq!(edit_snaps.len(), 1);
        assert_eq!(edit_snaps[0].properties.len(), 1);
        assert!(edit_snaps[0].paused_fields.is_empty());

        // Sync live instance, then inspect & edit paused fields.
        mgr.sync_instances(&world, &mut loader);
        let paused_snaps = mgr.inspect_entity_attachments(&world, ent, true, &mut loader);
        assert_eq!(paused_snaps[0].paused_fields.len(), 2);

        assert!(mgr.apply_paused_snapshot_field(
            ent_bits,
            77,
            "health",
            ScriptPropertyValue::Int(42),
        ));
        let after = mgr
            .export_instance_snapshot(ent_bits, 77)
            .expect("snapshot available");
        assert!(after.contains(&("health".to_owned(), ScriptPropertyValue::Int(42))));

        // Negative cases: empty field name or unknown attachment return false / None.
        assert!(
            !mgr.apply_paused_snapshot_field(ent_bits, 77, "   ", ScriptPropertyValue::Int(1),)
        );
        assert!(!mgr.apply_paused_snapshot_field(
            ent_bits,
            999,
            "health",
            ScriptPropertyValue::Int(1),
        ));
        assert!(mgr.export_instance_snapshot(ent_bits, 999).is_none());
    }
}
