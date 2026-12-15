// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Modular In-Game HUD Subsystem & Gameplay Event Bridge.
//!
//! Bridges gameplay events (`DamageEvent`, `HealEvent`, `ScoreEvent`) to user-defined
//! ECS UI entities tagged with `PlayerHealthBarTag` and `ScoreDisplayTag`.

use ae_core::events::{DamageEvent, DynamicEventBus, HealEvent, ScoreEvent};
use ae_ecs::{ComponentRegistry, Entity, World};
use ae_plugin_api::{
    CharacterAction, PlayerHealthBarTag, PlayerTag, ScoreDisplayTag, UiElement, UiProgressBar,
    UiText,
};

/// State tracker for active in-game HUD session.
pub struct InGameHudState {
    /// Current accumulated player score.
    pub current_score: i32,
    /// Current player health value synchronized with HUD bars.
    pub player_health: f32,
    /// Maximum player health upper bound.
    pub player_max_health: f32,
    /// Prefix prepended to [`ScoreDisplayTag`] text labels (default `"SCORE: "`).
    pub score_prefix: String,
    /// Zero-pad width for numeric score formatting (default `5`).
    pub score_digits: usize,
}

impl Default for InGameHudState {
    fn default() -> Self {
        Self::new()
    }
}

impl InGameHudState {
    /// Creates a new HUD state with full health and 0 score.
    #[must_use]
    pub fn new() -> Self {
        Self {
            current_score: 0,
            player_health: 100.0,
            player_max_health: 100.0,
            score_prefix: "SCORE: ".to_string(),
            score_digits: 5,
        }
    }

    fn format_score(&self) -> String {
        let width = self.score_digits.min(12);
        format!("{}{:0width$}", self.score_prefix, self.current_score)
    }

    /// Resets health and score counters and synchronizes existing HUD widgets in `world`.
    pub fn reset(&mut self, world: &mut World) {
        self.current_score = 0;
        self.player_health = self.player_max_health;

        for (_, bar) in world.query_mut::<(&PlayerHealthBarTag, &mut UiProgressBar)>() {
            bar.value = bar.max;
        }
        let formatted = self.format_score();
        for (_, text) in world.query_mut::<(&ScoreDisplayTag, &mut UiText)>() {
            text.text.clone_from(&formatted);
        }
    }

    /// Processes incoming gameplay events and updates corresponding HUD entities.
    pub fn update_from_events(&mut self, world: &mut World, event_bus: &mut DynamicEventBus) {
        if let Some(events) = event_bus.receive::<ScoreEvent>() {
            for ev in events {
                self.current_score = (self.current_score + ev.delta).max(0);
                let formatted = self.format_score();
                for (_, text) in world.query_mut::<(&ScoreDisplayTag, &mut UiText)>() {
                    text.text.clone_from(&formatted);
                }
            }
        }

        if let Some(events) = event_bus.receive::<DamageEvent>() {
            for ev in events {
                if !world.has::<PlayerTag>(ev.target) {
                    continue;
                }
                self.player_health = (self.player_health - ev.amount).max(0.0);
                for (_, bar) in world.query_mut::<(&PlayerHealthBarTag, &mut UiProgressBar)>() {
                    bar.value = self.player_health;
                    let fraction = bar.fraction();
                    bar.fill_color = if fraction < 0.3 {
                        [0.9, 0.2, 0.2, 1.0]
                    } else if fraction < 0.6 {
                        [0.9, 0.75, 0.2, 1.0]
                    } else {
                        [0.2, 0.85, 0.35, 1.0]
                    };
                }
            }
        }

        if let Some(events) = event_bus.receive::<HealEvent>() {
            for ev in events {
                if !world.has::<PlayerTag>(ev.target) {
                    continue;
                }
                self.player_health = (self.player_health + ev.amount).min(self.player_max_health);
                for (_, bar) in world.query_mut::<(&PlayerHealthBarTag, &mut UiProgressBar)>() {
                    bar.value = self.player_health;
                    if bar.fraction() >= 0.6 {
                        bar.fill_color = [0.2, 0.85, 0.35, 1.0];
                    }
                }
            }
        }
    }
}

/// Derives a deterministic 64-bit Iris UI semantic tag for a standalone in-game [`UiText`] entity,
/// allowing Play HUD counters and labels to update via `InPlaceRefresh` without rebuilding `Viewport`.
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
    mix_hash(acc, elem.anchor as u64);
    mix_hash(acc, u64::from(elem.offset[0].to_bits()));
    mix_hash(acc, u64::from(elem.offset[1].to_bits()));
    mix_hash(acc, u64::from(elem.size[0].to_bits()));
    mix_hash(acc, u64::from(elem.size[1].to_bits()));
}

/// Computes a deterministic 64-bit FNV-1a structural digest across live Play-mode HUD entities
/// (`UiElement`), pause menu markers (`PauseMenuUiTag`), and weapon-reticle selection state without
/// heap allocations.
///
/// Does NOT hash unrelated world structural revisions (e.g. non-UI bullet/enemy spawns) and
/// excludes mutable [`UiText::text`] / [`UiText::color`] fields on text-only HUD labels so score,
/// wave, and timer updates stay inside `InPlaceRefresh` without rebuilding the Viewport panel.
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
    use ae_plugin_api::{UiAnchor, UiElement};

    #[test]
    fn test_in_game_hud_event_reactions_and_clamping() {
        let mut world = World::new();
        let mut event_bus = DynamicEventBus::new();
        let mut hud = InGameHudState::new();

        let player = world.spawn((PlayerTag,));
        let enemy = world.spawn(());

        let health_bar_ent = world.spawn((
            PlayerHealthBarTag,
            UiElement::new(UiAnchor::TopLeft, [100.0, 30.0], [200.0, 20.0]),
            UiProgressBar {
                min: 0.0,
                max: 100.0,
                value: 100.0,
                ..Default::default()
            },
        ));

        let score_ent = world.spawn((
            ScoreDisplayTag,
            UiElement::new(UiAnchor::TopRight, [-100.0, 30.0], [150.0, 24.0]),
            UiText::new("SCORE: 00000", 16.0),
        ));

        // Non-player damage must not affect player health bar
        event_bus.send(DamageEvent {
            source: None,
            target: enemy,
            amount: 50.0,
            hit_point: None,
            hit_normal: None,
        });
        event_bus.send(DamageEvent {
            source: None,
            target: player,
            amount: 40.0,
            hit_point: None,
            hit_normal: None,
        });
        event_bus.send(ScoreEvent {
            delta: -10,
            new_total: 0,
        });
        event_bus.send(ScoreEvent {
            delta: 250,
            new_total: 250,
        });

        hud.update_from_events(&mut world, &mut event_bus);

        assert_eq!(hud.player_health, 60.0);
        assert_eq!(hud.current_score, 250);

        let bar_val = world
            .inspect::<UiProgressBar, _>(health_bar_ent, |b| b.value)
            .expect("bar value");
        assert_eq!(bar_val, 60.0);

        let score_text = world
            .inspect::<UiText, _>(score_ent, |t| t.text.clone())
            .expect("score text");
        assert_eq!(score_text, "SCORE: 00250");
    }

    #[test]
    fn test_compute_play_hud_digest_ignores_non_hud_spawns_and_live_text_content() {
        let mut world = World::new();
        let registry = ComponentRegistry::new();
        let score_ent = world.spawn((
            ScoreDisplayTag,
            UiElement::new(UiAnchor::TopLeft, [20.0, 20.0], [200.0, 24.0]),
            UiText::new("SCORE: 00000", 16.0),
        ));
        let baseline = compute_play_hud_digest(&world, None, &registry);

        // Spawning and despawning gameplay entities (bullets/enemies) must NOT invalidate HUD digest.
        let bullet = world.spawn((PlayerTag,));
        assert_eq!(compute_play_hud_digest(&world, None, &registry), baseline);
        assert!(world.despawn(bullet).is_ok());
        assert_eq!(compute_play_hud_digest(&world, None, &registry), baseline);

        // Updating live score text content/color must stay inside InPlaceRefresh without HUD rebuild.
        if let Ok(t) = world.get_mut::<UiText>(score_ent) {
            t.text = "SCORE: 09999".to_owned();
            t.color = [0.2, 1.0, 0.4, 1.0];
        }
        assert_eq!(compute_play_hud_digest(&world, None, &registry), baseline);

        // Changing HUD layout/visibility or spawning PauseMenuUiTag MUST invalidate HUD digest.
        if let Ok(e) = world.get_mut::<UiElement>(score_ent) {
            e.visible = false;
        }
        let after_hide = compute_play_hud_digest(&world, None, &registry);
        assert_ne!(after_hide, baseline);
    }
}
