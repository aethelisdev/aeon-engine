// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Audio-synchronized runtime subtitle/closed-caption HUD layer (`U8.4a`) rendering active
//! [`ae_audio::SubtitleCue`] entries (speaker label, dialogue text, and sound descriptor tag)
//! onto a dedicated top-most ECS [`UiCanvas`] without spawning/despawning entities every frame.

#[cfg(feature = "audio")]
use ae_audio::{AudioManager, SubtitleCue};
use ae_ecs::{Entity, World};
use ae_plugin_api::{Parent, UiAnchor, UiCanvas, UiElement, UiPanel, UiText, UiTextAlignment};

/// Default Z-sorting order placing captions above gameplay HUD and below modal pause menus.
pub const SUBTITLE_CANVAS_SORTING_ORDER: i32 = i32::MAX - 20;

/// Formats a single [`SubtitleCue`] into a readable caption line containing optional speaker
/// prefix and descriptive sound-effect tag.
#[cfg(feature = "audio")]
#[must_use]
pub fn format_subtitle_cue(cue: &SubtitleCue) -> String {
    let mut out = String::new();
    if let Some(speaker) = cue
        .speaker
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push_str(speaker);
        out.push_str(": ");
    }
    out.push_str(cue.text.trim());
    if let Some(tag) = cue
        .sound_tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push('[');
        out.push_str(tag);
        out.push(']');
    }
    out
}

/// Persistent subtitle overlay host managing a reusable bottom-anchored caption [`UiCanvas`].
#[derive(Debug, Clone, Default)]
pub struct SubtitleOverlayHost {
    /// Master toggle controlling closed-caption visibility.
    pub enabled: bool,
    /// Optional explicit font size in logical pixels for caption text.
    pub font_size: f32,
    /// Last rendered combined caption digest preventing redundant ECS mutations.
    last_digest: Option<u64>,
    /// Reusable formatting buffer avoiding per-cue intermediate `Vec` churn across steady frames.
    formatted_buffer: String,
    /// Spawned subtitle canvas root entity when active in the current `World`.
    canvas_entity: Option<Entity>,
    /// Spawned backdrop panel entity inside [`Self::canvas_entity`].
    panel_entity: Option<Entity>,
    /// Spawned label text entity inside [`Self::panel_entity`].
    text_entity: Option<Entity>,
    /// Number of active subtitle cues observed on the most recent sync call.
    pub last_active_count: usize,
}

impl SubtitleOverlayHost {
    /// Creates an enabled subtitle overlay host with default readable font size (`18.0` px).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            enabled: true,
            font_size: 18.0,
            last_digest: None,
            formatted_buffer: String::new(),
            canvas_entity: None,
            panel_entity: None,
            text_entity: None,
            last_active_count: 0,
        }
    }

    /// Returns the spawned caption text entity when present in `world`.
    #[must_use]
    pub const fn text_entity(&self) -> Option<Entity> {
        self.text_entity
    }

    /// Synchronizes active cues from `audio` onto the persistent ECS caption canvas.
    ///
    /// Returns the count of currently active subtitle cues (`0` hides the overlay cleanly).
    #[cfg(feature = "audio")]
    pub fn sync_from_audio(&mut self, world: &mut World, audio: &AudioManager) -> usize {
        self.formatted_buffer.clear();
        let mut count = 0usize;
        for cue in audio.active_subtitle_cues() {
            let line = format_subtitle_cue(cue);
            if line.is_empty() {
                continue;
            }
            if !self.formatted_buffer.is_empty() {
                self.formatted_buffer.push('\n');
            }
            self.formatted_buffer.push_str(&line);
            count += 1;
        }
        self.last_active_count = count;

        if !self.enabled || count == 0 {
            self.set_visible(world, false);
            return count;
        }

        let digest = fnv1a_bytes(self.formatted_buffer.as_bytes());
        self.ensure_entities(world);
        if self.last_digest != Some(digest) {
            let text = self.formatted_buffer.clone();
            let font_size = if self.font_size.is_finite() {
                self.font_size.clamp(10.0, 48.0)
            } else {
                18.0
            };
            if let Some(txt_ent) = self.text_entity {
                let _ = world.mutate::<UiText, _>(txt_ent, |dst| {
                    dst.text = text;
                    dst.font_size = font_size;
                });
            }
            self.last_digest = Some(digest);
        }
        self.set_visible(world, true);
        count
    }

    /// Clears transient entity handles across Play -> Edit resets.
    pub fn reset(&mut self) {
        self.last_digest = None;
        self.formatted_buffer.clear();
        self.canvas_entity = None;
        self.panel_entity = None;
        self.text_entity = None;
        self.last_active_count = 0;
    }

    #[cfg(feature = "audio")]
    fn ensure_entities(&mut self, world: &mut World) {
        let alive = self.canvas_entity.is_some_and(|e| world.contains(e))
            && self.panel_entity.is_some_and(|e| world.contains(e))
            && self.text_entity.is_some_and(|e| world.contains(e));
        if alive {
            return;
        }
        let full = UiElement::stretched([0.0, 0.0], [1.0, 1.0], [0.0, 0.0], [0.0, 0.0]);
        let canvas = world.spawn((
            UiCanvas {
                sorting_order: SUBTITLE_CANVAS_SORTING_ORDER,
                ..UiCanvas::default()
            },
            full,
        ));
        let panel = world.spawn((
            Parent(canvas),
            UiElement::from_anchor(UiAnchor::BottomCenter, [0.0, -48.0], [720.0, 64.0]),
            UiPanel {
                background_color: [0.02, 0.03, 0.05, 0.78],
                border_color: [1.0, 1.0, 1.0, 0.16],
                border_width: 1.0,
                corner_radius: 6.0,
            },
        ));
        let text = world.spawn((
            Parent(panel),
            UiElement::stretched([0.0, 0.0], [1.0, 1.0], [12.0, 8.0], [-12.0, -8.0]),
            UiText::new("", self.font_size.max(10.0))
                .with_color([1.0, 1.0, 1.0, 1.0])
                .with_alignment(UiTextAlignment::Center),
        ));
        self.canvas_entity = Some(canvas);
        self.panel_entity = Some(panel);
        self.text_entity = Some(text);
        self.last_digest = None;
    }

    #[cfg(feature = "audio")]
    fn set_visible(&self, world: &mut World, visible: bool) {
        if let Some(panel) = self.panel_entity
            && world.contains(panel)
        {
            let _ = world.mutate::<UiElement, _>(panel, |el| el.visible = visible);
        }
    }
}

#[cfg(feature = "audio")]
#[inline]
fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(all(test, feature = "audio"))]
mod tests {
    use super::*;
    use ae_audio::SubtitleTrack;

    #[test]
    fn subtitle_overlay_formats_speaker_sound_tag_and_toggles_visibility() {
        let cue = SubtitleCue {
            id: 1,
            start_sec: 0.0,
            end_sec: 3.0,
            speaker: Some("Narrator".to_string()),
            text: "The gate opened.".to_string(),
            sound_tag: Some("creak".to_string()),
        };
        assert_eq!(
            format_subtitle_cue(&cue),
            "Narrator: The gate opened. [creak]"
        );

        let mut track = SubtitleTrack::new("en-US");
        track.add_cue(cue).expect("valid cue");
        let mut audio = AudioManager::new();
        audio.subtitles.load_track(track);
        let _ = audio.step_subtitles(0.5);

        let mut world = World::new();
        let mut host = SubtitleOverlayHost::new();
        assert_eq!(host.sync_from_audio(&mut world, &audio), 1);
        let txt_ent = host.text_entity().expect("spawned subtitle text");
        let panel_ent = host.panel_entity.expect("spawned subtitle panel");
        assert_eq!(
            world.get_cloned::<UiText>(txt_ent).expect("text").text,
            "Narrator: The gate opened. [creak]"
        );
        assert!(
            world
                .get_copied::<UiElement>(panel_ent)
                .expect("panel")
                .visible
        );

        // Advancing past cue end hides caption panel without despawning entities.
        let _ = audio.step_subtitles(5.0);
        assert_eq!(host.sync_from_audio(&mut world, &audio), 0);
        assert!(
            !world
                .get_copied::<UiElement>(panel_ent)
                .expect("panel")
                .visible
        );
        assert!(world.contains(txt_ent));
    }
}
