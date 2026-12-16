// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Audio Components Inspector Cards
//!
//! Provides inspection cards for AudioSource and AudioListener components.

use crate::ui::iris_bridge::inspector::component_edit::edit_component_section;
use crate::ui::iris_bridge::inspector::fields;
use crate::ui::iris_bridge::inspector::section::{SectionDesc, draw_component_section};
use crate::ui::types::EngineUiAction;
use irisui::prelude::*;
use irisui::workbench::ActionBus;

/// Opens the native audio file picker dialog and returns the selected file path string, if chosen.
#[must_use]
fn pick_audio_file_path() -> Option<String> {
    rfd::FileDialog::new()
        .add_filter("Audio Files", &["wav", "ogg", "mp3", "flac"])
        .pick_file()
        .map(|p| p.to_string_lossy().into_owned())
}

/// Applies a selected audio file path to an [`ae_audio::AudioSource`] component.
pub fn apply_picked_audio_path(audio: &mut ae_audio::AudioSource, path: String) {
    audio.sound_path = path;
    audio.is_playing = true;
}

fn unit_audio_listener_reset() {}

fn draw_audio_source_body(
    card: &mut UiScope<'_>,
    audio: &mut ae_audio::AudioSource,
    is_2d_mode: bool,
) {
    card.asset_slot_row(
        AssetSlotConfig::untagged("Sound", &audio.sound_path, "Select sound...")
            .with_play_state(audio.is_playing)
            .with_icon(crate::ui::iris_bridge::icons::ICON_FOLDER),
    )
    .on_pick(|| {
        pick_audio_file_path()
            .into_iter()
            .for_each(|path| apply_picked_audio_path(audio, path));
    })
    .on_play_toggle(|| {
        audio.is_playing = !audio.is_playing;
    });

    fields::prop_f32(card, "Volume", &mut audio.volume, 0.0..=1.0, 0.02);
    fields::prop_f32(card, "Pitch", &mut audio.pitch, 0.1..=10.0, 0.05);
    if !is_2d_mode {
        fields::prop_bool(card, "Spatial 3D Audio", &mut audio.is_spatial);
    }
    fields::prop_bool(card, "Looping", &mut audio.looping);
    fields::prop_bool(card, "Play on Start", &mut audio.play_on_start);
}

/// Renders the declarative Audio Source component card into [`UiScope`],
/// hiding the 3D spatial option when `is_2d_mode` is `true`.
pub fn draw_audio_source_card_for_mode(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    is_2d_mode: bool,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    edit_component_section::<ae_audio::AudioSource>(
        scope,
        world,
        entity,
        SectionDesc::new(
            "AudioSourceCard",
            "AudioSource",
            "Audio Source",
            "🔊",
            Color::rgba(0.22, 0.74, 0.97, 1.0),
        ),
        action_bus,
        |card, audio| draw_audio_source_body(card, audio, is_2d_mode),
    );
}

/// Renders the declarative Audio Source component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Encapsulates asset file slot, volume/pitch scrubbers, and spatial/looping/play-on-start checkboxes with zero intermediate variable plumbing.
pub fn draw_audio_source_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    action_bus: &mut ActionBus<EngineUiAction>,
) {
    draw_audio_source_card_for_mode(scope, world, entity, false, action_bus);
}

/// Renders the declarative Audio Listener component card into [`UiScope`] if present on [`ae_ecs::Entity`].
///
/// Displays the 3D spatial microphone status with zero intermediate variable plumbing.
pub fn draw_audio_listener_card(
    scope: &mut UiScope<'_>,
    world: &ae_ecs::World,
    entity: ae_ecs::Entity,
    _action_bus: &mut ActionBus<EngineUiAction>,
) {
    world
        .inspect::<ae_audio::AudioListener, _>(entity, |_listener| {
            draw_component_section(
                scope,
                SectionDesc::new(
                    "AudioListenerCard",
                    "AudioListener",
                    "Audio Listener",
                    "👂",
                    Color::rgba(0.65, 0.55, 0.98, 1.0),
                )
                .resettable(false),
                |card| {
                    card.label_desc(
                        "AudioListenerDesc",
                        "Active 3D spatial microphone & ear for scene audio.",
                    );
                },
                unit_audio_listener_reset,
            );
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::iris_bridge::inspector::section::section_menu_tag;

    #[test]
    fn test_audio_source_render_and_in_place_mutation() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_audio::AudioSource {
            sound_path: "assets/audio/test.wav".to_string(),
            volume: 0.85,
            pitch: 1.10,
            looping: false,
            is_spatial: true,
            play_on_start: true,
            is_playing: false,
            ..Default::default()
        },));
        let mut tree = UiTree::new();
        let root = tree.create_root().expect("Root node must exist");

        let mut bus = ActionBus::new();
        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_audio_source_card(&mut scope, &world, entity, &mut bus);
            scope.finish_layout(Rect::new(0.0, 0.0, 300.0, 600.0));
        }
        assert!(
            bus.is_empty(),
            "Initial AudioSource render must not emit actions"
        );

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("AudioSource")),
            "AudioSource card must tag section options menu"
        );
        {
            let mut menu_tree = UiTree::new();
            let menu_root = menu_tree.create_root().expect("Menu root");
            menu_tree.set_popup_tag_active(section_menu_tag("AudioSource"), true);
            let mut menu_scope = UiScope::new(&mut menu_tree, menu_root);
            draw_audio_source_card(&mut menu_scope, &world, entity, &mut bus);
            assert!(
                menu_tree
                    .iter()
                    .any(|(_, n)| n.tag == UiScope::action_tag("AudioSource")),
                "AudioSource card must tag Remove Component inside options menu"
            );
            let _ = bus.drain().count();
        }

        let has_pick = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("AudioPickBtn") && n.role == WidgetRole::Button
        });
        assert!(has_pick, "AudioPickBtn must exist as an interactive button");

        let has_play = tree.iter().any(|(_, n)| {
            n.name.as_deref() == Some("AudioPlayToggleBtn") && n.role == WidgetRole::Button
        });
        assert!(
            has_play,
            "AudioPlayToggleBtn must exist as an interactive button"
        );

        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 2,
            "AudioSource card must emit 2 numeric pills (Volume, Pitch)"
        );

        // Simulate clicking AudioPlayToggleBtn and verify in-place toggle of `is_playing`
        let play_rect = tree.assert_node_rect("AudioPlayToggleBtn");
        let click_pt = Point::new(play_rect.x + 5.0, play_rect.y + 5.0);
        let _ = tree.dispatch_event(&UiEvent::MouseDown {
            button: MouseButton::Left,
            point: click_pt,
        });
        let _ = tree.dispatch_event(&UiEvent::MouseUp {
            button: MouseButton::Left,
            point: click_pt,
        });

        {
            let mut scope = UiScope::new(&mut tree, root);
            draw_audio_source_card(&mut scope, &world, entity, &mut bus);
        }
        let actions: Vec<_> = bus.drain().collect();
        assert_eq!(
            actions.len(),
            1,
            "Clicking AudioPlayToggleBtn must emit one CommitComponentModify action"
        );
        match &actions[0] {
            EngineUiAction::CommitComponentModify(e, name, old_bytes, bytes) => {
                assert_eq!(*e, entity);
                assert_eq!(*name, "AudioSource");
                assert_ne!(old_bytes, bytes);
                let decoded: ae_audio::AudioSource =
                    postcard::from_bytes(bytes).expect("AudioSource payload must decode");
                world.insert_one(entity, decoded).unwrap();
            }
            other => panic!("Unexpected action: {other:?}"),
        }
        assert!(
            world
                .inspect::<ae_audio::AudioSource, _>(entity, |a| a.is_playing)
                .unwrap(),
            "Applying AudioPlayToggleBtn CommitComponentModify payload must toggle is_playing to true"
        );

        // Test in-place audio file path selection and undo snapshotting
        {
            let a = world.get_mut::<ae_audio::AudioSource>(entity).unwrap();
            apply_picked_audio_path(a, "assets/audio/new_hit.ogg".to_string());
        }

        world
            .inspect::<ae_audio::AudioSource, _>(entity, |a| {
                assert_eq!(a.sound_path, "assets/audio/new_hit.ogg");
                assert!(a.is_playing);
            })
            .unwrap();
    }

    #[test]
    fn test_audio_listener_declarative_render() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_audio::AudioListener,));
        let mut tree = UiTree::new();
        let root = WidgetId::default();

        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();
        draw_audio_listener_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.tag == section_menu_tag("AudioListener")),
            "AudioListener card must tag section options menu"
        );
        tree.set_popup_tag_active(section_menu_tag("AudioListener"), true);
        let mut menu_scope = UiScope::new(&mut tree, root);
        draw_audio_listener_card(&mut menu_scope, &world, entity, &mut bus);

        let del_tag = UiScope::action_tag("AudioListener");
        assert!(
            tree.iter().any(|(_, n)| n.tag == del_tag),
            "AudioListener card must tag Remove Component inside options menu"
        );
    }

    #[test]
    fn test_draw_audio_source_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_audio::AudioSource::default(),));
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_audio_source_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("AudioSourceCard")),
            "AudioSourceCard container must be rendered"
        );
        let numeric_pills = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("NumericDrag"))
            .count();
        assert_eq!(
            numeric_pills, 2,
            "AudioSource must emit exactly 2 numeric pills (Volume, Pitch)"
        );
        let checkboxes = tree
            .iter()
            .filter(|(_, n)| n.name.as_deref() == Some("Checkbox"))
            .count();
        assert_eq!(
            checkboxes, 3,
            "AudioSource must emit exactly 3 checkboxes (Spatial, Looping, Play on Start)"
        );
    }

    #[test]
    fn test_draw_audio_source_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_audio_source_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("AudioSourceCard")),
            "AudioSource card must safely do nothing when component missing"
        );
    }

    #[test]
    fn test_draw_audio_listener_card_standalone() {
        let mut world = ae_ecs::World::new();
        let entity = world.spawn((ae_audio::AudioListener,));
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_audio_listener_card(&mut scope, &world, entity, &mut bus);

        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("AudioListenerCard")),
            "AudioListenerCard container must be rendered"
        );
        assert!(
            tree.iter()
                .any(|(_, n)| n.name.as_deref() == Some("AudioListenerDesc")),
            "AudioListenerDesc passive label must be rendered"
        );
    }

    #[test]
    fn test_draw_audio_listener_card_missing_component_safely_ignored() {
        let mut world = ae_ecs::World::new();
        let entity = world.reserve_entity();
        let mut tree = UiTree::new();
        let root = WidgetId::default();
        let mut scope = UiScope::new(&mut tree, root);
        let mut bus = ActionBus::new();

        draw_audio_listener_card(&mut scope, &world, entity, &mut bus);

        assert!(
            !tree
                .iter()
                .any(|(_, n)| n.name.as_deref() == Some("AudioListenerCard")),
            "AudioListener card must safely do nothing when component missing"
        );
    }
}
