// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animation Timeline Studio Types, Cache & Semantic Tags
//!
//! Provides deterministic `UiTag` identifiers, cached keyframe marker extraction
//! ([`TimelineClipCache`]), Faz 9 timeline view modes (`DopeSheet`, `FCurve`, `Sprite2D`),
//! authored custom `FloatCurveAsset` / `AnimEventWindowDef` / `SyncMarker3D` /
//! `WarpWindowAsset` / `SpriteClip2D` state, and zero-`let` `ActionBus` emitters.

use super::starter::{build_starter_clip_asset, build_starter_sprite_clip};
use crate::ui::iris_bridge::animator::AnimatorUiAction;
use crate::ui::types::EngineUiAction;
use ae_2d_animation::{SpriteClip2D, SpriteFrame2D};
use ae_animation::{AnimationClipAsset, SyncMarker3D};
use ae_animator::{
    AnimEventWindowDef, FloatCurveAsset, FloatCurveKey, StableCurveId, StableEventId, TangentMode,
    WarpWindowAsset,
};
use irisui::prelude::{ScrubberMarker, UiTag};
use irisui::workbench::ActionBus;

/// Default height in logical pixels allocated for the top ruler ticks section.
pub const DEFAULT_RULER_HEIGHT: f32 = 18.0;

/// Default height in logical pixels allocated for the interactive scrubber track.
pub const DEFAULT_SCRUBBER_HEIGHT: f32 = 36.0;

/// Width of the left channel property badge column in logical pixels.
pub const TIMELINE_SIDEBAR_WIDTH: f32 = 118.0;

/// Semantic tag for the timeline panel root container background.
pub const TIMELINE_TAG_PANEL_ROOT: u64 = UiTag::from_str("timeline.panel.root").raw();
/// Semantic tag for the timeline step back button.
pub const TIMELINE_TAG_STEP_BACK: u64 = UiTag::from_str("timeline.transport.step_back").raw();
/// Semantic tag for the timeline play/pause toggle button.
pub const TIMELINE_TAG_PLAY_PAUSE: u64 = UiTag::from_str("timeline.transport.play_pause").raw();
/// Semantic tag for the timeline stop playback button.
pub const TIMELINE_TAG_STOP: u64 = UiTag::from_str("timeline.transport.stop").raw();
/// Semantic tag for the timeline step forward button.
pub const TIMELINE_TAG_STEP_FWD: u64 = UiTag::from_str("timeline.transport.step_fwd").raw();
/// Semantic tag for the timeline loop toggle pill.
pub const TIMELINE_TAG_LOOP: u64 = UiTag::from_str("timeline.transport.loop").raw();
/// Semantic tag for the timeline ruler bar container.
pub const TIMELINE_TAG_RULER_ROOT: u64 = UiTag::from_str("timeline.ruler.root").raw();
/// Semantic tag for the timeline scrubber track interactive region.
pub const TIMELINE_TAG_SCRUBBER_TRACK: u64 = UiTag::from_str("timeline.scrubber.track").raw();
/// Semantic tag for the timeline playhead draggable needle cap handle.
pub const TIMELINE_TAG_PLAYHEAD_CAP: u64 = UiTag::from_str("timeline.scrubber.cap").raw();
/// Semantic tag for the clip title badge container.
pub const TIMELINE_TAG_CLIP_BADGE: u64 = UiTag::from_str("timeline.transport.clip_badge").raw();
/// Semantic tag for the time readout badge container.
pub const TIMELINE_TAG_TIME_READOUT: u64 = UiTag::from_str("timeline.transport.time_readout").raw();
/// Semantic tag for the volatile in-place time readout text node updated at 60 FPS during playback.
pub const TIMELINE_TAG_TIME_READOUT_TEXT: u64 =
    UiTag::from_str("timeline.transport.time_readout.text").raw();
/// Semantic tag for the non-interactive live scrubber playhead overlay canvas.
pub const TIMELINE_TAG_SCRUBBER_PLAYHEAD: u64 = UiTag::from_str("timeline.scrubber.playhead").raw();
/// Semantic tag for the non-interactive live dope-sheet vertical playhead overlay canvas.
pub const TIMELINE_TAG_LANES_PLAYHEAD: u64 = UiTag::from_str("timeline.lanes.playhead").raw();
/// Semantic tag for the Dope Sheet mode switcher tab button.
pub const TIMELINE_TAG_TAB_DOPE: u64 = UiTag::from_str("timeline.view.dope").raw();
/// Semantic tag for the F-Curve editor mode switcher tab button.
pub const TIMELINE_TAG_TAB_CURVE: u64 = UiTag::from_str("timeline.view.curve").raw();
/// Semantic tag for the 2D Sprite Strip mode switcher tab button.
pub const TIMELINE_TAG_TAB_SPRITE2D: u64 = UiTag::from_str("timeline.view.sprite2d").raw();
/// Semantic tag for the Edit-mode 3D RootMotion gizmo toggle button.
pub const TIMELINE_TAG_TOGGLE_RM_GIZMO: u64 = UiTag::from_str("timeline.rm_gizmo.toggle").raw();
/// Semantic tag for the interactive F-Curve viewport container.
pub const TIMELINE_TAG_CURVE_VIEWPORT: u64 = UiTag::from_str("timeline.curve.viewport").raw();
/// Semantic tag for the F-Curve PanZoom canvas container.
pub const TIMELINE_TAG_CURVE_CANVAS: u64 = UiTag::from_str("timeline.curve.canvas").raw();

/// Derives a deterministic 64-bit indexed semantic tag for timeline sub-elements.
#[inline]
#[must_use]
pub const fn timeline_tag(salt: &str, idx: u64) -> u64 {
    UiTag::from_str(salt).indexed(idx).raw()
}

/// Active sub-view displayed inside the Animation Timeline Studio panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimelineViewMode {
    /// Traditional skeletal TRS lanes paired with shared FloatCurve, EventWindow, Sync, and Warp tracks.
    #[default]
    DopeSheet,
    /// Interactive F-Curve scalar spline viewport supporting `Auto`/`Linear`/`Constant`/`Free` tangents.
    FCurve,
    /// Authorable 2D `SpriteClip2D` frame filmstrip paired with per-frame timing and flip toggles.
    Sprite2D,
}

/// Active timeline authoring selection driving the right-hand inspector drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimelineSelection {
    /// No sub-element selected; inspector displays clip root-motion gizmo & scrub settings.
    #[default]
    None,
    /// Selected scalar keyframe inside `clip_asset.float_curves[curve_idx].keys[key_idx]`.
    CurveKey { curve_idx: usize, key_idx: usize },
    /// Selected [`AnimEventWindowDef`] inside `clip_asset.event_windows`.
    EventWindow(usize),
    /// Selected [`SyncMarker3D`] inside `clip_asset.sync_markers`.
    SyncMarker(usize),
    /// Selected [`WarpWindowAsset`] inside `clip_asset.warp_windows`.
    WarpWindow(usize),
    /// Selected 2D frame inside `sprite_clip.frames`.
    SpriteFrame(usize),
}

/// Pan/zoom camera pair separated for clean disjoint field borrowing in `PanZoomViewport`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveViewportCamera {
    /// Interactive viewport zoom factor.
    pub zoom: f32,
    /// Viewport pan offset in logical pixels `[x, y]`.
    pub pan: [f32; 2],
}

impl Default for CurveViewportCamera {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: [0.0, 0.0],
        }
    }
}

/// Pure domain cache extracting, deduplicating, and sorting keyframe timestamps outside view rendering.
#[derive(Debug, Default, Clone)]
pub struct TimelineClipCache {
    cached_clip_name: String,
    cached_duration: f32,
    cached_channel_count: usize,
    keyframe_markers: Vec<ScrubberMarker>,
}

impl TimelineClipCache {
    /// Synchronizes cached keyframe markers from `player`, skipping work when clip metadata matches.
    pub fn sync(&mut self, player: Option<&ae_animation::AnimationPlayer>) {
        match player.and_then(|p| p.current_clip.as_ref()) {
            None => self.clear_cache(),
            Some(clip) => self.sync_from_clip(clip),
        }
    }

    fn clear_cache(&mut self) {
        self.cached_clip_name.clear();
        self.cached_duration = 0.0;
        self.cached_channel_count = 0;
        self.keyframe_markers.clear();
    }

    fn sync_from_clip(&mut self, clip: &ae_animation::AnimationClip) {
        if self.cached_clip_name == clip.name
            && (self.cached_duration - clip.duration).abs() < 1e-5
            && self.cached_channel_count == clip.channels.len()
        {
            return;
        }

        self.cached_clip_name.clear();
        self.cached_clip_name.push_str(&clip.name);
        self.cached_duration = clip.duration;
        self.cached_channel_count = clip.channels.len();
        self.keyframe_markers.clear();

        for channel in &clip.channels {
            push_deduped_markers(
                &mut self.keyframe_markers,
                channel
                    .vector_track
                    .iter()
                    .flat_map(|track| track.keyframes.iter())
                    .map(|kf| kf.time),
            );
            push_deduped_markers(
                &mut self.keyframe_markers,
                channel
                    .rotation_track
                    .iter()
                    .flat_map(|track| track.keyframes.iter())
                    .map(|kf| kf.time),
            );
        }

        self.keyframe_markers
            .sort_by(|a, b| a.time.total_cmp(&b.time));
    }

    /// Returns the deduplicated, chronologically sorted keyframe markers for the active clip.
    #[inline]
    #[must_use]
    pub fn markers(&self) -> &[ScrubberMarker] {
        &self.keyframe_markers
    }
}

fn push_deduped_markers(markers: &mut Vec<ScrubberMarker>, times: impl IntoIterator<Item = f32>) {
    times.into_iter().for_each(|time| {
        if !markers.iter().any(|m| (m.time - time).abs() < 0.02) {
            markers.push(ScrubberMarker::new(time));
        }
    });
}

/// Emits a serialized `AnimationPlayer` component update onto [`ActionBus`] after applying `mutate`.
pub(crate) fn emit_player_mutation(
    entity: ae_ecs::Entity,
    player: &ae_animation::AnimationPlayer,
    action_bus: &mut ActionBus<EngineUiAction>,
    mutate: impl FnOnce(&mut ae_animation::AnimationPlayer),
) {
    emit_cloned_player_mutation(entity, player.clone(), action_bus, mutate);
}

fn emit_cloned_player_mutation(
    entity: ae_ecs::Entity,
    mut updated: ae_animation::AnimationPlayer,
    action_bus: &mut ActionBus<EngineUiAction>,
    mutate: impl FnOnce(&mut ae_animation::AnimationPlayer),
) {
    mutate(&mut updated);
    action_bus.emit(EngineUiAction::modify_component(
        entity,
        "AnimationPlayer",
        &updated,
    ));
}

#[inline]
const fn mix_fnv1a(acc: u64, val: u64) -> u64 {
    (acc ^ val).wrapping_mul(0x100000001b3)
}

/// Computes a zero-allocation 64-bit structural fingerprint of the selected entity and animation
/// transport/clip metadata for `PanelBuilder::retained_revision` and
/// `WorkbenchPanelContext::sync_live_revision`.
pub(crate) fn timeline_structural_hash(
    entity: Option<ae_ecs::Entity>,
    player: Option<&ae_animation::AnimationPlayer>,
) -> u64 {
    player.map_or(
        mix_fnv1a(
            mix_fnv1a(0xcbf29ce484222325, entity.map_or(0, |e| e.to_bits().get())),
            0,
        ),
        |p| {
            mix_player_hash(
                mix_fnv1a(
                    mix_fnv1a(0xcbf29ce484222325, entity.map_or(0, |e| e.to_bits().get())),
                    1,
                ),
                p,
            )
        },
    )
}

/// Computes the combined retained structural hash incorporating interactive authoring mode & edits.
pub(crate) fn studio_structural_hash(
    state: &TimelinePanelState,
    entity: Option<ae_ecs::Entity>,
    player: Option<&ae_animation::AnimationPlayer>,
    has_animator: bool,
) -> u64 {
    mix_fnv1a(
        mix_fnv1a(
            mix_fnv1a(
                timeline_structural_hash(entity, player),
                state.author_revision,
            ),
            u64::from(has_animator),
        ),
        match state.view_mode {
            TimelineViewMode::DopeSheet => 1,
            TimelineViewMode::FCurve => 2,
            TimelineViewMode::Sprite2D => 3,
        },
    )
}

fn mix_player_hash(acc: u64, p: &ae_animation::AnimationPlayer) -> u64 {
    p.current_clip.as_ref().map_or_else(
        || {
            mix_fnv1a(
                mix_fnv1a(
                    mix_fnv1a(
                        acc,
                        match p.state {
                            ae_animation::AnimationState::Stopped => 0,
                            ae_animation::AnimationState::Playing => 1,
                            ae_animation::AnimationState::Paused => 2,
                        },
                    ),
                    u64::from(p.looping),
                ),
                u64::from(p.speed.to_bits()),
            )
        },
        |clip| {
            clip.name.as_bytes().iter().fold(
                mix_fnv1a(
                    mix_fnv1a(
                        mix_fnv1a(
                            mix_fnv1a(
                                acc,
                                match p.state {
                                    ae_animation::AnimationState::Stopped => 0,
                                    ae_animation::AnimationState::Playing => 1,
                                    ae_animation::AnimationState::Paused => 2,
                                },
                            ),
                            u64::from(p.looping),
                        ),
                        u64::from(p.speed.to_bits()),
                    ),
                    clip.channels.len() as u64,
                ),
                |h, &b| mix_fnv1a(h, u64::from(b)),
            )
        },
    )
}

/// Computes a 64-bit fingerprint of the fast-changing playback time and duration for `InPlaceRefresh`.
#[inline]
pub(crate) fn timeline_live_hash(player: Option<&ae_animation::AnimationPlayer>) -> u64 {
    player.map_or(0, |p| {
        (u64::from(p.current_time.to_bits()) << 32)
            | u64::from(
                p.current_clip
                    .as_ref()
                    .map_or(1.0_f32, |c| c.duration.max(0.1))
                    .to_bits(),
            )
    })
}

/// Runtime persistent state for the Animation Timeline Studio panel.
///
/// Holds deduplicated keyframe markers, view mode selection, editable 3D `.aeanim` clip metadata
/// (`FloatCurveAsset`, `AnimEventWindowDef`, `SyncMarker3D`, `WarpWindowAsset`, `RootMotionTrack`),
/// editable 2D `SpriteClip2D` strip frames, and Edit-mode 3D trajectory gizmo visibility.
#[derive(Debug, Clone)]
pub struct TimelinePanelState {
    /// Deduplicated keyframe marker cache for the active animation clip.
    pub cache: TimelineClipCache,
    /// Selected entity handle cached for timeline interactions.
    pub selected_entity: Option<ae_ecs::Entity>,
    /// Duration of the currently active animation clip in seconds.
    pub clip_duration: f32,
    /// Active view tab inside Animation Timeline Studio.
    pub view_mode: TimelineViewMode,
    /// Currently inspected authoring element.
    pub selection: TimelineSelection,
    /// Authored 3D clip carrying `FloatCurveAsset` splines, events, syncs, warps, and root trail.
    pub clip_asset: AnimationClipAsset,
    /// Authored 2D sprite filmstrip synchronized with controller libraries.
    pub sprite_clip: SpriteClip2D,
    /// Target controller GUID used when compiling/syncing 2D sprite strips.
    pub controller_guid: ae_plugin_api::AssetGuid,
    /// Index of the active curve channel rendered inside [`TimelineViewMode::FCurve`].
    pub selected_curve_idx: usize,
    /// Pan/zoom camera for the interactive F-Curve spline canvas.
    pub curve_cam: CurveViewportCamera,
    /// Enables 3D `RootMotion` trajectory wireframe overlay in Edit viewport mode.
    pub root_motion_preview: bool,
    /// Current scrubbed Edit-mode timestamp in seconds when previewing without playback.
    pub edit_scrub_time: f32,
    /// Monotonic counter incremented upon authoring edits to trigger granular panel rebuilds.
    pub author_revision: u64,
    next_id_counter: u64,
}

impl Default for TimelinePanelState {
    fn default() -> Self {
        Self {
            cache: TimelineClipCache::default(),
            selected_entity: None,
            clip_duration: 1.5,
            view_mode: TimelineViewMode::DopeSheet,
            selection: TimelineSelection::CurveKey {
                curve_idx: 0,
                key_idx: 0,
            },
            clip_asset: build_starter_clip_asset(),
            sprite_clip: build_starter_sprite_clip(),
            controller_guid: ae_plugin_api::AssetGuid::from_raw(0xAE00_2D01),
            selected_curve_idx: 0,
            curve_cam: CurveViewportCamera::default(),
            root_motion_preview: true,
            edit_scrub_time: 0.35,
            author_revision: 1,
            next_id_counter: 100,
        }
    }
}

impl TimelinePanelState {
    /// Increments [`Self::author_revision`] cleanly after local authoring mutations.
    pub fn bump_revision(&mut self) {
        self.author_revision = self.author_revision.wrapping_add(1);
    }

    /// Emits [`AnimatorUiAction::SyncClip3DAsset`] to update runtime curves/windows/warps/root trail.
    pub fn emit_clip_sync(&self, action_bus: &mut ActionBus<EngineUiAction>) {
        action_bus.emit(EngineUiAction::Animator(
            AnimatorUiAction::SyncClip3DAsset {
                asset: Box::new(self.clip_asset.clone()),
            },
        ));
    }

    /// Emits [`AnimatorUiAction::SyncSpriteClip2D`] targeting [`Self::controller_guid`].
    pub fn emit_sprite_sync(&self, action_bus: &mut ActionBus<EngineUiAction>) {
        action_bus.emit(EngineUiAction::Animator(
            AnimatorUiAction::SyncSpriteClip2D {
                controller_guid: self.controller_guid,
                clip: Box::new(self.sprite_clip.clone()),
            },
        ));
    }

    /// Emits [`AnimatorUiAction::SetRootMotionGizmoPreview`] with current normalized scrub phase.
    pub fn emit_rm_gizmo_sync(&self, action_bus: &mut ActionBus<EngineUiAction>, duration: f32) {
        action_bus.emit(EngineUiAction::Animator(
            AnimatorUiAction::SetRootMotionGizmoPreview {
                enabled: self.root_motion_preview,
                scrub_norm: (self.edit_scrub_time / duration.max(0.05)).clamp(0.0, 1.0),
            },
        ));
    }

    /// Appends a new custom `FloatCurveAsset` channel with smooth `Auto` / `Linear` keys.
    pub fn add_float_curve(&mut self, action_bus: &mut ActionBus<EngineUiAction>) {
        self.next_id_counter = self.next_id_counter.wrapping_add(1);
        self.clip_asset.float_curves.push(FloatCurveAsset {
            guid: StableCurveId(0xC000_0000_0000_0000 ^ self.next_id_counter),
            name: format!("Curve_{}", self.clip_asset.float_curves.len() + 1),
            keys: vec![
                FloatCurveKey {
                    time_norm: 0.0,
                    value: 0.0,
                    in_tangent: 0.0,
                    out_tangent: 1.5,
                    tangent_mode: TangentMode::Auto,
                },
                FloatCurveKey {
                    time_norm: 0.5,
                    value: 1.0,
                    in_tangent: 0.0,
                    out_tangent: 0.0,
                    tangent_mode: TangentMode::Linear,
                },
                FloatCurveKey {
                    time_norm: 1.0,
                    value: 0.0,
                    in_tangent: -1.5,
                    out_tangent: 0.0,
                    tangent_mode: TangentMode::Auto,
                },
            ],
        });
        self.selected_curve_idx = self.clip_asset.float_curves.len().saturating_sub(1);
        self.selection = TimelineSelection::CurveKey {
            curve_idx: self.selected_curve_idx,
            key_idx: 0,
        };
        self.bump_revision();
        self.emit_clip_sync(action_bus);
    }

    /// Inserts a midpoint keyframe into the active float curve sorted cleanly by `time_norm`.
    pub fn add_curve_key(&mut self, action_bus: &mut ActionBus<EngineUiAction>) {
        self.clip_asset
            .float_curves
            .get_mut(self.selected_curve_idx)
            .into_iter()
            .for_each(|curve| {
                curve.keys.push(FloatCurveKey {
                    time_norm: ((self.edit_scrub_time / self.clip_duration.max(0.1))
                        .clamp(0.0, 1.0)),
                    value: 0.5,
                    in_tangent: 0.0,
                    out_tangent: 0.0,
                    tangent_mode: TangentMode::Auto,
                });
                curve
                    .keys
                    .sort_by(|a, b| a.time_norm.total_cmp(&b.time_norm));
            });
        self.bump_revision();
        self.emit_clip_sync(action_bus);
    }

    /// Removes the selected keyframe while preserving at least one boundary keyframe.
    pub fn remove_selected_curve_key(&mut self, action_bus: &mut ActionBus<EngineUiAction>) {
        match self.selection {
            TimelineSelection::CurveKey { curve_idx, key_idx } => Some((curve_idx, key_idx)),
            _ => None,
        }
        .into_iter()
        .for_each(|(curve_idx, key_idx)| {
            self.clip_asset
                .float_curves
                .get_mut(curve_idx)
                .filter(|c| c.keys.len() > 1 && key_idx < c.keys.len())
                .into_iter()
                .for_each(|c| {
                    c.keys.remove(key_idx);
                    self.selection = TimelineSelection::CurveKey {
                        curve_idx,
                        key_idx: key_idx.min(c.keys.len().saturating_sub(1)),
                    };
                });
            self.bump_revision();
            self.emit_clip_sync(action_bus);
        });
    }

    /// Updates the active keyframe's [`TangentMode`] cleanly without temporary `let` plumbing.
    pub fn set_selected_key_tangent(
        &mut self,
        mode: TangentMode,
        action_bus: &mut ActionBus<EngineUiAction>,
    ) {
        match self.selection {
            TimelineSelection::CurveKey { curve_idx, key_idx } => Some((curve_idx, key_idx)),
            _ => None,
        }
        .into_iter()
        .for_each(|(curve_idx, key_idx)| {
            self.clip_asset
                .float_curves
                .get_mut(curve_idx)
                .and_then(|c| c.keys.get_mut(key_idx))
                .into_iter()
                .for_each(|key| {
                    key.tangent_mode = mode;
                });
            self.bump_revision();
            self.emit_clip_sync(action_bus);
        });
    }

    /// Appends a new [`AnimEventWindowDef`] anchored near the scrubbed timestamp.
    pub fn add_event_window(&mut self, action_bus: &mut ActionBus<EngineUiAction>) {
        self.next_id_counter = self.next_id_counter.wrapping_add(1);
        self.clip_asset.event_windows.push(AnimEventWindowDef {
            guid: StableEventId(0xE000_0000_0000_0000 ^ self.next_id_counter),
            name: format!("HitboxWin_{}", self.clip_asset.event_windows.len() + 1),
            start_norm: 0.25,
            end_norm: 0.65,
            float_val: 1.0,
            int_val: 1,
        });
        self.selection =
            TimelineSelection::EventWindow(self.clip_asset.event_windows.len().saturating_sub(1));
        self.bump_revision();
        self.emit_clip_sync(action_bus);
    }

    /// Appends a normalized locomotion phase [`SyncMarker3D`].
    pub fn add_sync_marker(&mut self, action_bus: &mut ActionBus<EngineUiAction>) {
        self.clip_asset.sync_markers.push(SyncMarker3D {
            name: format!("FootPlant_{}", self.clip_asset.sync_markers.len() + 1),
            time_norm: 0.5,
            marker_tag: (self.clip_asset.sync_markers.len() % 2) as u32,
        });
        self.selection =
            TimelineSelection::SyncMarker(self.clip_asset.sync_markers.len().saturating_sub(1));
        self.bump_revision();
        self.emit_clip_sync(action_bus);
    }

    /// Appends a [`WarpWindowAsset`] motion-warping interval targeting root translation and rotation.
    pub fn add_warp_window(&mut self, action_bus: &mut ActionBus<EngineUiAction>) {
        self.clip_asset.warp_windows.push(WarpWindowAsset {
            target_name: format!("WarpTarget_{}", self.clip_asset.warp_windows.len() + 1),
            start_norm: 0.15,
            end_norm: 0.70,
            warp_translation: true,
            warp_rotation: true,
        });
        self.selection =
            TimelineSelection::WarpWindow(self.clip_asset.warp_windows.len().saturating_sub(1));
        self.bump_revision();
        self.emit_clip_sync(action_bus);
    }

    /// Appends a grid-sliced 2D [`SpriteFrame2D`] cell to the 2D filmstrip.
    pub fn add_sprite_frame(&mut self, action_bus: &mut ActionBus<EngineUiAction>) {
        self.sprite_clip.frames.push(SpriteFrame2D::from_uv_rect([
            ((self.sprite_clip.frames.len() % 4) as f32) * 0.25,
            0.0,
            (((self.sprite_clip.frames.len() % 4) + 1) as f32) * 0.25,
            1.0,
        ]));
        self.selection =
            TimelineSelection::SpriteFrame(self.sprite_clip.frames.len().saturating_sub(1));
        self.bump_revision();
        self.emit_sprite_sync(action_bus);
    }

    /// Removes the currently selected frame from [`Self::sprite_clip`] while preserving 1 frame.
    pub fn remove_selected_sprite_frame(&mut self, action_bus: &mut ActionBus<EngineUiAction>) {
        match self.selection {
            TimelineSelection::SpriteFrame(idx) => Some(idx),
            _ => None,
        }
        .filter(|&idx| self.sprite_clip.frames.len() > 1 && idx < self.sprite_clip.frames.len())
        .into_iter()
        .for_each(|idx| {
            self.sprite_clip.frames.remove(idx);
            self.selection = TimelineSelection::SpriteFrame(
                idx.min(self.sprite_clip.frames.len().saturating_sub(1)),
            );
            self.bump_revision();
            self.emit_sprite_sync(action_bus);
        });
    }
}

/// Semantic alias for [`TimelinePanelState`].
pub type TimelineState = TimelinePanelState;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clip_cache_deduplicates_and_sorts_keyframes() {
        let mut clip = ae_animation::AnimationClip::new("Walk", 3.0);
        clip.channels.push(ae_animation::clip::Channel {
            joint_index: 0,
            target_property: ae_animation::clip::TargetProperty::Translation,
            vector_track: Some(ae_animation::clip::VectorTrack {
                keyframes: vec![
                    ae_animation::clip::Keyframe {
                        time: 2.0,
                        value: Default::default(),
                    },
                    ae_animation::clip::Keyframe {
                        time: 0.5,
                        value: Default::default(),
                    },
                    ae_animation::clip::Keyframe {
                        time: 0.505, // Within 0.02s deduplication window
                        value: Default::default(),
                    },
                ],
                interpolation: ae_animation::clip::Interpolation::Linear,
            }),
            rotation_track: None,
        });
        let player = ae_animation::AnimationPlayer {
            current_clip: Some(clip),
            ..Default::default()
        };

        let mut cache = TimelineClipCache::default();
        cache.sync(Some(&player));
        assert_eq!(cache.markers().len(), 2);
        assert_eq!(cache.markers()[0].time, 0.5);
        assert_eq!(cache.markers()[1].time, 2.0);
    }
}
