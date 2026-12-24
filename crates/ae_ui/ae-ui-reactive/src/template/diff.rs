// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Non-destructive `.aeuitemplate` resolution, `UiPrefabInstanceLink` override diff computation,
//! and live ECS [`World`] propagation preserving instance overrides across master template updates.

use super::schema::{UiExposedPropDef, UiTemplateAsset};
use super::variant::{UiExposedPropValue, UiTemplateError, UiVariantPatchOp};
use ae_ecs::{Entity, World};
use ae_plugin_api::{
    EntityGuid, Parent, UiDirtyFlags, UiElement, UiPrefabInstanceLink, UiPropertyOverride,
};
use ae_ui_core::dirty::{DirtyReason, UiDirtyTracker};
use ae_ui_core::reflection::{UiPropWriteOutcome, UiPropertyValue, UiWidgetRegistry};
use std::collections::BTreeMap;

/// Resolved final state for a single template node after merging defaults, variants, and overrides.
#[derive(Debug, Clone, PartialEq)]
pub struct UiResolvedTemplateNode {
    /// Source node GUID inside [`UiTemplateAsset::nodes`].
    pub guid: EntityGuid,
    /// Resolved component properties (`component_name -> { property_name -> value }`).
    pub components: BTreeMap<String, BTreeMap<String, UiPropertyValue>>,
    /// Bound external child root GUID when this node declares a `<Slot>` (`None` if unbound).
    pub bound_slot_root: Option<EntityGuid>,
    /// Resolved visibility for `<Slot>` containers (`bound_slot_root.is_some() || default_empty_visible`).
    pub slot_visible: bool,
}

/// Complete resolved output for one [`UiPrefabInstanceLink`] instance against a master template.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UiResolvedTemplateState {
    /// Final selected `(axis -> option)` map after applying defaults, `variant_key`, and `variant_axes`.
    pub resolved_axes: BTreeMap<String, String>,
    /// Final resolved values of all declared exposed parameters (`prop_name -> value`).
    pub resolved_exposed_props: BTreeMap<String, UiExposedPropValue>,
    /// Resolved component property maps and slot states keyed by template node [`EntityGuid`].
    pub nodes: BTreeMap<EntityGuid, UiResolvedTemplateNode>,
    /// Number of valid instance exposed/node overrides preserved on top of master/variant defaults.
    pub overrides_preserved: usize,
}

/// Summary counters returned by [`apply_template_to_world`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiTemplateApplyReport {
    /// Active variant axis selections used during resolution.
    pub resolved_axes: BTreeMap<String, String>,
    /// Count of ECS entities present in `node_guid_to_entity` that were synchronized.
    pub nodes_updated: usize,
    /// Count of reflected widget properties whose live values actually changed in `World`.
    pub properties_changed: usize,
    /// Count of instance overrides preserved untouched while propagating non-overridden defaults.
    pub overrides_preserved: usize,
    /// Count of `<Slot>` containers with an active external child binding.
    pub slots_bound: usize,
}

/// Resolves effective properties and `<Slot>` bindings for `link` against master `template`
/// following strict precedence:
/// `template node defaults` -> `variant exposed defaults` -> `exposed defaults` ->
/// `variant node patches` -> `instance exposed_overrides` -> `instance overrides`.
pub fn resolve_template_instance(
    template: &UiTemplateAsset,
    link: &UiPrefabInstanceLink,
) -> Result<UiResolvedTemplateState, UiTemplateError> {
    template.validate()?;
    resolve_with_mode(template, link, true)
}

/// Computes the minimal [`UiPropertyOverride`] diff on `link` after editing `property_name` on
/// `(target_node_guid, component_name)` to `edited_value`.
///
/// Automatically clears the override entry (returning `Ok(false)`) when `edited_value` equals
/// the effective template+variant+exposed default within floating tolerance (`approx_eq`), or
/// inserts/updates the minimal override (returning `Ok(true)`) otherwise.
pub fn compute_property_override_diff(
    template: &UiTemplateAsset,
    link: &mut UiPrefabInstanceLink,
    target_node_guid: EntityGuid,
    component_name: &str,
    property_name: &str,
    edited_value: &UiPropertyValue,
) -> Result<bool, UiTemplateError> {
    template.validate()?;
    if !edited_value.is_finite_valid() {
        return Err(UiTemplateError::NonFiniteValue {
            context: format!("{component_name}.{property_name}"),
        });
    }

    let baseline = resolve_with_mode(template, link, false)?;
    let matches_baseline = baseline
        .nodes
        .get(&target_node_guid)
        .and_then(|node| node.components.get(component_name))
        .and_then(|props| props.get(property_name))
        .is_some_and(|base_val| base_val.approx_eq(edited_value));

    if matches_baseline {
        let _ = link.clear_property_override(target_node_guid, component_name, property_name);
        return Ok(false);
    }

    let json_value =
        serde_json::to_string(edited_value).map_err(|err| UiTemplateError::SerializationError {
            detail: err.to_string(),
        })?;
    link.set_property_override(UiPropertyOverride {
        target_node_guid,
        component_name: component_name.to_string(),
        field_path: property_name.to_string(),
        json_value,
    });
    Ok(true)
}

/// Applies non-overridden master/variant/exposed updates from `template` onto live ECS entities
/// mapped by `node_guid_to_entity`, preserving all instance overrides and recording dirty causes.
///
/// Updates `link.applied_template_revision = template.revision` on success.
pub fn apply_template_to_world(
    template: &UiTemplateAsset,
    link: &mut UiPrefabInstanceLink,
    node_guid_to_entity: &BTreeMap<EntityGuid, Entity>,
    world: &mut World,
    registry: &UiWidgetRegistry,
    mut dirty_tracker: Option<&mut UiDirtyTracker>,
) -> Result<UiTemplateApplyReport, UiTemplateError> {
    let resolved = resolve_template_instance(template, link)?;
    let mut report = UiTemplateApplyReport {
        resolved_axes: resolved.resolved_axes,
        overrides_preserved: resolved.overrides_preserved,
        ..UiTemplateApplyReport::default()
    };

    for (guid, node) in &resolved.nodes {
        let Some(&entity) = node_guid_to_entity.get(guid) else {
            if node.bound_slot_root.is_some() {
                report.slots_bound += 1;
            }
            continue;
        };
        if !world.contains(entity) {
            if node.bound_slot_root.is_some() {
                report.slots_bound += 1;
            }
            continue;
        }
        report.nodes_updated += 1;
        let is_slot = template
            .nodes
            .iter()
            .any(|n| n.guid == *guid && n.slot.is_some());
        if is_slot
            && world
                .inspect::<UiElement, _>(entity, |el| el.visible != node.slot_visible)
                .unwrap_or(false)
            && world
                .mutate::<UiElement, _>(entity, |el| el.visible = node.slot_visible)
                .is_ok()
        {
            report.properties_changed += 1;
            if let Some(tracker) = dirty_tracker.as_deref_mut() {
                let _ = tracker.mark_dirty(
                    world,
                    entity,
                    UiDirtyFlags {
                        layout_dirty: true,
                        paint_dirty: true,
                        ..UiDirtyFlags::clean()
                    },
                    DirtyReason::StyleChanged,
                );
            }
        }
        if let Some(bound_guid) = node.bound_slot_root {
            report.slots_bound += 1;
            if let Some(&bound_ent) = node_guid_to_entity.get(&bound_guid)
                && world.contains(bound_ent)
                && world.get_copied::<Parent>(bound_ent).ok().map(|p| p.0) != Some(entity)
            {
                let _ = world.insert_one(bound_ent, Parent(entity));
                report.properties_changed += 1;
                if let Some(tracker) = dirty_tracker.as_deref_mut() {
                    let _ = tracker.mark_dirty(
                        world,
                        bound_ent,
                        UiDirtyFlags {
                            layout_dirty: true,
                            paint_dirty: true,
                            ..UiDirtyFlags::clean()
                        },
                        DirtyReason::HierarchyChanged,
                    );
                }
            }
        }
        for (comp_name, props) in &node.components {
            if !registry.contains(comp_name) {
                continue;
            }
            for (prop_name, value) in props {
                if let Ok(UiPropWriteOutcome::Changed {
                    dirty_flags,
                    dirty_reason,
                }) = registry.set_prop(world, entity, comp_name, prop_name, value.clone())
                {
                    report.properties_changed += 1;
                    if let Some(tracker) = dirty_tracker.as_deref_mut() {
                        let _ = tracker.mark_dirty(world, entity, dirty_flags, dirty_reason);
                    }
                }
            }
        }
    }

    link.applied_template_revision = template.revision;
    Ok(report)
}

fn resolve_with_mode(
    template: &UiTemplateAsset,
    link: &UiPrefabInstanceLink,
    include_node_overrides: bool,
) -> Result<UiResolvedTemplateState, UiTemplateError> {
    let selected_axes = template
        .variant_set
        .resolve_selection(link.variant_key.as_deref(), &link.variant_axes)?;
    let matching_rules = template.variant_set.matching_rules(&selected_axes);

    let mut state = UiResolvedTemplateState {
        resolved_axes: selected_axes,
        ..UiResolvedTemplateState::default()
    };

    let mut slot_names_by_guid: BTreeMap<EntityGuid, (String, bool)> = BTreeMap::new();
    for node in &template.nodes {
        let slot_visible = node.slot.as_ref().is_none_or(|s| s.default_empty_visible);
        if let Some(slot) = &node.slot {
            slot_names_by_guid.insert(
                node.guid,
                (slot.slot_name.clone(), slot.default_empty_visible),
            );
        }
        state.nodes.insert(
            node.guid,
            UiResolvedTemplateNode {
                guid: node.guid,
                components: node.components.clone(),
                bound_slot_root: None,
                slot_visible,
            },
        );
    }

    // Seed exposed parameter defaults.
    for prop in &template.exposed_props {
        state
            .resolved_exposed_props
            .insert(prop.name.clone(), prop.default_value.clone());
    }

    // Apply variant exposed-default patches before fanning exposed props onto nodes.
    for rule in &matching_rules {
        for patch in &rule.patches {
            if let UiVariantPatchOp::SetExposedDefault { prop_name, value } = patch
                && let Some(def) = template.find_exposed_prop(prop_name)
            {
                validate_exposed_value_against_def(def, value)?;
                state
                    .resolved_exposed_props
                    .insert(prop_name.clone(), value.clone());
            }
        }
    }

    // Fan baseline (master + variant) exposed values onto target node fields.
    fan_out_exposed_props(
        &template.exposed_props,
        &state.resolved_exposed_props,
        &mut state.nodes,
    );

    // Apply explicit variant node patches cleanly atop baseline.
    for rule in &matching_rules {
        for patch in &rule.patches {
            if let UiVariantPatchOp::SetNodeProperty {
                target_node_guid,
                component_name,
                property_name,
                value,
            } = patch
            {
                if !value.is_finite_valid() {
                    return Err(UiTemplateError::NonFiniteValue {
                        context: format!("{component_name}.{property_name}"),
                    });
                }
                if let Some(node) = state.nodes.get_mut(target_node_guid) {
                    node.components
                        .entry(component_name.clone())
                        .or_default()
                        .insert(property_name.clone(), value.clone());
                }
            }
        }
    }

    // Apply instance-level typed exposed overrides, validating kinds/variants/finiteness.
    let mut overridden_exposed = BTreeMap::new();
    for ov in &link.exposed_overrides {
        let Some(def) = template.find_exposed_prop(&ov.prop_name) else {
            continue;
        };
        if ov.kind != def.kind {
            return Err(UiTemplateError::ExposedPropKindMismatch {
                prop_name: ov.prop_name.clone(),
                expected: def.kind,
                found: ov.kind,
            });
        }
        let decoded = UiExposedPropValue::from_json_str(&ov.json_value, ov.kind)?;
        validate_exposed_value_against_def(def, &decoded)?;
        state
            .resolved_exposed_props
            .insert(ov.prop_name.clone(), decoded.clone());
        overridden_exposed.insert(ov.prop_name.clone(), decoded);
        state.overrides_preserved += 1;
    }
    fan_out_exposed_props(
        &template.exposed_props,
        &overridden_exposed,
        &mut state.nodes,
    );

    // Apply explicit instance node-level diffs (`UiPropertyOverride`).
    if include_node_overrides {
        for ov in &link.overrides {
            let decoded: UiPropertyValue = serde_json::from_str(&ov.json_value).map_err(|err| {
                UiTemplateError::SerializationError {
                    detail: err.to_string(),
                }
            })?;
            if !decoded.is_finite_valid() {
                return Err(UiTemplateError::NonFiniteValue {
                    context: format!("{}.{}", ov.component_name, ov.field_path),
                });
            }
            if let Some(node) = state.nodes.get_mut(&ov.target_node_guid) {
                node.components
                    .entry(ov.component_name.clone())
                    .or_default()
                    .insert(ov.field_path.clone(), decoded);
                state.overrides_preserved += 1;
            }
        }
    }

    // Apply `<Slot>` child bindings (from exposed `Slot(...)` overrides and explicit `slot_bindings`).
    apply_slot_bindings(
        template,
        link,
        &state.resolved_exposed_props,
        &slot_names_by_guid,
        &mut state.nodes,
    );

    Ok(state)
}

fn validate_exposed_value_against_def(
    def: &UiExposedPropDef,
    value: &UiExposedPropValue,
) -> Result<(), UiTemplateError> {
    if value.kind() != def.kind {
        return Err(UiTemplateError::ExposedPropKindMismatch {
            prop_name: def.name.clone(),
            expected: def.kind,
            found: value.kind(),
        });
    }
    if !value.is_finite_valid() {
        return Err(UiTemplateError::NonFiniteValue {
            context: format!("exposed prop '{}'", def.name),
        });
    }
    if let UiExposedPropValue::Enum(variant) = value
        && !def.enum_variants.iter().any(|v| v == variant)
    {
        return Err(UiTemplateError::InvalidEnumOption {
            prop_name: def.name.clone(),
            variant: variant.clone(),
        });
    }
    Ok(())
}

fn fan_out_exposed_props(
    defs: &[UiExposedPropDef],
    values: &BTreeMap<String, UiExposedPropValue>,
    nodes: &mut BTreeMap<EntityGuid, super::diff::UiResolvedTemplateNode>,
) {
    for def in defs {
        let Some(val) = values.get(&def.name) else {
            continue;
        };
        let Some(prop_val) = val.to_property_value(&def.enum_variants) else {
            continue;
        };
        for target in &def.targets {
            if let Some(node) = nodes.get_mut(&target.target_node_guid) {
                node.components
                    .entry(target.component_name.clone())
                    .or_default()
                    .insert(target.property_name.clone(), prop_val.clone());
            }
        }
    }
}

fn apply_slot_bindings(
    template: &UiTemplateAsset,
    link: &UiPrefabInstanceLink,
    resolved_exposed: &BTreeMap<String, UiExposedPropValue>,
    slot_names_by_guid: &BTreeMap<EntityGuid, (String, bool)>,
    nodes: &mut BTreeMap<EntityGuid, UiResolvedTemplateNode>,
) {
    let mut slot_targets: BTreeMap<String, EntityGuid> = BTreeMap::new();
    for def in &template.exposed_props {
        if let Some(UiExposedPropValue::Slot(Some(child_guid))) = resolved_exposed.get(&def.name) {
            for target in &def.targets {
                if let Some(slot_name) = &target.slot_name {
                    slot_targets.insert(slot_name.clone(), *child_guid);
                }
            }
        }
    }
    for (slot_name, root_guid) in &link.slot_bindings {
        slot_targets.insert(slot_name.clone(), *root_guid);
    }

    for (guid, (slot_name, default_empty_visible)) in slot_names_by_guid {
        if let Some(node) = nodes.get_mut(guid) {
            let bound = slot_targets.get(slot_name).copied();
            node.bound_slot_root = bound;
            node.slot_visible = bound.is_some() || *default_empty_visible;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::template::schema::UiTemplateNodeSnapshot;
    use ae_plugin_api::{AssetGuid, UiSlot};

    #[test]
    fn test_apply_template_to_world_updates_slot_visibility_and_parent() {
        let root_guid = EntityGuid(0x1);
        let slot_guid = EntityGuid(0x2);
        let content_guid = EntityGuid(0x3);

        let mut template = UiTemplateAsset::new(AssetGuid(0xA0), "Card", root_guid, "Root");
        let mut slot_node = UiTemplateNodeSnapshot::new(slot_guid, Some(root_guid), "BodySlot");
        slot_node.slot = Some(UiSlot {
            slot_name: "body".to_owned(),
            default_empty_visible: false,
        });
        template.nodes.push(slot_node);

        let mut world = World::new();
        let root_ent = world.spawn((UiElement::default(),));
        let slot_ent = world.spawn((UiElement::default(), Parent(root_ent)));
        let content_ent = world.spawn((UiElement::default(),));
        let mut map = BTreeMap::new();
        map.insert(root_guid, root_ent);
        map.insert(slot_guid, slot_ent);
        map.insert(content_guid, content_ent);

        let registry = UiWidgetRegistry::new();
        let mut link = UiPrefabInstanceLink::new(AssetGuid(0xA0));

        // Unbound slot with default_empty_visible = false hides slot entity.
        let report_empty =
            apply_template_to_world(&template, &mut link, &map, &mut world, &registry, None)
                .expect("apply empty slot");
        assert_eq!(report_empty.slots_bound, 0);
        assert!(!world.get_copied::<UiElement>(slot_ent).expect("el").visible);

        // Bound slot reveals slot entity and reparents content under it.
        link.slot_bindings.push(("body".to_owned(), content_guid));
        let report_bound =
            apply_template_to_world(&template, &mut link, &map, &mut world, &registry, None)
                .expect("apply bound slot");
        assert_eq!(report_bound.slots_bound, 1);
        assert!(world.get_copied::<UiElement>(slot_ent).expect("el").visible);
        assert_eq!(
            world.get_copied::<Parent>(content_ent).expect("parent").0,
            slot_ent
        );

        // Negative case: unmapped bound GUID does not panic and still reports slot count.
        link.slot_bindings.clear();
        link.slot_bindings
            .push(("body".to_owned(), EntityGuid(0xDEAD)));
        let report_missing =
            apply_template_to_world(&template, &mut link, &map, &mut world, &registry, None)
                .expect("apply missing content guid");
        assert_eq!(report_missing.slots_bound, 1);
    }
}
