// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Skeletal Animation Inspector Card
//!
//! Provides inspection and playback feedback for AnimationPlayer components.

use crate::ui::iris_bridge::inspector::component_edit::emit_component_modify;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::{SectionDesc, draw_component_section_with};
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

#[inline]
const fn status_color(theme: Theme, state: ae_animation::AnimationState) -> Color {
    match state {
        ae_animation::AnimationState::Playing => theme.success,
        ae_animation::AnimationState::Paused => theme.warning,
        ae_animation::AnimationState::Stopped => theme.text_muted,
    }
}

fn draw_animation_skeleton_info(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    clip_duration: f32,
) {
    card.branch_ok(
        world.inspect::<ae_animation::Skeleton, _>(entity, |skel| skel.joints.len()),
        |card, joint_count| {
            card.key_value_number_named("AnimSkeletonInfo", "Joints", joint_count as f64, 0);
            card.key_value_number("Duration (s)", clip_duration as f64, 2);
        },
        |card, _| {
            card.label_desc_colored(
                "AnimSkeletonInfo",
                "Static 3D Mesh (No Armature found)",
                card.theme().warning,
            );
        },
    );
}

fn draw_animation_player_body(
    card: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    player: &ae_animation::AnimationPlayer,
    bus: &mut ActionBus<EngineUiAction>,
) {
    card.edit_snapshot(
        &(player.speed, player.looping),
        |inner, (speed, looping)| {
            inner.labeled_status(
                "Status",
                player.state.label(),
                status_color(inner.theme(), player.state),
            );
            inner.key_value("Clip", player.clip_name());
            draw_animation_skeleton_info(inner, world, entity, player.clip_duration());
            fields::prop_f32(inner, "Speed", speed, 0.0..=10.0, 0.05);
            fields::prop_bool(inner, "Looping", looping);
        },
        |_, (speed, looping)| {
            emit_component_modify(
                entity,
                "AnimationPlayer",
                &ae_animation::AnimationPlayer {
                    speed,
                    looping,
                    ..player.clone()
                },
                bus,
            );
        },
    );
}

/// Renders the declarative Animation Player component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates playback state, clip info, skeleton joints, aligned speed scrubber, and looping
/// toggle inside a collapsible Inspector section.
pub fn draw_animation_player_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    world
        .inspect::<ae_animation::AnimationPlayer, _>(entity, |player| {
            draw_component_section_with(
                scope,
                action_bus,
                SectionDesc::new(
                    "AnimationPlayerCard",
                    "AnimationPlayer",
                    "Animation Player",
                    "🎬",
                    Color::rgba(0.95, 0.45, 0.70, 1.0),
                ),
                |card, bus| draw_animation_player_body(card, world, entity, player, bus),
                |bus| {
                    emit_component_modify(
                        entity,
                        "AnimationPlayer",
                        &ae_animation::AnimationPlayer::default(),
                        bus,
                    );
                },
            );
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_animation_player_card_render_tag() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_animation::AnimationPlayer::default(),));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_animation_player_card(&mut scope, &world, entity, &mut bus);
        assert!(bus.is_empty());

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("AnimationPlayer")),
            "AnimationPlayer card must tag its options menu"
        );
        tree.set_popup_tag_active(section_menu_tag("AnimationPlayer"), true);
        let mut menu_scope = UiScope::new(&mut tree, root);
        draw_animation_player_card(&mut menu_scope, &world, entity, &mut bus);

        let del_tag = UiScope::action_tag("AnimationPlayer");
        assert!(
            tree.iter().any(|(_, n)| n.tag == del_tag),
            "AnimationPlayer card must tag Remove Component inside options menu"
        );
    }

    #[test]
    fn test_draw_animation_player_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_animation::AnimationPlayer {
            state: ae_animation::AnimationState::Playing,
            speed: 1.5,
            looping: true,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_animation_player_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("AnimationPlayerCard")),
            "AnimationPlayerCard container must be rendered"
        );
        let has_playing = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("LabeledStatusValue")
                && n.text.as_deref().is_some_and(|t| t.contains("PLAYING"))
        });
        assert!(has_playing, "LabeledStatusValue must display PLAYING");
        assert!(
            tree.iter().any(|(_, n)| n
                .text
                .as_deref()
                .is_some_and(|t| t.contains("No Clip Selected"))),
            "Clip readout must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("AnimSkeletonInfo")),
            "AnimSkeletonInfo must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("NumericDrag")),
            "Speed NumericDrag must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("Checkbox")),
            "Looping Checkbox must be rendered"
        );
    }

    #[test]
    fn test_draw_animation_player_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_animation_player_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("AnimationPlayerCard")),
            "AnimationPlayer card must safely do nothing when component missing"
        );
    }

    #[test]
    fn test_animation_domain_methods() {
        assert_eq!(ae_animation::AnimationState::Playing.label(), "▶ PLAYING");
        assert_eq!(ae_animation::AnimationState::Paused.label(), "⏸ PAUSED");
        assert_eq!(ae_animation::AnimationState::Stopped.label(), "⏹ STOPPED");
        let player = ae_animation::AnimationPlayer::default();
        assert_eq!(player.clip_name(), "No Clip Selected");
        assert_eq!(player.clip_duration(), 0.0);
    }
}
