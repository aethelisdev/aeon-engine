// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic in-scene [`EntityGuid`] reference remapping and dangling cross-scene
//! reference cleanup across all engine components carrying persistent entity references.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Joint2D, LineReflectionProbeMode, LineRenderer, ScriptStack, UiCanvas,
    UiCanvasRenderMode, UiPrefabInstanceLink, UiRadioOption, UiToggleGroup, UiWorldAnchor,
};
use std::collections::{HashMap, HashSet};

fn remap_opt_guid(slot: &mut Option<EntityGuid>, remap: &HashMap<EntityGuid, EntityGuid>) -> usize {
    if let Some(guid) = slot.as_mut()
        && let Some(&mapped) = remap.get(guid)
    {
        *guid = mapped;
        return 1;
    }
    0
}

fn clear_opt_guid(slot: &mut Option<EntityGuid>, removed: &HashSet<EntityGuid>) -> usize {
    if let Some(guid) = slot.as_ref()
        && removed.contains(guid)
    {
        *slot = None;
        return 1;
    }
    0
}

/// Rewrites all internal [`EntityGuid`] cross-entity references inside `entities` according to
/// `remap`, leaving references to unmapped external or persistent entities intact.
///
/// Covers `Joint2D`, `LineRenderer`, `ScriptStack`, `UiCanvas` (`ScreenSpaceCamera`),
/// `UiWorldAnchor`, `UiToggleGroup`, `UiRadioOption`, and `UiPrefabInstanceLink`.
///
/// Returns the count of rewritten non-`ScriptStack` GUID slots (`ScriptStack::remap_entity_guids`
/// updates script overrides in place without returning a modified slot count).
pub fn remap_scene_entity_guids(
    world: &mut World,
    entities: &[Entity],
    remap: &HashMap<EntityGuid, EntityGuid>,
) -> usize {
    if remap.is_empty() || entities.is_empty() {
        return 0;
    }
    let mut updated = 0usize;
    for &ent in entities {
        if let Ok(joint) = world.get_mut::<Joint2D>(ent) {
            updated += remap_opt_guid(&mut joint.connected_entity, remap);
        }
        if let Ok(line) = world.get_mut::<LineRenderer>(ent) {
            updated += remap_opt_guid(&mut line.material_source, remap);
            if let LineReflectionProbeMode::Single(ref mut guid) = line.reflection_probe_mode
                && let Some(&mapped) = remap.get(guid)
            {
                *guid = mapped;
                updated += 1;
            }
        }
        if let Ok(stack) = world.get_mut::<ScriptStack>(ent) {
            stack.remap_entity_guids(remap);
        }
        if let Ok(canvas) = world.get_mut::<UiCanvas>(ent)
            && let UiCanvasRenderMode::ScreenSpaceCamera {
                ref mut camera_entity,
                ..
            } = canvas.render_mode
        {
            updated += remap_opt_guid(camera_entity, remap);
        }
        if let Ok(anchor) = world.get_mut::<UiWorldAnchor>(ent) {
            updated += remap_opt_guid(&mut anchor.target_entity, remap);
        }
        if let Ok(group) = world.get_mut::<UiToggleGroup>(ent) {
            updated += remap_opt_guid(&mut group.active_option, remap);
        }
        if let Ok(radio) = world.get_mut::<UiRadioOption>(ent) {
            updated += remap_opt_guid(&mut radio.group_guid, remap);
        }
        if let Ok(link) = world.get_mut::<UiPrefabInstanceLink>(ent) {
            for ov in &mut link.overrides {
                if let Some(&mapped) = remap.get(&ov.target_node_guid) {
                    ov.target_node_guid = mapped;
                    updated += 1;
                }
            }
            for (_, slot_guid) in &mut link.slot_bindings {
                if let Some(&mapped) = remap.get(slot_guid) {
                    *slot_guid = mapped;
                    updated += 1;
                }
            }
        }
    }
    updated
}

/// Clears dangling cross-scene [`EntityGuid`] references on surviving `entities` pointing into
/// `removed`.
///
/// For [`Joint2D`], sets `joint.broken = true` alongside `connected_entity = None` so subsequent
/// `Physics2DWorld::sync_ecs` ticks do **not** re-anchor the surviving joint to the `(0, 0)` world
/// sentinel body. Returns the number of cleared reference slots.
pub fn clear_dangling_entity_guids(
    world: &mut World,
    entities: &[Entity],
    removed: &HashSet<EntityGuid>,
) -> usize {
    if removed.is_empty() || entities.is_empty() {
        return 0;
    }
    let mut cleared = 0usize;
    for &ent in entities {
        if let Ok(joint) = world.get_mut::<Joint2D>(ent)
            && clear_opt_guid(&mut joint.connected_entity, removed) > 0
        {
            joint.broken = true;
            cleared += 1;
        }
        if let Ok(line) = world.get_mut::<LineRenderer>(ent) {
            cleared += clear_opt_guid(&mut line.material_source, removed);
            if let LineReflectionProbeMode::Single(guid) = line.reflection_probe_mode
                && removed.contains(&guid)
            {
                line.reflection_probe_mode = LineReflectionProbeMode::BlendProbes;
                cleared += 1;
            }
        }
        if let Ok(canvas) = world.get_mut::<UiCanvas>(ent)
            && let UiCanvasRenderMode::ScreenSpaceCamera {
                ref mut camera_entity,
                ..
            } = canvas.render_mode
        {
            cleared += clear_opt_guid(camera_entity, removed);
        }
        if let Ok(anchor) = world.get_mut::<UiWorldAnchor>(ent) {
            cleared += clear_opt_guid(&mut anchor.target_entity, removed);
        }
        if let Ok(group) = world.get_mut::<UiToggleGroup>(ent) {
            cleared += clear_opt_guid(&mut group.active_option, removed);
        }
        if let Ok(radio) = world.get_mut::<UiRadioOption>(ent) {
            cleared += clear_opt_guid(&mut radio.group_guid, removed);
        }
        if let Ok(link) = world.get_mut::<UiPrefabInstanceLink>(ent) {
            let before_slots = link.slot_bindings.len();
            link.slot_bindings.retain(|(_, g)| !removed.contains(g));
            cleared += before_slots - link.slot_bindings.len();
            let before_ov = link.overrides.len();
            link.overrides
                .retain(|ov| !removed.contains(&ov.target_node_guid));
            cleared += before_ov - link.overrides.len();
        }
    }
    cleared
}
