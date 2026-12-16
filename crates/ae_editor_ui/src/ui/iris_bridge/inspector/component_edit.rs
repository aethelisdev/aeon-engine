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

/// Emits an optional [`EngineUiAction`] onto `action_bus` when `Some`.
#[inline]
pub fn emit_action_opt(action_bus: &mut ActionBus<EngineUiAction>, action: Option<EngineUiAction>) {
    action.into_iter().for_each(|act| action_bus.emit(act));
}

/// Serializes `updated` via `postcard` and emits [`EngineUiAction::ModifyComponent`] onto `action_bus`.
pub fn emit_component_modify<T: serde::Serialize>(
    entity: ae_ecs::Entity,
    type_name: &'static str,
    updated: &T,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    drop(postcard::to_stdvec(updated).map(|bytes| {
        action_bus.emit(EngineUiAction::ModifyComponent(entity, type_name, bytes));
    }));
}

/// Serializes `updated` via `postcard` and emits [`EngineUiAction::ModifyComponent`] onto an
/// optional `action_bus`.
pub fn emit_component_modify_opt<T: serde::Serialize>(
    entity: ae_ecs::Entity,
    type_name: &'static str,
    updated: &T,
    action_bus: &mut Option<&mut ActionBus<EngineUiAction>>,
) {
    drop(postcard::to_stdvec(updated).map(|bytes| {
        ActionBus::emit_opt(
            action_bus,
            EngineUiAction::ModifyComponent(entity, type_name, bytes),
        );
    }));
}

/// Serializes `origin` and `updated` via `postcard` and emits
/// [`EngineUiAction::CommitComponentModify`] onto `action_bus`.
pub fn emit_component_commit<T: serde::Serialize>(
    entity: ae_ecs::Entity,
    type_name: &'static str,
    origin: &T,
    updated: &T,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    drop(
        postcard::to_stdvec(origin)
            .and_then(|old_bytes| {
                postcard::to_stdvec(updated).map(|new_bytes| (old_bytes, new_bytes))
            })
            .map(|(old_bytes, new_bytes)| {
                action_bus.emit(EngineUiAction::CommitComponentModify(
                    entity, type_name, old_bytes, new_bytes,
                ));
            }),
    );
}

fn run_snapshot_edit<T>(
    scope: &mut UiScope<'_>,
    entity: ae_ecs::Entity,
    type_name: &'static str,
    current: &T,
    action_bus: &mut ActionBus<EngineUiAction>,
    draw: impl FnOnce(&mut UiScope<'_>, &mut ActionBus<EngineUiAction>, &mut T),
) where
    T: ae_ecs::Component + Clone + PartialEq + serde::Serialize,
{
    scope.edit_snapshot_committed_with(
        action_bus,
        scope.tag_for(type_name) ^ entity.to_bits().get(),
        current,
        draw,
        |bus, _, updated| emit_component_modify(entity, type_name, &updated, bus),
        |bus, origin, updated| emit_component_commit(entity, type_name, &origin, &updated, bus),
    );
}

/// Inspects component `T` on `entity`, evaluates declarative widgets against a local draft
/// via [`UiScope::edit_snapshot_committed_with`], emitting [`EngineUiAction::ModifyComponent`]
/// during continuous drags/typing and [`EngineUiAction::CommitComponentModify`] upon commit.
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
    edit_component_with_bus(
        scope,
        world,
        entity,
        type_name,
        action_bus,
        |s, _, draft| {
            draw(s, draft);
        },
    );
}

/// Variant of [`edit_component_with`] forwarding `&mut ActionBus<EngineUiAction>` into `draw`
/// so inline buttons can emit custom engine actions cleanly without borrow conflicts.
pub fn edit_component_with_bus<T>(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    type_name: &'static str,
    action_bus: &mut ActionBus<EngineUiAction>,
    draw: impl FnOnce(&mut UiScope<'_>, &mut ActionBus<EngineUiAction>, &mut T),
) where
    T: ae_ecs::Component + Clone + PartialEq + serde::Serialize,
{
    super::section::inspect_component::<T>(world, entity, |current| {
        run_snapshot_edit(scope, entity, type_name, current, action_bus, draw);
    });
}

/// Renders a collapsible Inspector section for `T` with live/commit editing
/// and Undo-safe `Reset` + `Remove Component` actions inside the `⋮` options menu.
pub fn edit_component_section<T>(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    desc: super::section::SectionDesc<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    draw: impl FnOnce(&mut UiScope<'_>, &mut T),
) where
    T: ae_ecs::Component + Clone + Default + PartialEq + serde::Serialize,
{
    edit_component_section_with_bus(scope, world, entity, desc, action_bus, |s, _, comp| {
        draw(s, comp);
    });
}

/// Variant of [`edit_component_section`] forwarding `&mut ActionBus<EngineUiAction>` into `draw`.
pub fn edit_component_section_with_bus<T>(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    desc: super::section::SectionDesc<'_>,
    action_bus: &mut ActionBus<EngineUiAction>,
    draw: impl FnOnce(&mut UiScope<'_>, &mut ActionBus<EngineUiAction>, &mut T),
) where
    T: ae_ecs::Component + Clone + Default + PartialEq + serde::Serialize,
{
    super::section::inspect_component::<T>(world, entity, |current| {
        if super::section::draw_component_section(scope, desc, |body| {
            run_snapshot_edit(body, entity, desc.component_name, current, action_bus, draw);
        }) {
            emit_component_commit(
                entity,
                desc.component_name,
                current,
                &T::default(),
                action_bus,
            );
        }
    });
}
