// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Declarative Entity GUID Reference Picker
//!
//! Renders a zero-boilerplate scene-entity reference dropdown using
//! [`UiScope::prop_combobox_select_from`] without trailing interaction checks.

use ae_plugin_api::{EntityGuid, Name};
use irisui::prelude::*;

/// Renders a dropdown selector listing all scene entities carrying [`EntityGuid`]
/// and invokes `on_select` when a different target GUID is chosen.
pub(crate) fn draw_entity_guid_selector(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    label: &str,
    current: EntityGuid,
    on_select: impl FnOnce(EntityGuid),
) {
    scope.bind(
        collect_entity_guid_options(world, current),
        |s, (cur_idx, labels, guids)| {
            s.prop_combobox_select_from(label, cur_idx, &labels, &guids, on_select);
        },
    );
}

fn finalize_entity_guid_options(
    current: EntityGuid,
    (cur_idx, mut labels, mut guids, found): (usize, Vec<String>, Vec<EntityGuid>, bool),
) -> (usize, Vec<String>, Vec<EntityGuid>) {
    if !found && current != EntityGuid::NIL {
        labels.push(format!(
            "Missing #{:04X}",
            (current.as_u128() as u32) & 0xFFFF
        ));
        guids.push(current);
        (guids.len() - 1, labels, guids)
    } else {
        (cur_idx, labels, guids)
    }
}

fn collect_entity_guid_options(
    world: &ae_ecs::World,
    current: EntityGuid,
) -> (usize, Vec<String>, Vec<EntityGuid>) {
    finalize_entity_guid_options(
        current,
        world.query::<(ae_ecs::Entity, &EntityGuid)>().iter().fold(
            (
                0usize,
                vec!["None (Nil GUID)".to_owned()],
                vec![EntityGuid::NIL],
                current == EntityGuid::NIL,
            ),
            |(cur_idx, mut labels, mut guids, found), (ent, guid)| {
                labels.push(format!(
                    "{} ({:08X})",
                    world
                        .inspect::<Name, _>(ent, |n| n.0.clone())
                        .unwrap_or_else(|_| format!("Entity {:?}", ent)),
                    guid.as_u128() as u32
                ));
                guids.push(*guid);
                (
                    if *guid == current {
                        guids.len() - 1
                    } else {
                        cur_idx
                    },
                    labels,
                    guids,
                    found || *guid == current,
                )
            },
        ),
    )
}
