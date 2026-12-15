// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Data-driven scripting components (`ScriptStack`, `ScriptAttachment`, `ScriptTag`) and
//! serializable property values for multi-language entity logic.

use crate::identity::EntityGuid;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Supported script execution runtime for a [`ScriptAttachment`].
///
/// Stored explicitly so dispatch never relies on filename substring heuristics.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ScriptLanguageKind {
    /// Compiled WebAssembly (`wasm32`) module executed via the sandboxed WASM runtime.
    #[default]
    Wasm,
    /// Embedded Rhai script source compiled directly to an isolated AST/Scope.
    Rhai,
}

/// Strongly typed scalar, vector, asset, or entity-reference value shared between
/// Inspector overrides, hot-reload field snapshots, and cross-script property queries.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ScriptPropertyValue {
    /// Boolean flag value.
    Bool(bool),
    /// Signed 64-bit integer value.
    Int(i64),
    /// Single-precision floating-point value.
    Float(f32),
    /// 3D Cartesian vector (`[x, y, z]`).
    Vec3([f32; 3]),
    /// Linear/sRGB RGBA color tuple (`[r, g, b, a]`).
    ColorRgba([f32; 4]),
    /// Persistent entity reference remapped automatically across prefab instantiation.
    EntityGuid(EntityGuid),
    /// Normalized virtual asset or prefab path.
    AssetPath(String),
    /// Zero-based discriminant index into an exported enum property's variant list.
    Enum {
        /// Active variant index.
        selected: u32,
    },
}

impl ScriptPropertyValue {
    /// Returns a coarse discriminant identifying whether two [`ScriptPropertyValue`]s share
    /// the same runtime storage variant (used for schema-evolution-safe snapshot matching).
    #[must_use]
    pub fn same_variant_kind(&self, other: &Self) -> bool {
        core::mem::discriminant(self) == core::mem::discriminant(other)
    }
}

/// Single script binding entry stored inside an entity's [`ScriptStack`].
///
/// Holds persistent VFS asset path, explicit language tag, deterministic cross-entity
/// execution priority, and Inspector property overrides preserved across reloads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptAttachment {
    /// Stable per-attachment identifier used to isolate per-script VM instances and timers.
    pub attachment_id: u64,
    /// Normalized virtual path to `.wasm` or `.rhai` resource (e.g. `"Scripts/player.wasm"`).
    pub script_path: String,
    /// Runtime backend responsible for loading and executing this attachment.
    pub language: ScriptLanguageKind,
    /// Whether this attachment receives lifecycle callbacks during Play mode.
    pub enabled: bool,
    /// Deterministic global phase priority; smaller values run earlier across all entities.
    pub execution_order: i32,
    /// Whether lifecycle execution may run across Phase 1 worker threads (`true` by default).
    pub parallel: bool,
    /// Deterministic sorted map of Inspector property overrides (`property_name -> value`).
    pub overrides: BTreeMap<String, ScriptPropertyValue>,
}

impl ScriptAttachment {
    /// Creates an enabled [`ScriptAttachment`] with default priority `0`, parallel execution
    /// enabled (`true`), and empty overrides.
    #[must_use]
    pub fn new(
        attachment_id: u64,
        script_path: impl Into<String>,
        language: ScriptLanguageKind,
    ) -> Self {
        Self {
            attachment_id,
            script_path: script_path.into(),
            language,
            enabled: true,
            execution_order: 0,
            parallel: true,
            overrides: BTreeMap::new(),
        }
    }

    /// Builder-style toggle configuring whether this attachment executes on parallel workers.
    #[must_use]
    pub const fn with_parallel(mut self, parallel: bool) -> Self {
        self.parallel = parallel;
        self
    }

    /// Rewrites internal [`ScriptPropertyValue::EntityGuid`] overrides matching keys in `remap`.
    ///
    /// GUIDs pointing outside the remapped table remain unchanged.
    pub fn remap_entity_guids(&mut self, remap: &HashMap<EntityGuid, EntityGuid>) {
        for value in self.overrides.values_mut() {
            if let ScriptPropertyValue::EntityGuid(guid) = value
                && let Some(&updated) = remap.get(guid)
            {
                *guid = updated;
            }
        }
    }
}

/// Ordered collection of script attachments bound to a single entity.
///
/// Entities with a [`ScriptStack`] can compose multiple compiled WASM modules and embedded
/// Rhai behaviors in deterministic stack and [`ScriptAttachment::execution_order`] sequence.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ScriptStack {
    /// Ordered list of script attachments belonging to this entity.
    pub entries: Vec<ScriptAttachment>,
}

impl ScriptStack {
    /// Creates an empty [`ScriptStack`].
    #[must_use]
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    /// Appends a [`ScriptAttachment`] to the end of the entity's execution stack.
    pub fn push(&mut self, attachment: ScriptAttachment) {
        self.entries.push(attachment);
    }

    /// Rewrites intra-prefab [`EntityGuid`] references across all script attachments using `remap`.
    pub fn remap_entity_guids(&mut self, remap: &HashMap<EntityGuid, EntityGuid>) {
        for entry in &mut self.entries {
            entry.remap_entity_guids(remap);
        }
    }
}

/// Explicit gameplay classification tag component queryable from scripts without inspecting
/// display names (`Name`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ScriptTag {
    /// Explicit tag identifier string (interned cleanly into numeric `SymbolId` by scripting hosts).
    pub tag: String,
}

impl ScriptTag {
    /// Creates a new [`ScriptTag`] holding `tag`.
    #[must_use]
    pub fn new(tag: impl Into<String>) -> Self {
        Self { tag: tag.into() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_script_stack_remaps_only_matching_entity_guids() {
        let old_door = EntityGuid::from_raw(100);
        let new_door = EntityGuid::from_raw(900);
        let external_target = EntityGuid::from_raw(555);

        let mut stack = ScriptStack::new();
        let mut trigger =
            ScriptAttachment::new(1, "Scripts/trigger.wasm", ScriptLanguageKind::Wasm);
        trigger.overrides.insert(
            "door".to_string(),
            ScriptPropertyValue::EntityGuid(old_door),
        );
        trigger.overrides.insert(
            "global_boss".to_string(),
            ScriptPropertyValue::EntityGuid(external_target),
        );
        trigger
            .overrides
            .insert("delay".to_string(), ScriptPropertyValue::Float(0.25));
        stack.push(trigger);

        let mut remap = HashMap::new();
        remap.insert(old_door, new_door);
        stack.remap_entity_guids(&remap);

        assert_eq!(
            stack.entries[0].overrides.get("door"),
            Some(&ScriptPropertyValue::EntityGuid(new_door))
        );
        assert_eq!(
            stack.entries[0].overrides.get("global_boss"),
            Some(&ScriptPropertyValue::EntityGuid(external_target))
        );
        assert_eq!(
            stack.entries[0].overrides.get("delay"),
            Some(&ScriptPropertyValue::Float(0.25))
        );
    }

    #[test]
    fn test_property_value_variant_kind_comparison() {
        assert!(
            ScriptPropertyValue::Float(1.0).same_variant_kind(&ScriptPropertyValue::Float(42.0))
        );
        assert!(!ScriptPropertyValue::Float(1.0).same_variant_kind(&ScriptPropertyValue::Int(42)));
    }

    #[test]
    fn test_script_attachment_parallel_default_and_builder_override() {
        let default_att = ScriptAttachment::new(10, "Scripts/mover.wasm", ScriptLanguageKind::Wasm);
        assert!(default_att.parallel);

        let sequential = default_att.with_parallel(false);
        assert!(!sequential.parallel);
    }
}
