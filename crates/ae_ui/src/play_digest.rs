// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Live-text semantic tag derivation and allocation-free Play-mode UI structural digest.
//!
//! Computes deterministic FNV-1a digests across [`UiElement`] hierarchy nodes so live
//! [`UiText`] content changes stay inside `InPlaceRefresh` without rebuilding UI containers.

use ae_ecs::{ComponentRegistry, Entity, World};
use ae_plugin_api::{CharacterAction, UiElement, UiProgressBar, UiText};

/// Derives a deterministic 64-bit Iris UI semantic tag for a standalone in-game [`UiText`] entity,
/// allowing Play UI counters and labels to update via `InPlaceRefresh` without rebuilding `Viewport`.
#[inline]
#[must_use]
pub const fn hud_text_tag(entity: Entity) -> u64 {
    0xAE01_0000_0000_0000 ^ (entity.to_bits().get() & 0x0000_FFFF_FFFF_FFFF)
}

#[inline]
fn mix_hash(acc: &mut u64, val: u64) {
    *acc ^= val;
    *acc = acc.wrapping_mul(0x0100_0000_01b3);
}

#[inline]
fn hash_ui_element_layout(acc: &mut u64, elem: &UiElement) {
    mix_hash(acc, u64::from(elem.visible));
    mix_hash(acc, elem.z_index as i64 as u64);
    mix_hash(acc, u64::from(elem.ignore_layout));
    mix_hash(acc, u64::from(elem.anchor_min[0].to_bits()));
    mix_hash(acc, u64::from(elem.anchor_min[1].to_bits()));
    mix_hash(acc, u64::from(elem.anchor_max[0].to_bits()));
    mix_hash(acc, u64::from(elem.anchor_max[1].to_bits()));
    mix_hash(acc, u64::from(elem.anchored_position[0].to_bits()));
    mix_hash(acc, u64::from(elem.anchored_position[1].to_bits()));
    mix_hash(acc, u64::from(elem.size_delta[0].to_bits()));
    mix_hash(acc, u64::from(elem.size_delta[1].to_bits()));
}

/// Computes a deterministic 64-bit FNV-1a structural digest across active Play-mode UI entities
/// (`UiElement`), pause menu markers (`PauseMenuUiTag`), and character action selection state
/// without heap allocations.
///
/// Does NOT hash unrelated world structural revisions (e.g. non-UI entity spawns) and
/// excludes mutable [`UiText::text`] / [`UiText::color`] fields on standalone text labels so
/// runtime label updates stay inside `InPlaceRefresh` without rebuilding the Viewport panel.
#[must_use]
pub fn compute_play_hud_digest(
    world: &World,
    selected_entity: Option<Entity>,
    registry: &ComponentRegistry,
) -> u64 {
    let mut digest = 0xcbf2_9ce4_8422_2325_u64;
    mix_hash(
        &mut digest,
        u64::from(
            world
                .query::<&crate::layout::PauseMenuUiTag>()
                .iter()
                .next()
                .is_some(),
        ),
    );
    let has_action = selected_entity
        .filter(|&sel| {
            world.has::<ae_plugin_api::PlayerTag>(sel)
                || world.has::<ae_plugin_api::CharacterController>(sel)
        })
        .map_or_else(
            || {
                world
                    .query::<(&ae_plugin_api::PlayerTag, &CharacterAction)>()
                    .iter()
                    .next()
                    .is_some()
                    || world
                        .query::<(&ae_plugin_api::CharacterController, &CharacterAction)>()
                        .iter()
                        .next()
                        .is_some()
            },
            |sel| world.has::<CharacterAction>(sel),
        );
    mix_hash(&mut digest, u64::from(has_action));

    for (entity, elem) in world.query::<(Entity, &UiElement)>().iter() {
        mix_hash(&mut digest, entity.to_bits().get());
        hash_ui_element_layout(&mut digest, elem);
        let is_pure_live_text = world.has::<UiText>(entity)
            && !world.has::<ae_plugin_api::UiPanel>(entity)
            && !world.has::<ae_plugin_api::UiButton>(entity)
            && !world.has::<UiProgressBar>(entity)
            && !world.has::<ae_plugin_api::UiSlider>(entity)
            && !world.has::<ae_plugin_api::UiCheckbox>(entity)
            && !world.has::<ae_plugin_api::UiImage>(entity)
            && !world.has::<ae_plugin_api::UiTextInput>(entity);
        if is_pure_live_text {
            let _ = world.inspect::<UiText, _>(entity, |t| {
                mix_hash(&mut digest, u64::from(t.font_size.to_bits()));
                mix_hash(&mut digest, t.alignment as u64);
                mix_hash(&mut digest, u64::from(t.shadow_color.is_some()));
            });
        } else if let Some(comp_hash) = registry.hash_entity(world, entity) {
            mix_hash(&mut digest, comp_hash);
        }
    }
    digest
}

#[cfg(test)]
mod tests {
    use super::*;
    use ae_ecs::World;
    use ae_plugin_api::{PlayerTag, UiAnchor, UiElement};

    #[test]
    fn test_compute_play_hud_digest_ignores_non_ui_spawns_and_live_text_content() {
        let mut world = World::new();
        let registry = ComponentRegistry::new();
        let empty_digest = compute_play_hud_digest(&world, None, &registry);

        let text_ent = world.spawn((
            UiElement::new(UiAnchor::TopLeft, [20.0, 20.0], [200.0, 24.0]),
            UiText::new("Status: Idle", 16.0),
        ));
        let baseline = compute_play_hud_digest(&world, None, &registry);
        assert_ne!(baseline, empty_digest);

        // Spawning and despawning non-UI entities must NOT invalidate UI digest.
        let prop = world.spawn((PlayerTag,));
        assert_eq!(compute_play_hud_digest(&world, None, &registry), baseline);
        assert!(world.despawn(prop).is_ok());
        assert_eq!(compute_play_hud_digest(&world, None, &registry), baseline);

        // Updating standalone UiText content/color stays inside InPlaceRefresh without rebuild.
        if let Ok(t) = world.get_mut::<UiText>(text_ent) {
            t.text = "Status: Active".to_owned();
            t.color = [0.2, 1.0, 0.4, 1.0];
        }
        assert_eq!(compute_play_hud_digest(&world, None, &registry), baseline);

        // Changing UI layout visibility or spawning PauseMenuUiTag MUST invalidate the digest.
        if let Ok(e) = world.get_mut::<UiElement>(text_ent) {
            e.visible = false;
        }
        let after_hide = compute_play_hud_digest(&world, None, &registry);
        assert_ne!(after_hide, baseline);
    }

    #[test]
    fn test_hud_text_tag_distinguishes_entities_and_empty_world_is_stable() {
        let mut world = World::new();
        let registry = ComponentRegistry::new();
        assert_eq!(
            compute_play_hud_digest(&world, Some(Entity::DANGLING), &registry),
            compute_play_hud_digest(&world, None, &registry)
        );
        let a = world.spawn(());
        let b = world.spawn(());
        assert_ne!(hud_text_tag(a), hud_text_tag(b));
    }
}
