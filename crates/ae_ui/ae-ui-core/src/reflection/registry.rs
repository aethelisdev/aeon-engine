// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Zero-`unsafe` widget type registry ([`UiWidgetRegistry`]) exposing unified world-scoped
//! reflection (`list_props`, `get_prop`, `set_prop`), accessibility projection (`semantics`),
//! stylesheet application (`apply_style`), and schema-versioned state snapshots.

use super::descriptor::{UiPropWriteOutcome, UiPropertyDescriptor};
use super::value::{UiPropertyValue, UiReflectionError};
use crate::contract::{
    UiResolvedWidgetStyle, UiSemantics, UiWidget, UiWidgetAdapter, UiWidgetContext,
};
use ae_ecs::{Component, Entity, World};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::any::TypeId;
use std::collections::BTreeMap;

/// Schema-versioned JSON snapshot envelope preserving widget state across plugin/template reloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiWidgetStateEnvelope {
    /// Registered schema version captured when saving the snapshot (`>= 1`).
    pub schema_version: u32,
    /// Canonical widget type name (`UiWidget::static_type_name()`).
    pub widget_type: String,
    /// Canonical JSON representation of the serialized widget component state.
    pub payload_json: String,
}

/// Type-erased registration entry tying one [`UiWidget`] component `W` to safe [`World`] operations.
#[derive(Clone, Copy)]
pub struct UiWidgetRegistration {
    /// Canonical widget type identifier string.
    pub widget_type: &'static str,
    /// Runtime `TypeId` of component `W`.
    pub type_id: TypeId,
    /// Active schema version expected during state save/restore.
    pub schema_version: u32,
    /// Reflected static property descriptors exposed by `W`.
    pub descriptors: &'static [UiPropertyDescriptor],
    semantics_fn: fn(&World, &UiWidgetContext<'_>) -> Result<UiSemantics, UiReflectionError>,
    apply_style_fn: fn(&mut World, Entity, &UiResolvedWidgetStyle) -> Result<(), UiReflectionError>,
    get_prop_fn: fn(&World, Entity, &str) -> Result<UiPropertyValue, UiReflectionError>,
    set_prop_fn: fn(
        &mut World,
        Entity,
        &str,
        UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError>,
    save_state_fn: fn(&World, Entity, u32) -> Result<UiWidgetStateEnvelope, UiReflectionError>,
    restore_state_fn:
        fn(&mut World, Entity, u32, &UiWidgetStateEnvelope) -> Result<(), UiReflectionError>,
    ensure_default_fn: Option<fn(&mut World, Entity) -> bool>,
}

impl UiWidgetRegistration {
    /// Builds a zero-`unsafe` registration for widget component `W` using `schema_version` (`>= 1`).
    #[must_use]
    pub fn of<W>(schema_version: u32) -> Self
    where
        W: UiWidget + Component + Serialize + DeserializeOwned,
    {
        Self::of_adapter::<W, W>(schema_version)
    }

    /// Builds a registration for widget component `W` (`Default`) so importers and live-push
    /// loaders can instantiate missing components via [`UiWidgetRegistry::ensure_component`].
    #[must_use]
    pub fn of_default<W>(schema_version: u32) -> Self
    where
        W: UiWidget + Component + Default + Serialize + DeserializeOwned,
    {
        Self::of_adapter_default::<W, W>(schema_version)
    }

    /// Builds a zero-`unsafe` registration pairing foreign component `W` with local adapter `A`.
    #[must_use]
    pub fn of_adapter<W, A>(schema_version: u32) -> Self
    where
        W: Component + Serialize + DeserializeOwned,
        A: UiWidgetAdapter<W>,
    {
        Self {
            widget_type: A::static_type_name(),
            type_id: TypeId::of::<W>(),
            schema_version: schema_version.max(1),
            descriptors: A::list_descriptors(),
            semantics_fn: world_semantics::<W, A>,
            apply_style_fn: world_apply_style::<W, A>,
            get_prop_fn: world_get_prop::<W, A>,
            set_prop_fn: world_set_prop::<W, A>,
            save_state_fn: world_save_state::<W, A>,
            restore_state_fn: world_restore_state::<W, A>,
            ensure_default_fn: None,
        }
    }

    /// Builds a registration pairing foreign component `W` (`Default`) with adapter `A` so
    /// importers and live-push loaders can instantiate missing components via the registry SSOT.
    #[must_use]
    pub fn of_adapter_default<W, A>(schema_version: u32) -> Self
    where
        W: Component + Default + Serialize + DeserializeOwned,
        A: UiWidgetAdapter<W>,
    {
        let mut reg = Self::of_adapter::<W, A>(schema_version);
        reg.ensure_default_fn = Some(world_ensure_default::<W>);
        reg
    }
}

/// Deterministic registry storing [`UiWidgetRegistration`] entries for built-in and SDK widgets.
///
/// Forms the single authoritative lookup hub shared by MVVM data binding, animation playback,
/// stylesheet cascades, `AccessKit` accessibility extraction, and declarative Inspector panels.
#[derive(Default)]
pub struct UiWidgetRegistry {
    by_name: BTreeMap<&'static str, UiWidgetRegistration>,
}

impl UiWidgetRegistry {
    /// Creates an empty widget registry.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers widget component `W` with `schema_version` (replacing any prior registration under
    /// `W::static_type_name()`).
    pub fn register<W>(&mut self, schema_version: u32)
    where
        W: UiWidget + Component + Serialize + DeserializeOwned,
    {
        self.register_entry(UiWidgetRegistration::of::<W>(schema_version));
    }

    /// Registers default-constructible widget component `W` with `schema_version`, enabling
    /// [`Self::ensure_component`] during asset import, template spawn, and live-push.
    pub fn register_default<W>(&mut self, schema_version: u32)
    where
        W: UiWidget + Component + Default + Serialize + DeserializeOwned,
    {
        self.register_entry(UiWidgetRegistration::of_default::<W>(schema_version));
    }

    /// Registers foreign widget component `W` via adapter `A` with `schema_version`.
    pub fn register_adapter<W, A>(&mut self, schema_version: u32)
    where
        W: Component + Serialize + DeserializeOwned,
        A: UiWidgetAdapter<W>,
    {
        self.register_entry(UiWidgetRegistration::of_adapter::<W, A>(schema_version));
    }

    /// Registers default-constructible foreign component `W` via adapter `A` with `schema_version`.
    pub fn register_adapter_default<W, A>(&mut self, schema_version: u32)
    where
        W: Component + Default + Serialize + DeserializeOwned,
        A: UiWidgetAdapter<W>,
    {
        self.register_entry(UiWidgetRegistration::of_adapter_default::<W, A>(
            schema_version,
        ));
    }

    /// Inserts `W::default()` onto `entity` if `widget_type` is registered with a default factory
    /// and the component is not yet present. Returns `Ok(true)` when a new component was inserted.
    pub fn ensure_component(
        &self,
        world: &mut World,
        entity: Entity,
        widget_type: &str,
    ) -> Result<bool, UiReflectionError> {
        let reg = self.lookup(widget_type)?;
        let Some(ensure_fn) = reg.ensure_default_fn else {
            return Ok(false);
        };
        Ok(ensure_fn(world, entity))
    }

    /// Registers a pre-built [`UiWidgetRegistration`] descriptor entry.
    pub fn register_entry(&mut self, entry: UiWidgetRegistration) {
        self.by_name.insert(entry.widget_type, entry);
    }

    /// Returns `true` if `widget_type` has been registered.
    #[must_use]
    pub fn contains(&self, widget_type: &str) -> bool {
        self.by_name.contains_key(widget_type)
    }

    /// Returns deterministically ordered registered widget type names.
    #[must_use]
    pub fn registered_types(&self) -> Vec<&'static str> {
        self.by_name.keys().copied().collect()
    }

    /// Lists reflected property descriptors for `widget_type` without instantiating an entity.
    pub fn list_props(
        &self,
        widget_type: &str,
    ) -> Result<&'static [UiPropertyDescriptor], UiReflectionError> {
        self.lookup(widget_type).map(|reg| reg.descriptors)
    }

    /// Reads `prop_name` from widget `widget_type` attached to `entity`.
    pub fn get_prop(
        &self,
        world: &World,
        entity: Entity,
        widget_type: &str,
        prop_name: &str,
    ) -> Result<UiPropertyValue, UiReflectionError> {
        let reg = self.lookup(widget_type)?;
        (reg.get_prop_fn)(world, entity, prop_name)
    }

    /// Validates and writes `value` into `prop_name` on widget `widget_type` attached to `entity`.
    pub fn set_prop(
        &self,
        world: &mut World,
        entity: Entity,
        widget_type: &str,
        prop_name: &str,
        value: UiPropertyValue,
    ) -> Result<UiPropWriteOutcome, UiReflectionError> {
        let reg = self.lookup(widget_type)?;
        (reg.set_prop_fn)(world, entity, prop_name, value)
    }

    /// Projects accessibility semantics for `widget_type` under `ctx`.
    pub fn semantics(
        &self,
        world: &World,
        ctx: &UiWidgetContext<'_>,
        widget_type: &str,
    ) -> Result<UiSemantics, UiReflectionError> {
        let reg = self.lookup(widget_type)?;
        (reg.semantics_fn)(world, ctx)
    }

    /// Applies resolved cascade style tokens onto `widget_type` on `entity`.
    pub fn apply_style(
        &self,
        world: &mut World,
        entity: Entity,
        widget_type: &str,
        resolved: &UiResolvedWidgetStyle,
    ) -> Result<(), UiReflectionError> {
        let reg = self.lookup(widget_type)?;
        (reg.apply_style_fn)(world, entity, resolved)
    }

    /// Serializes `widget_type` on `entity` into a schema-versioned [`UiWidgetStateEnvelope`].
    pub fn save_state(
        &self,
        world: &World,
        entity: Entity,
        widget_type: &str,
    ) -> Result<UiWidgetStateEnvelope, UiReflectionError> {
        let reg = self.lookup(widget_type)?;
        (reg.save_state_fn)(world, entity, reg.schema_version)
    }

    /// Restores a schema-versioned [`UiWidgetStateEnvelope`] onto `entity`.
    ///
    /// Rejects schema version mismatches via [`UiReflectionError::InvalidStateSchemaVersion`].
    pub fn restore_state(
        &self,
        world: &mut World,
        entity: Entity,
        envelope: &UiWidgetStateEnvelope,
    ) -> Result<(), UiReflectionError> {
        let reg = self.lookup(&envelope.widget_type)?;
        (reg.restore_state_fn)(world, entity, reg.schema_version, envelope)
    }

    fn lookup(&self, widget_type: &str) -> Result<&UiWidgetRegistration, UiReflectionError> {
        self.by_name
            .get(widget_type)
            .ok_or_else(|| UiReflectionError::UnknownWidgetType {
                widget: widget_type.to_string(),
            })
    }
}

fn world_ensure_default<W: Component + Default>(world: &mut World, entity: Entity) -> bool {
    if world.has::<W>(entity) {
        return false;
    }
    world.insert_one(entity, W::default()).is_ok()
}

fn world_semantics<W: Component, A: UiWidgetAdapter<W>>(
    world: &World,
    ctx: &UiWidgetContext<'_>,
) -> Result<UiSemantics, UiReflectionError> {
    world
        .inspect::<W, _>(ctx.entity, |widget| A::semantics(widget, ctx))
        .map_err(|_| UiReflectionError::EntityMissingWidget {
            entity: ctx.entity,
            widget: A::static_type_name(),
        })
}

fn world_apply_style<W: Component, A: UiWidgetAdapter<W>>(
    world: &mut World,
    entity: Entity,
    resolved: &UiResolvedWidgetStyle,
) -> Result<(), UiReflectionError> {
    world
        .mutate::<W, _>(entity, |widget| A::apply_style(widget, resolved))
        .map_err(|_| UiReflectionError::EntityMissingWidget {
            entity,
            widget: A::static_type_name(),
        })
}

fn world_get_prop<W: Component, A: UiWidgetAdapter<W>>(
    world: &World,
    entity: Entity,
    prop_name: &str,
) -> Result<UiPropertyValue, UiReflectionError> {
    world
        .inspect::<W, _>(entity, |widget| A::get_prop(widget, prop_name))
        .map_err(|_| UiReflectionError::EntityMissingWidget {
            entity,
            widget: A::static_type_name(),
        })?
}

fn world_set_prop<W: Component, A: UiWidgetAdapter<W>>(
    world: &mut World,
    entity: Entity,
    prop_name: &str,
    value: UiPropertyValue,
) -> Result<UiPropWriteOutcome, UiReflectionError> {
    world
        .mutate::<W, _>(entity, |widget| A::set_prop(widget, prop_name, value))
        .map_err(|_| UiReflectionError::EntityMissingWidget {
            entity,
            widget: A::static_type_name(),
        })?
}

fn world_save_state<W: Component + Serialize, A: UiWidgetAdapter<W>>(
    world: &World,
    entity: Entity,
    schema_version: u32,
) -> Result<UiWidgetStateEnvelope, UiReflectionError> {
    let payload = world
        .inspect::<W, _>(entity, serde_json::to_string)
        .map_err(|_| UiReflectionError::EntityMissingWidget {
            entity,
            widget: A::static_type_name(),
        })?
        .map_err(|err| UiReflectionError::StateSerializationFailed {
            widget: A::static_type_name().to_string(),
            detail: err.to_string(),
        })?;
    Ok(UiWidgetStateEnvelope {
        schema_version,
        widget_type: A::static_type_name().to_string(),
        payload_json: payload,
    })
}

fn world_restore_state<W: Component + DeserializeOwned, A: UiWidgetAdapter<W>>(
    world: &mut World,
    entity: Entity,
    expected_version: u32,
    envelope: &UiWidgetStateEnvelope,
) -> Result<(), UiReflectionError> {
    if envelope.schema_version != expected_version {
        return Err(UiReflectionError::InvalidStateSchemaVersion {
            widget: A::static_type_name().to_string(),
            expected: expected_version,
            found: envelope.schema_version,
        });
    }
    let decoded: W = serde_json::from_str(&envelope.payload_json).map_err(|err| {
        UiReflectionError::StateSerializationFailed {
            widget: A::static_type_name().to_string(),
            detail: err.to_string(),
        }
    })?;
    world
        .mutate::<W, _>(entity, |widget| *widget = decoded)
        .map_err(|_| UiReflectionError::EntityMissingWidget {
            entity,
            widget: A::static_type_name(),
        })
}
