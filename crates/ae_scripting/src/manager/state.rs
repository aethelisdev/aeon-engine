// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Internal state types, live cross-script property cache, and shared lookup helpers for
//! [`crate::ScriptManager`].

use crate::backend::ScriptInstance;
use crate::extensions::{ExtensionCommandQueue, ExtensionReadRegistry};
use crate::host_bridge::{
    PlayerLookupCache, ScriptCommand, ScriptDirectOutput, ScriptHostContext, ScriptPropertyLookup,
    ScriptReadView,
};
use crate::scheduler::HostScheduler;
use crate::symbols::SymbolInterner;
use crate::types::{ScriptCustomCall, ScriptDebugShape, ScriptLogEntry, ScriptRuntimeStatus};
use ae_ecs::{Entity, World};
use ae_input::InputManager;
use ae_physics::PhysicsWorld;
use ae_plugin_api::{ScriptLanguageKind, ScriptPropertyValue, ScriptStack};
use std::collections::{BTreeMap, HashMap};

pub(super) const BACKEND_COUNT: usize = 2;

pub(super) const fn language_slot(lang: ScriptLanguageKind) -> usize {
    match lang {
        ScriptLanguageKind::Wasm => 0,
        ScriptLanguageKind::Rhai => 1,
    }
}

/// Cohesive bundle of engine subsystem references passed into [`crate::ScriptManager`] steps.
pub struct ScriptTickInputs<'a> {
    /// Active ECS world storage.
    pub world: &'a mut World,
    /// Optional Rapier3D physics simulation world.
    pub physics: Option<&'a mut PhysicsWorld>,
    /// Optional keyboard/mouse/action input state.
    pub input: Option<&'a InputManager>,
    /// Shared dynamic event bus.
    pub event_bus: &'a mut ae_core::events::DynamicEventBus,
    /// Optional runtime executor handling prefab spawns, audio playback, and cursor lock.
    pub platform: Option<&'a mut dyn crate::command_flush::ScriptPlatformExecutor>,
}

/// Host-owned state mutated cleanly via split borrows on the main thread.
#[derive(Debug)]
pub struct ScriptHostRuntime {
    /// Interned integer symbol registry shared with all backends.
    pub symbols: SymbolInterner,
    /// Continuous host-owned timers and signal subscriptions surviving reloads.
    pub scheduler: HostScheduler,
    /// Deferred FIFO command queue flushed at phase boundaries.
    pub commands: Vec<ScriptCommand>,
    /// Single-frame debug lines/spheres emitted by scripts.
    pub debug_shapes: Vec<ScriptDebugShape>,
    /// Caller-tracked logs queued for Editor Console consumption.
    pub logs: Vec<ScriptLogEntry>,
    /// Deferred cross-script function calls drained safely between execution phases.
    pub pending_calls: Vec<ScriptCustomCall>,
    /// Type-bucketed deferred extension commands drained by owning subsystems.
    pub ext_commands: ExtensionCommandQueue,
    /// Accumulated Play session elapsed time in seconds.
    pub total_time: f32,
    /// Latest observed fixed-timestep interval in seconds.
    pub last_fixed_dt: f32,
    /// Monotonic variable-frame step counter within the current session.
    pub frame_count: u64,
}

impl Default for ScriptHostRuntime {
    fn default() -> Self {
        Self {
            symbols: SymbolInterner::default(),
            scheduler: HostScheduler::default(),
            commands: Vec::new(),
            debug_shapes: Vec::new(),
            logs: Vec::new(),
            pending_calls: Vec::new(),
            ext_commands: ExtensionCommandQueue::new(),
            total_time: 0.0,
            last_fixed_dt: 1.0 / 60.0,
            frame_count: 0,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct LivePropertyStore {
    pub by_entity: HashMap<u64, Vec<(u64, String, ScriptPropertyValue)>>,
}

impl LivePropertyStore {
    pub fn set_property(
        &mut self,
        entity_bits: u64,
        attachment_id: u64,
        name: &str,
        value: ScriptPropertyValue,
    ) {
        let list = self.by_entity.entry(entity_bits).or_default();
        if let Some((_, _, existing)) = list
            .iter_mut()
            .find(|(aid, prop, _)| *aid == attachment_id && prop == name)
        {
            *existing = value;
        } else {
            list.push((attachment_id, name.to_owned(), value));
        }
    }

    pub fn remove_attachment(&mut self, entity_bits: u64, attachment_id: u64) {
        if let Some(list) = self.by_entity.get_mut(&entity_bits) {
            list.retain(|(aid, _, _)| *aid != attachment_id);
            if list.is_empty() {
                self.by_entity.remove(&entity_bits);
            }
        }
    }
}

impl ScriptPropertyLookup for LivePropertyStore {
    fn get_script_property(
        &self,
        entity_bits: u64,
        prop_name: &str,
    ) -> Option<ScriptPropertyValue> {
        self.by_entity
            .get(&entity_bits)?
            .iter()
            .find(|(_, prop, _)| prop == prop_name)
            .map(|(_, _, value)| value.clone())
    }
}

pub(crate) struct ActiveScriptInstance {
    pub entity_bits: u64,
    pub attachment_id: u64,
    pub script_path: String,
    pub language: ScriptLanguageKind,
    pub execution_order: i32,
    pub stack_index: usize,
    pub lane_idx: u32,
    pub parallel: bool,
    pub instance: Option<Box<dyn ScriptInstance>>,
    pub started: bool,
    pub track_live_props: bool,
    pub status: ScriptRuntimeStatus,
    pub reload_count: u32,
    pub exec_us: u64,
}

pub(super) struct DesiredAttachmentSpec {
    pub entity_bits: u64,
    pub attachment_id: u64,
    pub script_path: String,
    pub language: ScriptLanguageKind,
    pub execution_order: i32,
    pub stack_index: usize,
    pub parallel: bool,
    pub overrides: BTreeMap<String, ScriptPropertyValue>,
}

#[derive(Clone, Copy)]
pub(super) struct ScriptCallerIdentity {
    pub entity_bits: u64,
    pub attachment_id: u64,
    pub lane_idx: u32,
}

pub(super) fn build_host_context<'a>(
    inputs: &'a ScriptTickInputs<'_>,
    property_cache: &'a LivePropertyStore,
    extensions: &'a ExtensionReadRegistry,
    host: &'a mut ScriptHostRuntime,
    dt: f32,
    caller: ScriptCallerIdentity,
) -> ScriptHostContext<'a> {
    ScriptHostContext::direct(
        ScriptReadView {
            world: inputs.world,
            physics: inputs.physics.as_deref(),
            input: inputs.input,
            properties: property_cache,
            global_symbols: None,
            extensions: Some(extensions),
            player_cache: PlayerLookupCache::Uncached,
            delta_time: dt,
            fixed_delta_time: host.last_fixed_dt,
            total_time: host.total_time,
            frame_count: host.frame_count,
            self_entity_bits: caller.entity_bits,
            self_attachment_id: caller.attachment_id,
            self_lane_idx: caller.lane_idx,
        },
        ScriptDirectOutput {
            symbols: &mut host.symbols,
            scheduler: &mut host.scheduler,
            commands: &mut host.commands,
            ext_commands: &mut host.ext_commands,
            debug_shapes: &mut host.debug_shapes,
            logs: &mut host.logs,
            pending_calls: &mut host.pending_calls,
        },
    )
}

pub(super) fn find_attachment_overrides(
    world: &World,
    entity_bits: u64,
    attachment_id: u64,
) -> Option<BTreeMap<String, ScriptPropertyValue>> {
    let ent = Entity::from_bits(entity_bits)?;
    world
        .inspect::<ScriptStack, Option<BTreeMap<String, ScriptPropertyValue>>>(ent, |stack| {
            stack
                .entries
                .iter()
                .find(|a| a.attachment_id == attachment_id)
                .map(|a| a.overrides.clone())
        })
        .ok()
        .flatten()
}

pub(super) fn refresh_live_properties_for_instance(
    cache: &mut LivePropertyStore,
    instance: &mut dyn ScriptInstance,
    entity_bits: u64,
    attachment_id: u64,
    symbols: &SymbolInterner,
    overrides: &BTreeMap<String, ScriptPropertyValue>,
) {
    cache.remove_attachment(entity_bits, attachment_id);
    for (name, val) in overrides {
        cache.set_property(entity_bits, attachment_id, name, val.clone());
    }
    let mut temp_symbols = SymbolInterner::new();
    let exported = instance.export_fields(&mut temp_symbols);
    for (sym, val) in exported.fields {
        if let Some(name) = temp_symbols.resolve(sym).or_else(|| symbols.resolve(sym)) {
            cache.set_property(entity_bits, attachment_id, name, val);
        }
    }
}
