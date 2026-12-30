// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Deterministic in-scene [`EntityGuid`] reference remapping across all engine components
//! carrying cross-entity persistent references.

use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Joint2D, LineReflectionProbeMode, LineRenderer, ScriptStack, UiCanvas,
    UiCanvasRenderMode, UiPrefabInstanceLink, UiRadioOption, UiToggleGroup, UiWorldAnchor,
};
use std::collections::HashMap;

fn remap_opt_guid(slot: &mut Option<EntityGuid>, remap: &HashMap<EntityGuid, EntityGuid>) -> usize {
    if let Some(guid) = slot.as_mut()
        && let Some(&mapped) = remap.get(guid)
    {
        *guid = mapped;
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
/// Returns the total number of rewritten GUID slots.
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
