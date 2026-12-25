// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Runtime motion FX state (`UiStateMachine`, `UiSpring`, `UiSpring2D`, `UiSharedElementMorph`,
//! `UiStaggerConfig`, `UiTextAnimator`) and `.aeuitemplate` instance resolution helpers owned by
//! [`UiRuntimeState`](super::UiRuntimeState).

use ae_ecs::{Entity, World};
use ae_plugin_api::UiScrollView;
use ae_plugin_api::{
    AssetGuid, EntityGuid, Name, Parent, UiElement, UiPrefabInstanceLink, UiRenderTransform,
};
use ae_ui::core::dirty::UiDirtyTracker;
use ae_ui::core::reflection::UiPropertyValue;
use ae_ui::core::reflection::UiWidgetRegistry;
use ae_ui::reactive::template::{
    UiResolvedTemplateState, UiTemplateAsset, UiTemplateError, apply_template_to_world,
    compute_property_override_diff, resolve_template_instance,
};
use ae_ui::reactive::{
    ScrollDrivenAnimTrack, UiAnimPlayer, UiMotionPathSampler, UiPerGlyphSample,
    UiSharedElementMorph, UiSpring, UiSpring2D, UiStaggerConfig, UiStateMachine, UiTextAnimator,
};
use std::collections::BTreeMap;

/// Cohesive per-frame UI motion state uniting interruptible state machines, physical springs,
/// shared-element layout morphs, stagger delays, scroll-driven tracks, motion-path samplers,
/// additive opacity offsets, and per-glyph text animators.
#[derive(Debug, Clone, Default)]
pub struct UiMotionFxState {
    /// Named runtime [`UiStateMachine`] instances stepped each frame.
    pub state_machines: BTreeMap<String, UiStateMachine>,
    /// Latest evaluated snapshot for each named machine in [`Self::state_machines`].
    pub state_machine_snapshots: BTreeMap<String, ae_ui::reactive::UiStateSnapshot>,
    /// Entity-to-named-machine bindings applying [`Self::state_machine_snapshots`] every tick.
    pub state_machine_bindings: BTreeMap<Entity, String>,
    /// Entity-bound [`UiStateMachine`] instances applying stepped snapshots onto `world`.
    pub entity_state_machines: BTreeMap<Entity, UiStateMachine>,
    /// Per-entity scalar springs driving `UiElement::alpha`.
    pub springs: BTreeMap<Entity, UiSpring>,
    /// Per-entity 2D springs driving `UiRenderTransform::translation`.
    pub springs_2d: BTreeMap<Entity, UiSpring2D>,
    /// Active shared-element layout morphs driving `UiElement` position/size.
    pub morphs: BTreeMap<Entity, UiSharedElementMorph>,
    /// Active scroll-driven opacity tracks `(scroll_source_entity, target_entity, track)`.
    pub scroll_driven_tracks: Vec<(Entity, Entity, ScrollDrivenAnimTrack)>,
    /// Active arc-length motion paths `(target_entity, sampler, progress_0_to_1, speed_per_sec)`.
    pub motion_paths: Vec<(Entity, UiMotionPathSampler, f32, f32)>,
    /// Active additive opacity offsets `(target_entity, delta_alpha, weight)`.
    pub additive_alpha_offsets: Vec<(Entity, f32, f32)>,
    /// Optional sibling stagger curve and running clock in seconds.
    pub active_stagger: Option<UiStaggerConfig>,
    /// Sibling entity list driven progressively by [`Self::active_stagger`].
    pub stagger_targets: Vec<Entity>,
    /// Elapsed time feeding [`Self::active_stagger`] and [`Self::text_animators`].
    pub elapsed_sec: f32,
    /// Per-entity procedural text animators (`Typewriter`, `Wave`, `Shake`).
    pub text_animators: BTreeMap<Entity, UiTextAnimator>,
}

impl UiMotionFxState {
    /// Creates an empty motion state.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Evaluates active stagger item progress `[0.0..1.0]` for sibling `index`.
    #[must_use]
    pub fn eval_stagger_item(&self, index: usize, reduce_motion: bool) -> f32 {
        self.active_stagger.map_or(1.0, |cfg| {
            cfg.item_progress(index, self.elapsed_sec, reduce_motion)
        })
    }

    /// Evaluates an entity's [`UiTextAnimator`] into caller-owned buffer `out`.
    pub fn sample_text_animator(
        &self,
        entity: Entity,
        glyph_count: usize,
        reduce_motion: bool,
        out: &mut Vec<UiPerGlyphSample>,
    ) -> bool {
        let Some(anim) = self.text_animators.get(&entity) else {
            out.clear();
            return false;
        };
        anim.evaluate(self.elapsed_sec, glyph_count, reduce_motion, out);
        true
    }

    /// Advances state machines, springs, morphs, stagger clock, and text animator clock by
    /// `dt_sec`, writing updated values directly into `world` and pruning finished morphs/dead
    /// entities.
    pub fn step(&mut self, world: &mut World, dt_sec: f32, reduce_motion: bool) {
        if dt_sec.is_finite() && dt_sec > 0.0 {
            self.elapsed_sec += dt_sec;
        }
        self.state_machine_snapshots
            .retain(|key, _| self.state_machines.contains_key(key));
        for (name, sm) in &mut self.state_machines {
            let snap = sm.step(dt_sec, reduce_motion);
            self.state_machine_snapshots.insert(name.clone(), snap);
        }
        self.state_machine_bindings.retain(|ent, name| {
            world.contains(*ent) && self.state_machine_snapshots.contains_key(name)
        });
        for (&ent, name) in &self.state_machine_bindings {
            if let Some(snap) = self.state_machine_snapshots.get(name) {
                let _ = world.mutate::<UiElement, _>(ent, |el| {
                    el.alpha = snap.alpha.clamp(0.0, 1.0);
                });
                let _ = world.mutate::<UiRenderTransform, _>(ent, |rt| {
                    rt.translation = snap.translation;
                    rt.scale = snap.scale;
                    rt.rotation_deg = snap.rotation_deg;
                });
            }
        }
        self.state_machine_bindings.retain(|ent, name| {
            world.contains(*ent) && self.state_machine_snapshots.contains_key(name)
        });
        for (&ent, name) in &self.state_machine_bindings {
            if let Some(snap) = self.state_machine_snapshots.get(name) {
                let _ = world.mutate::<UiElement, _>(ent, |el| {
                    el.alpha = snap.alpha.clamp(0.0, 1.0);
                });
                let _ = world.mutate::<UiRenderTransform, _>(ent, |rt| {
                    rt.translation = snap.translation;
                    rt.scale = snap.scale;
                    rt.rotation_deg = snap.rotation_deg;
                });
            }
        }
        self.entity_state_machines
            .retain(|ent, _| world.contains(*ent));
        for (&ent, sm) in &mut self.entity_state_machines {
            let snap = sm.step(dt_sec, reduce_motion);
            let _ = world.mutate::<UiElement, _>(ent, |el| {
                el.alpha = snap.alpha.clamp(0.0, 1.0);
            });
            let _ = world.mutate::<UiRenderTransform, _>(ent, |rt| {
                rt.translation = snap.translation;
                rt.scale = snap.scale;
                rt.rotation_deg = snap.rotation_deg;
            });
        }
        self.springs.retain(|ent, _| world.contains(*ent));
        for (&ent, spring) in &mut self.springs {
            if spring.step(dt_sec, reduce_motion) {
                let alpha = spring.value.clamp(0.0, 1.0);
                let _ = world.mutate::<UiElement, _>(ent, |el| el.alpha = alpha);
            }
        }
        self.springs_2d.retain(|ent, _| world.contains(*ent));
        for (&ent, spring) in &mut self.springs_2d {
            if spring.step(dt_sec, reduce_motion) {
                let pos = [spring.x.value, spring.y.value];
                let _ = world.mutate::<UiRenderTransform, _>(ent, |rt| rt.translation = pos);
            }
        }
        self.morphs.retain(|&ent, morph| {
            if !world.contains(ent) {
                return false;
            }
            let rect = morph.step_rect(dt_sec, reduce_motion);
            let _ = world.mutate::<UiElement, _>(ent, |el| {
                el.anchored_position = [rect.min_x, rect.min_y];
                el.size_delta = [rect.width().max(0.0), rect.height().max(0.0)];
            });
            morph.elapsed_sec < morph.duration_sec
        });
        self.scroll_driven_tracks
            .retain(|(src, dst, _)| world.contains(*src) && world.contains(*dst));
        for &(src, dst, ref track) in &self.scroll_driven_tracks {
            if let Ok(scroll_y) = world.inspect::<UiScrollView, _>(src, |s| s.scroll_offset[1]) {
                let _ = UiAnimPlayer::apply_scroll_driven_alpha(
                    world,
                    dst,
                    track,
                    scroll_y,
                    reduce_motion,
                );
            }
        }
        let safe_dt = if dt_sec.is_finite() && dt_sec > 0.0 {
            dt_sec
        } else {
            0.0
        };
        self.motion_paths
            .retain(|(ent, _, _, _)| world.contains(*ent));
        for (ent, sampler, progress, speed) in &mut self.motion_paths {
            let s = if speed.is_finite() { *speed } else { 0.0 };
            *progress = (*progress + s * safe_dt).clamp(0.0, 1.0);
            let _ = UiAnimPlayer::apply_motion_path_transform(
                world,
                *ent,
                sampler,
                *progress,
                reduce_motion,
            );
        }
        self.additive_alpha_offsets
            .retain(|(ent, _, _)| world.contains(*ent));
        for &(ent, delta_alpha, weight) in &self.additive_alpha_offsets {
            let _ =
                UiAnimPlayer::apply_additive_alpha(world, ent, delta_alpha, weight, reduce_motion);
        }
        self.text_animators.retain(|ent, _| world.contains(*ent));
        self.stagger_targets.retain(|ent| world.contains(*ent));
        if self.active_stagger.is_some() {
            for idx in 0..self.stagger_targets.len() {
                let ent = self.stagger_targets[idx];
                let progress = self.eval_stagger_item(idx, reduce_motion);
                let _ = world.mutate::<UiElement, _>(ent, |el| el.alpha = progress);
            }
        }
    }

    /// Clears all transient motion instances and resets the clock.
    /// Clones a named loaded `.aeuism` template onto `entity` for live visual-state transitions
    /// and links `entity` to the named snapshot map for continuous playback updates.
    pub fn bind_entity_state_machine(&mut self, entity: Entity, template_name: &str) -> bool {
        let Some(template) = self.state_machines.get(template_name) else {
            return false;
        };
        self.entity_state_machines.insert(entity, template.clone());
        self.state_machine_bindings
            .insert(entity, template_name.to_owned());
        true
    }

    /// Clears all motion state machines, snapshots, springs, morphs, paths, and text animators.
    pub fn clear(&mut self) {
        self.state_machines.clear();
        self.state_machine_snapshots.clear();
        self.state_machine_bindings.clear();
        self.entity_state_machines.clear();
        self.springs.clear();
        self.springs_2d.clear();
        self.morphs.clear();
        self.scroll_driven_tracks.clear();
        self.motion_paths.clear();
        self.additive_alpha_offsets.clear();
        self.active_stagger = None;
        self.stagger_targets.clear();
        self.elapsed_sec = 0.0;
        self.text_animators.clear();
    }
}

/// Resolves every [`UiPrefabInstanceLink`] in `world` against registered `templates`.
pub fn resolve_world_template_instances(
    world: &World,
    templates: &BTreeMap<AssetGuid, UiTemplateAsset>,
) -> Vec<(Entity, UiResolvedTemplateState)> {
    let mut out = Vec::new();
    for (ent, link) in world.query::<(Entity, &UiPrefabInstanceLink)>().iter() {
        let Some(template) = templates.get(&link.template_asset) else {
            continue;
        };
        if let Ok(resolved) = resolve_template_instance(template, link) {
            out.push((ent, resolved));
        }
    }
    out
}

/// Deterministic allocation-free FNV-1a digest capturing all per-instance overrides and slot
/// bindings on a [`UiPrefabInstanceLink`] so changes at an unchanged `template.revision` still
/// trigger re-application.
#[must_use]
pub fn compute_instance_link_digest(link: &UiPrefabInstanceLink) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    let mut feed_bytes = |bytes: &[u8]| {
        for &b in bytes {
            hash ^= u64::from(b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    };
    feed_bytes(&link.template_asset.as_u128().to_le_bytes());
    for (axis, val) in &link.variant_axes {
        feed_bytes(axis.as_bytes());
        feed_bytes(&[0xFF]);
        feed_bytes(val.as_bytes());
        feed_bytes(&[0xFE]);
    }
    for ov in &link.exposed_overrides {
        feed_bytes(ov.prop_name.as_bytes());
        feed_bytes(&[0xFD]);
        feed_bytes(ov.json_value.as_bytes());
        feed_bytes(&[0xFE]);
    }
    for ov in &link.overrides {
        feed_bytes(&ov.target_node_guid.0.to_le_bytes());
        feed_bytes(ov.component_name.as_bytes());
        feed_bytes(ov.field_path.as_bytes());
        feed_bytes(&[0xFC]);
        feed_bytes(ov.json_value.as_bytes());
        feed_bytes(&[0xFE]);
    }
    for (slot_name, target_guid) in &link.slot_bindings {
        feed_bytes(slot_name.as_bytes());
        feed_bytes(&[0xFB]);
        feed_bytes(&target_guid.0.to_le_bytes());
        feed_bytes(&[0xFE]);
    }
    hash
}

/// Cohesive world-sync context passed to [`bind_template_instance_slot`].
pub struct TemplateSyncContext<'a> {
    /// Registered master templates keyed by persistent asset GUID.
    pub templates: &'a BTreeMap<AssetGuid, UiTemplateAsset>,
    /// Explicit per-instance `(template_node_guid -> live_entity)` maps.
    pub node_maps: &'a BTreeMap<Entity, BTreeMap<EntityGuid, Entity>>,
    /// Last applied override/`slot_bindings` digest per instance root.
    pub link_digests: &'a mut BTreeMap<Entity, u64>,
    /// Shared widget reflection registry.
    pub registry: &'a UiWidgetRegistry,
    /// Optional dirty invalidation tracker.
    pub dirty_tracker: Option<&'a mut UiDirtyTracker>,
}

/// Spawns every node in `template` into `world`, attaches a [`UiPrefabInstanceLink`] to the root
/// entity, records the full `(template_node_guid -> live_entity)` mapping inside `node_maps`, and
/// applies initial `<Slot>` visibility/reparenting and reflected properties.
pub fn instantiate_template_into_world(
    world: &mut World,
    template: &UiTemplateAsset,
    node_maps: &mut BTreeMap<Entity, BTreeMap<EntityGuid, Entity>>,
    link_digests: &mut BTreeMap<Entity, u64>,
    registry: &UiWidgetRegistry,
    dirty_tracker: Option<&mut UiDirtyTracker>,
) -> Option<(Entity, BTreeMap<EntityGuid, Entity>)> {
    let root_node_guid = template.root_node_guid;
    if template.nodes.is_empty() {
        return None;
    }
    let mut guid_to_entity: BTreeMap<EntityGuid, Entity> = BTreeMap::new();
    for node in &template.nodes {
        let ent = world.spawn((
            UiElement::default(),
            EntityGuid(node.guid.0),
            Name(node.name.clone()),
        ));
        if let Some(slot) = &node.slot {
            let _ = world.insert_one(ent, slot.clone());
        }
        for (comp_name, props) in &node.components {
            let _ = registry.ensure_component(world, ent, comp_name);
            for (prop_name, prop_val) in props {
                let _ = registry.set_prop(world, ent, comp_name, prop_name, prop_val.clone());
            }
        }
        guid_to_entity.insert(node.guid, ent);
    }
    for node in &template.nodes {
        if let (Some(&child), Some(parent_guid)) =
            (guid_to_entity.get(&node.guid), node.parent_guid)
            && let Some(&parent) = guid_to_entity.get(&parent_guid)
        {
            let _ = world.insert_one(child, Parent(parent));
        }
    }
    let root_ent = guid_to_entity.get(&root_node_guid).copied().or_else(|| {
        template
            .nodes
            .first()
            .and_then(|n| guid_to_entity.get(&n.guid).copied())
    })?;
    let mut link = UiPrefabInstanceLink::new(template.asset_guid);
    let _ = apply_template_to_world(
        template,
        &mut link,
        &guid_to_entity,
        world,
        registry,
        dirty_tracker,
    );
    let digest = compute_instance_link_digest(&link);
    let _ = world.insert_one(root_ent, link);
    node_maps.insert(root_ent, guid_to_entity.clone());
    link_digests.insert(root_ent, digest);
    Some((root_ent, guid_to_entity))
}

/// Binds `bound_root_guid` to named `<Slot>` `slot_name` on live template instance `instance_root`
/// and immediately re-applies `<Slot>` visibility and `Parent` reparenting when the template is
/// registered.
pub fn bind_template_instance_slot(
    world: &mut World,
    instance_root: Entity,
    slot_name: &str,
    bound_root_guid: EntityGuid,
    ctx: &mut TemplateSyncContext<'_>,
) -> bool {
    let Ok(updated) = world.mutate::<UiPrefabInstanceLink, _>(instance_root, |link| {
        link.bind_slot(slot_name, bound_root_guid);
        true
    }) else {
        return false;
    };
    if !updated {
        return false;
    }
    let _ = apply_stale_world_template_instances(
        world,
        ctx.templates,
        ctx.node_maps,
        Some(ctx.link_digests),
        ctx.registry,
        ctx.dirty_tracker.as_deref_mut(),
    );
    true
}

fn build_fallback_node_map(
    world: &World,
    template: &UiTemplateAsset,
    link: &UiPrefabInstanceLink,
    root_ent: Entity,
) -> BTreeMap<EntityGuid, Entity> {
    let mut map = BTreeMap::new();
    if let Some(root) = template.nodes.first() {
        map.insert(root.guid, root_ent);
    }
    let world_guids: BTreeMap<EntityGuid, Entity> = world
        .query::<(Entity, &EntityGuid)>()
        .iter()
        .map(|(e, g)| (*g, e))
        .collect();
    for node in &template.nodes {
        if let Some(&ent) = world_guids.get(&node.guid) {
            map.entry(node.guid).or_insert(ent);
        }
    }
    for (_, bound_guid) in &link.slot_bindings {
        if let Some(&ent) = world_guids.get(bound_guid) {
            map.entry(*bound_guid).or_insert(ent);
        }
    }
    map
}

/// Steps the active [`ae_ui::flow::UiScreenFlowController`] and synchronizes `UiElement::visible`
/// across mapped `screen_roots`.
pub(crate) fn step_screen_flow_and_visibility(
    flow: Option<&mut ae_ui::flow::UiScreenFlowController>,
    screen_roots: &BTreeMap<String, Entity>,
    world: &mut World,
    dt_sec: f32,
    reduce_motion: bool,
) -> Vec<ae_ui::flow::UiScreenLifecycleEvent> {
    let Some(controller) = flow else {
        return Vec::new();
    };
    let events = controller.step(dt_sec, reduce_motion);
    if !screen_roots.is_empty() {
        let _ = controller.sync_screen_visibility(world, screen_roots);
    }
    events
}

/// Applies outdated [`UiPrefabInstanceLink`] instances in `world` whose
/// `applied_template_revision != template.revision` or whose instance override/`slot_bindings`
/// digest changed since the last application.
pub fn apply_stale_world_template_instances(
    world: &mut World,
    templates: &BTreeMap<AssetGuid, UiTemplateAsset>,
    node_maps: &BTreeMap<Entity, BTreeMap<EntityGuid, Entity>>,
    mut link_digests: Option<&mut BTreeMap<Entity, u64>>,
    registry: &UiWidgetRegistry,
    mut dirty_tracker: Option<&mut UiDirtyTracker>,
) -> usize {
    let candidates: Vec<(Entity, AssetGuid, u64)> = world
        .query::<(Entity, &UiPrefabInstanceLink)>()
        .iter()
        .map(|(ent, link)| (ent, link.template_asset, link.applied_template_revision))
        .collect();
    let mut updated = 0usize;
    for (ent, template_guid, applied_rev) in candidates {
        let Some(template) = templates.get(&template_guid) else {
            continue;
        };
        let Ok(mut link) = world.get_cloned::<UiPrefabInstanceLink>(ent) else {
            continue;
        };
        let current_digest = compute_instance_link_digest(&link);
        let prev_digest = link_digests.as_deref().and_then(|m| m.get(&ent).copied());
        let digest_changed = match prev_digest {
            Some(prev) => prev != current_digest,
            None => {
                !link.slot_bindings.is_empty()
                    || !link.overrides.is_empty()
                    || !link.exposed_overrides.is_empty()
                    || !link.variant_axes.is_empty()
            }
        };
        if applied_rev == template.revision && !digest_changed {
            continue;
        }
        let fallback_map;
        let map = if let Some(explicit) = node_maps.get(&ent) {
            explicit
        } else {
            fallback_map = build_fallback_node_map(world, template, &link, ent);
            &fallback_map
        };
        let mut combined_map;
        let resolved_map = if link.slot_bindings.is_empty() {
            map
        } else {
            combined_map = map.clone();
            for (_, bound_guid) in &link.slot_bindings {
                if !combined_map.contains_key(bound_guid)
                    && let Some((found, _)) = world
                        .query::<(Entity, &EntityGuid)>()
                        .iter()
                        .find(|(_, g)| **g == *bound_guid)
                {
                    combined_map.insert(*bound_guid, found);
                }
            }
            &combined_map
        };
        if apply_template_to_world(
            template,
            &mut link,
            resolved_map,
            world,
            registry,
            dirty_tracker.as_deref_mut(),
        )
        .is_ok()
        {
            let _ = world.mutate::<UiPrefabInstanceLink, _>(ent, |dst| *dst = link);
            if let Some(digests) = link_digests.as_deref_mut() {
                digests.insert(ent, current_digest);
            }
            updated += 1;
        }
    }
    updated
}

/// Applies minimal override diff tracking onto a [`UiPrefabInstanceLink`] against `template`.
pub fn record_template_override_diff(
    template: &UiTemplateAsset,
    link: &mut UiPrefabInstanceLink,
    target_node_guid: EntityGuid,
    component_name: &str,
    property_name: &str,
    edited_value: &UiPropertyValue,
) -> Result<bool, UiTemplateError> {
    compute_property_override_diff(
        template,
        link,
        target_node_guid,
        component_name,
        property_name,
        edited_value,
    )
}
