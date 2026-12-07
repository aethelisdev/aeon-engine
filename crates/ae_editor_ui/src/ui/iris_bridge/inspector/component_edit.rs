// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Pure snapshot-based ECS component editing helper dispatching changes to [`ActionBus`].
//!
//! Eliminates interior-mutable `world.mutate` writes inside declarative UI panels by
//! inspecting a read-only reference, evaluating widgets against a cloned draft, and
//! emitting [`EngineUiAction::ModifyComponent`] only when fields actually changed.

use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Serializes `updated` via `postcard` and emits [`EngineUiAction::ModifyComponent`] onto `action_bus`.
pub fn emit_component_modify<T: serde::Serialize>(
    entity: ae_ecs::Entity,
    type_name: &'static str,
    updated: &T,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    postcard::to_stdvec(updated).into_iter().for_each(|bytes| {
        action_bus.emit(EngineUiAction::ModifyComponent(entity, type_name, bytes));
    });
}

/// Inspects component `T` on `entity`, evaluates declarative widgets against a local draft
/// via [`UiScope::edit_snapshot`], and emits [`EngineUiAction::ModifyComponent`] only when mutated.
///
/// Allocates zero heap memory on unchanged frames for `Copy` components.
pub fn edit_component_with<T>(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    type_name: &'static str,
    action_bus: &mut ActionBus<EngineUiAction>,
    draw: impl FnOnce(&mut UiScope<'_>, &mut T),
) where
    T: ae_ecs::Component + Clone + PartialEq + serde::Serialize,
{
    world
        .inspect::<T, _>(entity, |current| {
            scope.edit_snapshot(current, draw, |_, updated| {
                emit_component_modify(entity, type_name, &updated, action_bus);
            });
        })
        .ok();
}